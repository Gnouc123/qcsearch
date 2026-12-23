//! Phần gọi Windows: mở ổ đĩa để đọc, hỏi bảng file và chờ nhật ký thay đổi.
#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, ERROR_IO_PENDING, ERROR_JOURNAL_DELETE_IN_PROGRESS,
    ERROR_JOURNAL_ENTRY_DELETED, ERROR_JOURNAL_NOT_ACTIVE, GENERIC_READ, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_OVERLAPPED, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Ioctl::{
    CREATE_USN_JOURNAL_DATA, FSCTL_CREATE_USN_JOURNAL, FSCTL_GET_NTFS_FILE_RECORD, FSCTL_QUERY_USN_JOURNAL,
    FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

use crate::disk::{Geometry, ReadAt, RecordSource};
use crate::live::{JournalInfo, JournalRead, LiveVolume};
use crate::usn::reason;

const DRIVE_FIXED: u32 = 3;

/// Sự kiện của Windows, tự đóng khi không dùng nữa. Một khi bật thì giữ nguyên cho đến khi được tắt.
pub struct Event(OwnedHandle);

impl Event {
    pub fn new() -> io::Result<Self> {
        // SAFETY: không truyền con trỏ nào; giá trị trả về được kiểm tra ngay dưới.
        let h = unsafe { CreateEventW(null(), 1, 0, null()) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `h` vừa được tạo, hợp lệ và chưa ai sở hữu.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(h) }))
    }

    pub fn raw(&self) -> HANDLE {
        self.0.as_raw_handle()
    }

    pub fn set(&self) {
        // SAFETY: handle còn sống cùng `self`.
        unsafe { SetEvent(self.raw()) };
    }

    pub fn reset(&self) {
        // SAFETY: handle còn sống cùng `self`.
        unsafe { ResetEvent(self.raw()) };
    }

    /// `true` nếu sự kiện bật trong thời gian chờ.
    pub fn wait(&self, time: Duration) -> bool {
        let ms = u32::try_from(time.as_millis()).unwrap_or(INFINITE - 1).min(INFINITE - 1);
        // SAFETY: handle còn sống cùng `self`.
        unsafe { WaitForSingleObject(self.raw(), ms) == WAIT_OBJECT_0 }
    }

    pub fn is_set(&self) -> bool {
        self.wait(Duration::ZERO)
    }
}

/// Kết quả của một thao tác chờ được.
pub enum Outcome {
    Done(usize),
    /// Sự kiện dừng đã bật, hoặc hết giờ. Thao tác đã được hủy hẳn.
    Interrupted,
}

/// Chạy một thao tác bất đồng bộ trên `file` và chờ xong, hoặc hủy khi `stop` bật hay hết giờ.
///
/// `start` nhận handle và con trỏ `OVERLAPPED` và trả về giá trị của hàm Windows. Bộ đệm mà `start` dùng
/// phải sống lâu hơn lời gọi này; hàm chỉ trả về khi Windows đã ngừng dùng bộ đệm.
pub fn overlapped(
    file: &impl AsRawHandle,
    stop: &Event,
    timeout: Option<Duration>,
    start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32,
) -> io::Result<Outcome> {
    let file = file.as_raw_handle();
    let done = Event::new()?;
    // SAFETY: OVERLAPPED là cấu trúc C thuần, toàn số 0 là giá trị hợp lệ.
    let mut op: OVERLAPPED = unsafe { std::mem::zeroed() };
    op.hEvent = done.raw();
    let op = &raw mut op;
    if start(file, op) == 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
            return Err(e);
        }
    }
    let ms = timeout.map_or(INFINITE, |t| u32::try_from(t.as_millis()).unwrap_or(INFINITE - 1));
    let events = [done.raw(), stop.raw()];
    // SAFETY: hai handle còn sống trong suốt lời gọi.
    let woke = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, ms) };
    let wait_error = (woke == WAIT_FAILED).then(io::Error::last_os_error);
    if woke != WAIT_OBJECT_0 {
        // SAFETY: `op` là thao tác đang chạy trên `file`.
        unsafe { CancelIoEx(file, op) };
    }
    let mut bytes = 0;
    // SAFETY: chờ đến khi Windows thật sự ngừng dùng `op` và bộ đệm, kể cả sau khi hủy.
    let ok = unsafe { GetOverlappedResult(file, op, &mut bytes, 1) };
    let result = if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(Outcome::Done(bytes as usize)) };
    match wait_error {
        Some(e) => Err(e),
        // Thao tác có thể vừa kịp xong trước khi bị hủy: vẫn nhận kết quả.
        None if woke != WAIT_OBJECT_0 && result.is_err() => Ok(Outcome::Interrupted),
        None => result,
    }
}

