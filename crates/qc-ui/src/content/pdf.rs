//! Đọc chữ trong PDF bằng bộ lọc có sẵn của Windows (IFilter).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::marker::PhantomData;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use qc_service::security::wide;
use windows_sys::Win32::Storage::IndexServer::{
    CHUNK_NO_BREAK, CHUNK_TEXT, FILTER_E_EMBEDDING_UNAVAILABLE, FILTER_E_END_OF_CHUNKS, FILTER_E_LINK_UNAVAILABLE,
    IFILTER_INIT_APPLY_INDEX_ATTRIBUTES, IFILTER_INIT_CANON_PARAGRAPHS, IFILTER_INIT_CANON_SPACES,
    IFILTER_INIT_HARD_LINE_BREAKS, IFILTER_INIT_INDEXING_ONLY, STAT_CHUNK,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};
use windows_sys::core::{GUID, HRESULT, PCWSTR};

use super::Sink;

const IID_IFILTER: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);
const BUFFER: usize = 4096;
/// Chống bộ lọc hỏng trả lời mãi không hết.
const MAX_CHUNKS: usize = 1_000_000;

type LoadIFilter = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;

/// Bảng hàm của `IUnknown` và `IFilter`, đúng thứ tự trong `filter.h`.
#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    init: unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void, *mut u32) -> HRESULT,
    get_chunk: unsafe extern "system" fn(*mut c_void, *mut STAT_CHUNK) -> HRESULT,
    get_text: unsafe extern "system" fn(*mut c_void, *mut u32, *mut u16) -> HRESULT,
}

/// Một con trỏ COM, tự trả lại khi xong.
struct Object(*mut c_void);

impl Object {
    fn table(&self) -> &Table {
        // SAFETY: đối tượng COM bắt đầu bằng con trỏ tới bảng hàm. Ba hàm đầu có ở mọi đối tượng;
        // phần còn lại chỉ được gọi sau khi đối tượng nhận là IFilter.
        unsafe { &**self.0.cast::<*const Table>() }
    }

    fn filter(&self) -> io::Result<Self> {
        let mut out = null_mut();
        // SAFETY: `out` là nơi nhận.
        check(unsafe { (self.table().query)(self.0, &IID_IFILTER, &mut out) })?;
        if out.is_null() { Err(io::ErrorKind::Unsupported.into()) } else { Ok(Self(out)) }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: mỗi `Object` giữ đúng một lượt đếm.
        unsafe { (self.table().release)(self.0) };
    }
}

fn check(code: HRESULT) -> io::Result<()> {
    if code < 0 { Err(io::Error::from_raw_os_error(code)) } else { Ok(()) }
}

/// Chỉ nạp thư viện khi có PDF cần đọc, để không tốn RAM lúc bình thường.
fn load_ifilter() -> Option<LoadIFilter> {
    static FOUND: OnceLock<Option<LoadIFilter>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: tên kết thúc bằng 0; chỉ tìm trong System32; thư viện không bao giờ bị gỡ ra;
        // hàm có đúng kiểu đã khai trong tài liệu của Windows.
        unsafe {
            let library = LoadLibraryExW(wide("query.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let f = GetProcAddress(library, c"LoadIFilter".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, LoadIFilter>(f))
        }
    })
}

/// PDF không có chữ nào (ảnh quét) cũng là lỗi, để người dùng biết nó chưa được tìm.
/// Phải gọi trong luồng đang có [`Quiet`], vì cần COM.
pub fn read(path: &Path, sink: Sink) -> io::Result<()> {
    let load = load_ifilter().ok_or(io::ErrorKind::Unsupported)?;
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut out = null_mut();
    // SAFETY: đường dẫn kết thúc bằng 0; `out` là nơi nhận.
    check(unsafe { load(path.as_ptr(), null_mut(), &mut out) })?;
    if out.is_null() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let filter = Object(out).filter()?;
    let table = filter.table();
    let flags = IFILTER_INIT_CANON_PARAGRAPHS
        | IFILTER_INIT_HARD_LINE_BREAKS
        | IFILTER_INIT_CANON_SPACES
        | IFILTER_INIT_APPLY_INDEX_ATTRIBUTES
        | IFILTER_INIT_INDEXING_ONLY;
    let mut extra = 0;
    // SAFETY: không kèm danh sách thuộc tính; `extra` là nơi nhận.
    check(unsafe { (table.init)(filter.0, flags as u32, 0, null(), &mut extra) })?;
    let mut buffer = vec![0u16; BUFFER];
    let mut empty = true;
    for _ in 0..MAX_CHUNKS {
        let mut chunk = STAT_CHUNK::default();
        // SAFETY: `chunk` là nơi nhận.
        match unsafe { (table.get_chunk)(filter.0, &mut chunk) } {
            FILTER_E_END_OF_CHUNKS if empty => return Err(io::ErrorKind::InvalidData.into()),
            FILTER_E_END_OF_CHUNKS => return Ok(()),
            // Phần nhúng không đọc được thì bỏ qua, đọc tiếp phần sau.
            FILTER_E_EMBEDDING_UNAVAILABLE | FILTER_E_LINK_UNAVAILABLE => continue,
            code => check(code)?,
        }
        if chunk.breakType != CHUNK_NO_BREAK && sink(" ").is_break() {
            return Ok(());
        }
        if chunk.flags & CHUNK_TEXT == 0 {
            continue;
        }
        loop {
            // Chừa một chỗ cho số 0 cuối mà vài bộ lọc ghi thêm.
            let mut len = BUFFER as u32 - 1;
            // SAFETY: bộ đệm dài hơn `len` đã báo.
            let code = unsafe { (table.get_text)(filter.0, &mut len, buffer.as_mut_ptr()) };
            // Hết chữ của phần này (hoặc phần này hỏng).
            if code < 0 || len == 0 {
                break;
            }
            let text = String::from_utf16_lossy(&buffer[..(len as usize).min(BUFFER)]);
            empty &= text.trim().is_empty();
            if sink(&text).is_break() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Trong lúc còn sống, luồng này nhường CPU và ổ đĩa cho mọi việc khác, và dùng được COM.
pub struct Quiet(PhantomData<*mut ()>);

impl Quiet {
    pub fn start() -> Self {
        // SAFETY: chỉ đổi luồng hiện tại; đi cặp với Drop, vốn chạy trên cùng luồng vì kiểu này không chuyển luồng được.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        }
        Self(PhantomData)
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        // SAFETY: đi cặp với `start`.
        unsafe {
            CoUninitialize();
            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
        }
    }
}
