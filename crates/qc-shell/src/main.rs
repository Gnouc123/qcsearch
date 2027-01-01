//! Canh thanh tác vụ của QCsearch.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    println!("Chỉ chạy trên Windows.");
}

/// `--canh-thanh`: mở thanh tác vụ thay taskbar Windows và canh nó. Không có tham số thì không làm gì, để bấm
/// nhầm vào file này không đổi taskbar.
#[cfg(windows)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--canh-thanh") && qc_shell::watch::watch().is_err() {
        qc_bar::stock::restore();
        std::process::exit(1);
    }
}
