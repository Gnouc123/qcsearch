//! Đọc file từ điển bằng cách ánh xạ vào bộ nhớ: Windows chỉ nạp những trang được dùng tới.
#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::null;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
};

pub struct Map {
    start: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}

impl Map {
    /// File trống là lỗi.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = File::open(path)?;
        let len = usize::try_from(file.metadata()?.len()).map_err(io::Error::other)?;
        // SAFETY: handle của file còn mở; handle ánh xạ được kiểm tra và đóng một lần. Vùng nhớ giữ file mở
        // cho đến khi được trả lại.
        unsafe {
            let mapping = CreateFileMappingW(file.as_raw_handle(), null(), PAGE_READONLY, 0, 0, null());
            if mapping.is_null() {
                return Err(io::Error::last_os_error());
            }
            let start = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
            let error = io::Error::last_os_error();
            CloseHandle(mapping);
            if start.Value.is_null() { Err(error) } else { Ok(Self { start, len }) }
        }
    }
}

impl AsRef<[u8]> for Map {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: vùng nhớ dài ít nhất `len`, chỉ đọc, và sống cùng `self`. Windows không cho cắt ngắn file đang
        // được ánh xạ; file nằm trong Program Files nên chỉ admin mới ghi được.
        unsafe { std::slice::from_raw_parts(self.start.Value.cast(), self.len) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: vùng nhớ do `open` tạo, chỉ trả lại một lần.
        unsafe { UnmapViewOfFile(self.start) };
    }
}
