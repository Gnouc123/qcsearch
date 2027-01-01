//! Canh `qcbar.exe`.
#![allow(unsafe_code)]

use std::process::Command;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use qc_bar::stock;
use qc_look::window::wide;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MB_ICONWARNING, MB_SETFOREGROUND, MessageBoxW, SM_SHUTTINGDOWN,
};

use crate::restart::Restart;

/// Chờ taskbar Windows hiện ra lúc mới đăng nhập, để đọc đúng trạng thái của nó trước khi ẩn.
const EXPLORER: Duration = Duration::from_secs(30);

/// Chỉ một người canh cho mỗi phiên đăng nhập.
fn is_first() -> bool {
    // SAFETY: tên kết thúc bằng 0. Handle được giữ đến khi tiến trình tắt, Windows tự đóng.
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, wide(r"Local\QCsearch.CanhThanh").as_ptr());
        !m.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

fn say(text: &str) {
    let (text, title) = (wide(text), wide("QCsearch"));
    // SAFETY: hai chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONWARNING | MB_SETFOREGROUND) };
}

/// Mở thanh và canh đến khi người dùng tự tắt nó.
pub fn watch() -> std::io::Result<()> {
    if !is_first() {
        return Ok(());
    }
    let bar = std::env::current_exe()?.with_file_name("qcbar.exe");
    let started = Instant::now();
    while stock::taskbars().is_empty() && started.elapsed() < EXPLORER {
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut restart = Restart::default();
    loop {
        let code = Command::new(&bar).arg("--thay").status().ok().and_then(|s| s.code());
        // SAFETY: không nhận con trỏ.
        let closing = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0;
        if code == Some(qc_bar::app::DONE) || closing {
            return Ok(());
        }
        if !restart.failed(Instant::now()) {
            stock::restore();
            say(
                "Thanh QCsearch bị lỗi nên đã trả lại taskbar của Windows.\n\nMuốn thử lại: mở Cài đặt của QCsearch, tắt rồi bật lại mục dùng thanh QCsearch.",
            );
            return Ok(());
        }
    }
}
