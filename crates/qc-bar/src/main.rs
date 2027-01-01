//! Thanh tác vụ của QCsearch.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    println!("Thanh tác vụ chỉ chạy trên Windows.");
}

/// - không tham số: chạy thử, nằm ngay trên taskbar Windows
/// - `--thay`: thay taskbar Windows
/// - `--mot-minh`: như chạy thử, nhưng làm cả phần việc chỉ cần khi không có Explorer
/// - `--tra-taskbar`: chỉ trả taskbar Windows rồi thoát; chạy được cả khi thanh đã hỏng
/// - `--dong`: bảo thanh đang chạy tự tắt, chờ nó tắt xong
#[cfg(windows)]
fn main() {
    use qc_bar::app::{self, Mode};
    let code = match std::env::args().nth(1).as_deref() {
        Some("--tra-taskbar") => {
            app::stop_running();
            qc_bar::stock::restore();
            0
        }
        Some("--dong") => {
            app::stop_running();
            0
        }
        Some("--mot-minh") => app::start(Mode::Alone),
        Some("--thay") => app::start(Mode::Replace),
        _ => app::start(Mode::Beside),
    };
    std::process::exit(code);
}
