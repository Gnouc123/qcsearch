//! Trả Explorer. Mọi đường cứu đều đi qua đây, nên file này phải ngắn và không phụ thuộc phần nào khác.
#![allow(unsafe_code)]

use std::path::PathBuf;

use qc_look::window::wide;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW};

const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

/// Có file này thì người canh luôn mở Explorer. Chỉ quản trị viên tạo được; từ môi trường cứu hộ chỉ cần tạo một
/// file trống là về được Windows như cũ.
pub fn is_ordered() -> bool {
    std::env::var_os("ProgramData").is_some_and(|p| PathBuf::from(p).join(r"QCsearch\ve-explorer.txt").exists())
}

/// Bỏ thiết lập "không dùng Explorer" của riêng tài khoản này.
pub fn forget_shell() {
    // Explorer chỉ dựng taskbar khi nó là giao diện được khai của tài khoản, nên phải xóa trước khi mở nó.
    // SAFETY: các tên kết thúc bằng 0. Không có giá trị này thì lời gọi chỉ báo lỗi.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(WINLOGON).as_ptr(), wide("Shell").as_ptr()) };
}

pub fn open_explorer() -> std::io::Result<()> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(PathBuf::from(windows).join("explorer.exe")).spawn().map(|_| ())
}

/// Người canh đang được khai là giao diện của riêng tài khoản này.
pub fn is_account_shell() -> bool {
    let (mut text, mut len) = ([0u16; 1024], 2048);
    // SAFETY: các tên kết thúc bằng 0; độ dài tính bằng byte, khớp với bộ đệm.
    let code = unsafe {
        let (key, name) = (wide(WINLOGON), wide("Shell"));
        let (key, name, kind) = (key.as_ptr(), name.as_ptr(), std::ptr::null_mut());
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, kind, text.as_mut_ptr().cast(), &mut len)
    };
    code == 0 && String::from_utf16_lossy(&text).to_lowercase().contains("qcshell.exe")
}