fn is_error(e: &io::Error, codes: &[u32]) -> bool {
    e.raw_os_error().is_some_and(|c| codes.contains(&(c as u32)))
}

/// Gọi FSCTL và chờ kết quả. Trả về số byte đã ghi vào `out`.
fn control<I>(file: &File, code: u32, input: Option<&I>, out: &mut [u8]) -> io::Result<usize> {
    let mut bytes = 0;
    let (from, len) = input.map_or((null(), 0), |i| (std::ptr::from_ref(i).cast(), size_of::<I>() as u32));
    // SAFETY: con trỏ và độ dài của `input`, `out` khớp nhau và sống hết lời gọi; `file` mở ở chế độ đồng bộ.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            code,
            from,
            len,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut bytes,
            null_mut(),
        )
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(bytes as usize) }
}

/// Các ổ NTFS gắn cố định, ví dụ `['C', 'D']`.
pub fn ntfs_drives() -> Vec<char> {
    // SAFETY: hàm không nhận tham số.
    let mask = unsafe { GetLogicalDrives() };
    ('A'..='Z').enumerate().filter(|(i, c)| mask >> i & 1 == 1 && is_fixed_ntfs(*c)).map(|(_, c)| c).collect()
}

fn is_fixed_ntfs(letter: char) -> bool {
    let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
    let mut name = [0u16; 32];
    // SAFETY: `root` kết thúc bằng 0.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    // SAFETY: `root` kết thúc bằng 0; `name` đúng độ dài đã báo; các con trỏ còn lại được phép rỗng.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    ok != 0 && String::from_utf16_lossy(&name).starts_with("NTFS\0")
}

/// Một ổ NTFS mở để đọc. Cần quyền admin hoặc SYSTEM.
pub struct Volume {
    /// Đọc byte và hỏi bản ghi.
    file: File,
    /// Riêng cho việc chờ nhật ký, vì cần hủy được giữa chừng.
    waiting: File,
    geometry: Geometry,
    stop: Arc<Event>,
}

impl Volume {
    pub fn open(letter: char, stop: Arc<Event>) -> io::Result<Self> {
        const SHARE_ALL: u32 = 7;
        let open = |flags| {
            OpenOptions::new()
                .access_mode(GENERIC_READ)
                .share_mode(SHARE_ALL)
                .custom_flags(flags)
                .open(format!(r"\\.\{letter}:"))
        };
        let (file, waiting) = (open(0)?, open(FILE_FLAG_OVERLAPPED)?);
        let mut boot = vec![0; 4096];
        read_exact_at(&file, 0, &mut boot)?;
        let geometry = Geometry::parse(&boot)?;
        Ok(Self { file, waiting, geometry, stop })
    }

    fn query_journal(&self) -> io::Result<JournalInfo> {
        let mut out = [0u8; size_of::<USN_JOURNAL_DATA_V0>()];
        let n = control::<()>(&self.file, FSCTL_QUERY_USN_JOURNAL, None, &mut out)?;
        if n < out.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let field = |i: usize| i64::from_le_bytes(std::array::from_fn(|k| out[i * 8 + k]));
        Ok(JournalInfo { id: field(0) as u64, first: field(1), next: field(2) })
    }
}

