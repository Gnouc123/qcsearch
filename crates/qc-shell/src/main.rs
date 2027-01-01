//! Canh thanh tác vụ của QCsearch.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    println!("Chỉ chạy trên Windows.");
}

/// - `--canh-thanh`: mở thanh tác vụ thay taskbar Windows và canh nó, khi Explorer vẫn chạy
/// - không tham số: làm giao diện thay Explorer. Đang có Explorer thì không làm gì, nên bấm nhầm vào file này
///   không đổi gì.
#[cfg(windows)]
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--canh-thanh") => {
            if qc_shell::watch::watch().is_err() {
                qc_bar::stock::restore();
                std::process::exit(1);
            }
        }
        None => qc_shell::shell::run(),
        Some(_) => {}
    }
}
