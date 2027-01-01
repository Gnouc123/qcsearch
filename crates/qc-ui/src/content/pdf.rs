//! Đọc chữ trong PDF bằng bộ lọc có sẵn của Windows (IFilter).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

use qc_service::security::wide;
use windows_sys::Win32::Storage::IndexServer::{
    CHUNK_NO_BREAK, CHUNK_TEXT, FILTER_E_EMBEDDING_UNAVAILABLE, FILTER_E_END_OF_CHUNKS, FILTER_E_LINK_UNAVAILABLE,
    IFILTER_INIT_APPLY_INDEX_ATTRIBUTES, IFILTER_INIT_CANON_PARAGRAPHS, IFILTER_INIT_CANON_SPACES,
    IFILTER_INIT_HARD_LINE_BREAKS, IFILTER_INIT_INDEXING_ONLY, STAT_CHUNK,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSIDFromString, CoCreateInstance, STGM_READ, STGM_SHARE_DENY_NONE,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
};
use windows_sys::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};
use windows_sys::Win32::UI::Shell::SHCreateStreamOnFileEx;
use windows_sys::core::{GUID, HRESULT};

use super::scan::native_path;
use super::{Sink, pdf_helper};
use crate::com::{Com, Object, Unknown, check};

const IID_IFILTER: GUID = GUID::from_u128(0x89bcb740_6119_101a_bcb7_00dd010655af);
const IID_INITIALIZE_WITH_STREAM: GUID = GUID::from_u128(0xb824b49d_22ac_4161_ac8a_9916e8fa3f7f);
const IID_PERSIST_STREAM: GUID = GUID::from_u128(0x00000109_0000_0000_c000_000000000046);
const BUFFER: usize = 4096;
/// Chống bộ lọc hỏng trả lời mãi không hết.
const MAX_CHUNKS: usize = 1_000_000;
/// Như trên, tính theo số byte chữ của một file. Chữ thật không nhiều đến thế.
const MAX_TEXT: usize = 200 << 20;

/// Các bảng hàm dưới đây đúng thứ tự trong `filter.h`, `propsys.h` và `objidl.h`.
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

/// Tự tìm bộ lọc trong registry và đưa file cho nó dưới dạng luồng. Hàm `LoadIFilter` của Windows
/// chỉ đưa đường dẫn, mà bộ lọc PDF có sẵn không nhận đường dẫn.
fn open(path: &[u16]) -> io::Result<Object> {
    let class = filter_class().ok_or(io::ErrorKind::Unsupported)?;
    let (mut made, mut stream) = (null_mut(), null_mut());
    // SAFETY: `made` là nơi nhận.
    let code = unsafe { CoCreateInstance(&class, null_mut(), CLSCTX_INPROC_SERVER, &IID_IFILTER, &mut made) };
    let filter = Object::take(code, made)?;
    // SAFETY: đường dẫn kết thúc bằng 0; `stream` là nơi nhận.
    let code = unsafe {
        SHCreateStreamOnFileEx(path.as_ptr(), STGM_READ | STGM_SHARE_DENY_NONE, 0, 0, null_mut(), &mut stream)
    };
    let stream = Object::take(code, stream)?;
    if let Ok(target) = filter.cast(&IID_INITIALIZE_WITH_STREAM) {
        // SAFETY: đối tượng vừa nhận là IInitializeWithStream; nó tự giữ thêm một lượt đếm của luồng.
        check(unsafe { (target.table::<InitializeWithStream>().initialize)(target.raw(), stream.raw(), STGM_READ) })?;
    } else {
        let target = filter.cast(&IID_PERSIST_STREAM)?;
        // SAFETY: đối tượng vừa nhận là IPersistStream; nó tự giữ thêm một lượt đếm của luồng.
        check(unsafe { (target.table::<PersistStream>().load)(target.raw(), stream.raw()) })?;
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

/// Việc của tiến trình phụ: đọc các PDF mà [`pdf_helper::Reader`] hỏi, cho đến khi bên hỏi đóng.
pub fn serve() -> io::Result<()> {
    // SAFETY: chỉ đổi cách tiến trình này báo lỗi: PDF làm nó sập thì Windows không hiện hộp thoại.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX) };
    let _quiet = Quiet::start();
    pdf_helper::serve(&mut io::stdin().lock(), &mut io::stdout().lock(), &mut |path, sink| {
        read(&native_path(path), sink)
    })
}

/// PDF không có chữ nào (ảnh quét) cũng là lỗi, để người dùng biết nó chưa được tìm.
/// Phải gọi trong luồng đang có [`Quiet`], vì cần COM.
fn read(path: &Path, sink: Sink) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let filter = open(&path)?;
    // SAFETY: đối tượng đã nhận là IFilter.
    let table: &FilterTable = unsafe { filter.table() };
    let flags = IFILTER_INIT_CANON_PARAGRAPHS
        | IFILTER_INIT_HARD_LINE_BREAKS
        | IFILTER_INIT_CANON_SPACES
        | IFILTER_INIT_APPLY_INDEX_ATTRIBUTES
        | IFILTER_INIT_INDEXING_ONLY;
    let mut extra = 0;
    // SAFETY: không kèm danh sách thuộc tính; `extra` là nơi nhận.
    check(unsafe { (table.init)(filter.raw(), flags as u32, 0, null(), &mut extra) })?;
    let mut buffer = vec![0u16; BUFFER];
    let (mut empty, mut total) = (true, 0);
    for _ in 0..MAX_CHUNKS {
        let mut chunk = STAT_CHUNK::default();
        // SAFETY: `chunk` là nơi nhận.
        match unsafe { (table.get_chunk)(filter.raw(), &mut chunk) } {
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
            let code = unsafe { (table.get_text)(filter.raw(), &mut len, buffer.as_mut_ptr()) };
            // Hết chữ của phần này (hoặc phần này hỏng).
            if code < 0 || len == 0 {
                break;
            }
            let text = String::from_utf16_lossy(&buffer[..(len as usize).min(BUFFER)]);
            empty &= text.trim().is_empty();
            total += text.len();
            if sink(&text).is_break() || total > MAX_TEXT {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Trong lúc còn sống, luồng này nhường CPU và ổ đĩa cho mọi việc khác, và dùng được COM.
pub struct Quiet(#[allow(dead_code)] Com);

impl Quiet {
    pub fn start() -> Self {
        // SAFETY: chỉ đổi luồng hiện tại; đi cặp với Drop, vốn chạy trên cùng luồng vì `Com` không chuyển luồng được.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        Self(Com::start())
    }
}

/// Trong lúc còn sống, luồng đang ở chế độ nền tạm trở lại mức thường. Chỉ dùng cho việc rất ngắn.
pub struct Normal(bool);

impl Normal {
    pub fn start() -> Self {
        // SAFETY: chỉ đổi luồng hiện tại. Luồng không ở chế độ nền thì lời gọi báo lỗi và không đổi gì.
        Self(unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) } != 0)
    }
}

impl Drop for Normal {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: như trên.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        // SAFETY: đi cặp với `start`.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    }
}
