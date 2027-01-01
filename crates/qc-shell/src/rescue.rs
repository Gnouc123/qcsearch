//! Trả Explorer. Mọi đường cứu đều đi qua đây, nên file này phải ngắn và không phụ thuộc phần nào khác.

use std::path::PathBuf;

pub use qc_look::startup::{forget_shell, is_account_shell};

/// Có file này thì người canh luôn mở Explorer. Chỉ quản trị viên tạo được; từ môi trường cứu hộ chỉ cần tạo một
/// file trống là về được Windows như cũ.
pub fn is_ordered() -> bool {
    std::env::var_os("ProgramData").is_some_and(|p| PathBuf::from(p).join(r"QCsearch\ve-explorer.txt").exists())
}

pub fn open_explorer() -> std::io::Result<()> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::process::Command::new(PathBuf::from(windows).join("explorer.exe")).spawn().map(|_| ())
}
