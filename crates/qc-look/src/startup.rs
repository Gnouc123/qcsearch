//! Những gì tự chạy khi đăng nhập, của riêng tài khoản này.
#![allow(unsafe_code)]

use std::io;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use crate::window::wide;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Người canh thanh tác vụ. Có mục này nghĩa là người dùng đang chọn dùng thanh QCsearch thay taskbar Windows.
pub const BAR: &str = "QCsearchThanh";

pub fn has(name: &str) -> bool {
    let (key, name) = (wide(RUN), wide(name));
    let none = null_mut();
    // SAFETY: tên kết thúc bằng 0; không nhận dữ liệu, chỉ hỏi có hay không.
    let code = unsafe {
        let data = null_mut();
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, none, data, null_mut())
    };
    code == ERROR_SUCCESS
}

/// Tự chạy `command` khi đăng nhập; `None` để thôi.
pub fn set(name: &str, command: Option<&str>) -> io::Result<()> {
    let (key, name) = (wide(RUN), wide(name));
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi; độ dài tính cả số 0 cuối.
    let code = unsafe {
        match command.map(wide) {
            None => match RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                other => other,
            },
            Some(c) => {
                let (data, len) = (c.as_ptr().cast(), size_of_val(c.as_slice()) as u32);
                RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, data, len)
            }
        }
    };
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

/// Người canh đang được khai là giao diện của riêng tài khoản này, thay cho Explorer.
pub fn is_account_shell() -> bool {
    let (mut text, mut len) = ([0u16; 1024], 2048);
    // SAFETY: các tên kết thúc bằng 0; độ dài tính bằng byte, khớp với bộ đệm.
    let code = unsafe {
        let (key, name) = (wide(WINLOGON), wide("Shell"));
        let (key, name, data) = (key.as_ptr(), name.as_ptr(), text.as_mut_ptr().cast());
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, null_mut(), data, &mut len)
    };
    code == ERROR_SUCCESS && String::from_utf16_lossy(&text).to_lowercase().contains("qcshell.exe")
}

/// Bỏ thiết lập "không dùng Explorer" của riêng tài khoản này. Giao diện do chương trình khác khai thì để yên.
/// Explorer chỉ dựng taskbar khi nó là giao diện được khai, nên phải gọi hàm này trước khi mở nó.
pub fn forget_shell() {
    if is_account_shell() {
        // SAFETY: các tên kết thúc bằng 0.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(WINLOGON).as_ptr(), wide("Shell").as_ptr()) };
    }
}
