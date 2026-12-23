//! Chép chữ vào bộ nhớ tạm của Windows.
#![allow(unsafe_code)]

use std::io;
use std::time::Duration;

use qc_service::security::wide;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;

/// `window` sẽ là chủ của bộ nhớ tạm. Gọi trên luồng của cửa sổ đó.
pub fn copy(window: HWND, text: &str) -> io::Result<()> {
    let text = wide(text);
    // Phần mềm khác có thể đang giữ bộ nhớ tạm trong chốc lát.
    // SAFETY: cửa sổ còn sống trong lúc gọi.
    let open = || unsafe { OpenClipboard(window) != 0 };
    let opened = (0..10).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
        open()
    });
    if !opened {
        return Err(io::Error::last_os_error());
    }
    let put = || {
        // SAFETY: bộ nhớ tạm đang mở; vùng nhớ đủ chỗ cho cả số 0 cuối. Khi thành công Windows giữ vùng nhớ đó,
        // khi lỗi thì ta trả lại.
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
            if memory.is_null() {
                return Err(io::Error::last_os_error());
            }
            let to = GlobalLock(memory);
            if !to.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), to.cast(), text.len());
                GlobalUnlock(memory);
                EmptyClipboard();
                if !SetClipboardData(CF_UNICODETEXT, memory).is_null() {
                    return Ok(());
                }
            }
            let error = io::Error::last_os_error();
            GlobalFree(memory);
            Err(error)
        }
    };
    let result = put();
    // SAFETY: đã mở ở trên.
    unsafe { CloseClipboard() };
    result
}
