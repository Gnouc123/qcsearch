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
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSIDFromString, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    STGM_READ, STGM_SHARE_DENY_NONE,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};
use windows_sys::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows_sys::core::{GUID, HRESULT, PCWSTR};

use super::Sink;

const IID_IFILTER: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);
const IID_INITIALIZE_WITH_STREAM: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
const IID_PERSIST_STREAM: GUID = GUID::from_u128(0x00000109_0000_0000_c000_000000000046);
const BUFFER: usize = 4096;
/// Chống bộ lọc hỏng trả lời mãi không hết.
const MAX_CHUNKS: usize = 1_000_000;

type LoadIFilter = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;

type Query = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
type Count = unsafe extern "system" fn(*mut c_void) -> u32;

/// Các bảng hàm dưới đây đúng thứ tự trong `unknwn.h`, `filter.h`, `propsys.h` và `objidl.h`.
#[repr(C)]
struct Unknown {
    query: Query,
    add_ref: Count,
    release: Count,
}

#[repr(C)]
struct FilterTable {
    unknown: Unknown,
    init: unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void, *mut u32) -> HRESULT,
    get_chunk: unsafe extern "system" fn(*mut c_void, *mut STAT_CHUNK) -> HRESULT,
    get_text: unsafe extern "system" fn(*mut c_void, *mut u32, *mut u16) -> HRESULT,
}

#[repr(C)]
struct InitializeWithStream {
    unknown: Unknown,
    initialize: unsafe extern "system" fn(*mut c_void, *mut c_void, u32) -> HRESULT,
}

#[repr(C)]
struct PersistStream {
    unknown: Unknown,
    get_class: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    is_dirty: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    load: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

/// Một con trỏ COM, tự trả lại khi xong.
struct Object(*mut c_void);

impl Object {
    fn take(code: HRESULT, pointer: *mut c_void) -> io::Result<Self> {
        check(code)?;
        if pointer.is_null() { Err(io::ErrorKind::Unsupported.into()) } else { Ok(Self(pointer)) }
    }

    fn unknown(&self) -> &Unknown {
        // SAFETY: đối tượng COM bắt đầu bằng con trỏ tới bảng hàm, và ba hàm đầu có ở mọi đối tượng.
        unsafe { &**self.0.cast::<*const Unknown>() }
    }

    fn cast(&self, id: &GUID) -> io::Result<Self> {
        let mut out = null_mut();
        // SAFETY: `out` là nơi nhận.
        let code = unsafe { (self.unknown().query)(self.0, id, &mut out) };
        Self::take(code, out)
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: mỗi `Object` giữ đúng một lượt đếm.
        unsafe { (self.unknown().release)(self.0) };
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

/// Để Windows tự chọn và nạp bộ lọc.
fn by_windows(path: &[u16]) -> io::Result<Object> {
    let load = load_ifilter().ok_or(io::ErrorKind::Unsupported)?;
    let mut out = null_mut();
    // SAFETY: đường dẫn kết thúc bằng 0; `out` là nơi nhận.
    let code = unsafe { load(path.as_ptr(), null_mut(), &mut out) };
    Object::take(code, out)?.cast(&IID_IFILTER)
}

/// Tự tìm bộ lọc trong registry và đưa file cho nó dưới dạng luồng: nhiều bộ lọc không nhận đường dẫn.
fn by_stream(path: &[u16]) -> io::Result<Object> {
    let class = filter_class().ok_or(io::ErrorKind::Unsupported)?;
    let (mut made, mut stream) = (null_mut(), null_mut());
    // SAFETY: `made` là nơi nhận.
    let code = unsafe { CoCreateInstance(&class, null_mut(), CLSCTX_INPROC_SERVER, &IID_IFILTER, &mut made) };
    let filter = Object::take(code, made)?;
    eprintln!("CHẨN ĐOÁN đã tạo bộ lọc");
    // SAFETY: đường dẫn kết thúc bằng 0; `stream` là nơi nhận.
    let code = unsafe {
        SHCreateStreamOnFileEx(path.as_ptr(), STGM_READ | STGM_SHARE_DENY_NONE, 0, 0, null_mut(), &mut stream)
    };
    let stream = Object::take(code, stream)?;
    if let Ok(target) = filter.cast(&IID_INITIALIZE_WITH_STREAM) {
        // SAFETY: đối tượng vừa nhận là IInitializeWithStream; nó tự giữ thêm một lượt đếm của luồng.
        check(unsafe {
            let table = &**target.0.cast::<*const InitializeWithStream>();
            (table.initialize)(target.0, stream.0, STGM_READ)
        })?;
    } else {
        let target = filter.cast(&IID_PERSIST_STREAM)?;
        // SAFETY: đối tượng vừa nhận là IPersistStream; nó tự giữ thêm một lượt đếm của luồng.
        check(unsafe {
            let table = &**target.0.cast::<*const PersistStream>();
            (table.load)(target.0, stream.0)
        })?;
    }
    Ok(filter)
}

fn filter_class() -> Option<GUID> {
    let handler = class_value(r".pdf\PersistentHandler")?;
    let key = format!(r"CLSID\{handler}\PersistentAddinsRegistered\{{89BCB740-6119-101A-BCB7-00DD010655AF}}");
    let text = class_value(&key)?;
    let mut class = GUID::from_u128(0);
    // SAFETY: chuỗi kết thúc bằng 0; `class` là nơi nhận.
    (unsafe { CLSIDFromString(wide(&text).as_ptr(), &mut class) } >= 0).then_some(class)
}

/// Giá trị mặc định của một khóa trong `HKEY_CLASSES_ROOT`.
fn class_value(key: &str) -> Option<String> {
    let mut text = [0u16; 128];
    let mut len = size_of_val(&text) as u32;
    // SAFETY: tên khóa kết thúc bằng 0; bộ đệm đúng cỡ đã báo.
    let code = unsafe {
        let to = text.as_mut_ptr().cast();
        RegGetValueW(HKEY_CLASSES_ROOT, wide(key).as_ptr(), null(), RRF_RT_REG_SZ, null_mut(), to, &mut len)
    };
    let end = text.iter().position(|u| *u == 0)?;
    (code == 0).then(|| String::from_utf16_lossy(&text[..end]))
}

/// PDF không có chữ nào (ảnh quét) cũng là lỗi, để người dùng biết nó chưa được tìm.
/// Phải gọi trong luồng đang có [`Quiet`], vì cần COM.
pub fn read(path: &Path, sink: Sink) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let filter = by_windows(&path)
        .or_else(|e| {
            eprintln!("CHẨN ĐOÁN LoadIFilter: {e}");
            by_stream(&path)
        })
        .inspect_err(|e| eprintln!("CHẨN ĐOÁN by_stream: {e}"))?;
    // SAFETY: đối tượng đã nhận là IFilter.
    let table = unsafe { &**filter.0.cast::<*const FilterTable>() };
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
    eprintln!("CHẨN ĐOÁN init xong");
    for _ in 0..MAX_CHUNKS {
        let mut chunk = STAT_CHUNK::default();
        // SAFETY: `chunk` là nơi nhận.
        let code = unsafe { (table.get_chunk)(filter.0, &mut chunk) };
        eprintln!("CHẨN ĐOÁN chunk {code:x} flags {} break {}", chunk.flags, chunk.breakType);
        match code {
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
            eprintln!("CHẨN ĐOÁN text {code:x} {text:?}");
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