fn read_exact_at(file: &File, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let n = file.seek_read(buf, offset)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        offset += n as u64;
        buf = &mut buf[n..];
    }
    Ok(())
}

impl ReadAt for Volume {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if self.stop.is_set() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        read_exact_at(&self.file, offset, buf)
    }
}

impl RecordSource for Volume {
    fn record(&self, number: u32, buf: &mut Vec<u8>) -> io::Result<bool> {
        /// Mã file (8 byte) và độ dài (4 byte) đứng trước bản ghi.
        const HEAD: usize = 12;
        buf.clear();
        // Cộng dư vì cấu trúc của Windows được làm tròn lên 16 byte.
        buf.resize(HEAD + self.geometry.record + 4, 0);
        match control(&self.file, FSCTL_GET_NTFS_FILE_RECORD, Some(&i64::from(number)), buf) {
            Ok(n) if n >= HEAD => {}
            Ok(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e) if is_error(&e, &[ERROR_INVALID_PARAMETER, ERROR_HANDLE_EOF]) => return Ok(false),
            Err(e) => return Err(e),
        }
        let found = u64::from_le_bytes(std::array::from_fn(|k| buf[k])) & 0xFFFF_FFFF_FFFF;
        buf.drain(..HEAD);
        buf.truncate(self.geometry.record);
        // Bản ghi không dùng thì Windows trả về bản ghi đang dùng gần nhất phía trước.
        Ok(found == u64::from(number))
    }
}

impl LiveVolume for Volume {
    fn geometry(&self) -> &Geometry {
        &self.geometry
    }

    /// Bật nhật ký thay đổi nếu ổ chưa có (ổ C luôn có sẵn, ổ dữ liệu thì có thể chưa).
    fn journal(&self) -> io::Result<JournalInfo> {
        match self.query_journal() {
            Err(e) if is_error(&e, &[ERROR_JOURNAL_NOT_ACTIVE]) => {
                let size = CREATE_USN_JOURNAL_DATA { MaximumSize: 32 << 20, AllocationDelta: 8 << 20 };
                control(&self.file, FSCTL_CREATE_USN_JOURNAL, Some(&size), &mut [])?;
                self.query_journal()
            }
            other => other,
        }
    }

    fn read_journal(&self, id: u64, from: i64, wait: bool, buf: &mut Vec<u8>) -> io::Result<JournalRead> {
        let input = READ_USN_JOURNAL_DATA_V0 {
            StartUsn: from,
            ReasonMask: reason::WANTED,
            ReturnOnlyOnClose: 0,
            Timeout: 0,
            BytesToWaitFor: u64::from(wait),
            UsnJournalID: id,
        };
        buf.clear();
        buf.resize(64 * 1024, 0);
        let (out, len) = (buf.as_mut_ptr(), buf.len() as u32);
        let result = overlapped(&self.waiting, &self.stop, None, |file, op| {
            // SAFETY: `input` và `buf` sống đến khi `overlapped` trả về, lúc đó Windows đã ngừng dùng chúng.
            unsafe {
                DeviceIoControl(
                    file,
                    FSCTL_READ_USN_JOURNAL,
                    (&raw const input).cast(),
                    size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                    out.cast(),
                    len,
                    null_mut(),
                    op,
                )
            }
        });
        const LOST: &[u32] = &[
            ERROR_JOURNAL_DELETE_IN_PROGRESS,
            ERROR_JOURNAL_NOT_ACTIVE,
            ERROR_JOURNAL_ENTRY_DELETED,
            // Mã nhật ký không còn đúng.
            ERROR_INVALID_PARAMETER,
        ];
        match result {
            Ok(Outcome::Done(n)) => {
                buf.truncate(n);
                Ok(JournalRead::Data)
            }
            Ok(Outcome::Interrupted) => Ok(JournalRead::Stopped),
            Err(e) if is_error(&e, LOST) => Ok(JournalRead::Lost),
            Err(e) => Err(e),
        }
    }

    fn now(&self) -> i64 {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        (unix.as_secs() as i64 + 11_644_473_600) * 10_000_000
    }
}
