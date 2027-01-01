//! Bật và tắt thanh tác vụ QCsearch. Thanh là chương trình riêng nằm cạnh QCsearch.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use qc_look::startup;

const BAR: &str = "qcbar.exe";
const WATCHER: &str = "qcshell.exe";
const WATCH: &str = "--canh-thanh";

fn beside(name: &str) -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(name))
}

/// Người dùng đang chọn dùng thanh QCsearch.
pub fn is_wanted() -> bool {
    startup::has(startup::BAR)
}

/// Bật hoặc tắt, từ nay về sau.
pub fn set(on: bool) -> io::Result<()> {
    if !on {
        startup::set(startup::BAR, None)?;
        return close(&beside(BAR)?);
    }
    let (bar, watcher) = (beside(BAR)?, beside(WATCHER)?);
    if !bar.exists() || !watcher.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "thiếu file của thanh tác vụ, hãy cài lại QCsearch"));
    }
    Command::new(&watcher).arg(WATCH).spawn()?;
    startup::set(startup::BAR, Some(&format!("\"{}\" {WATCH}", watcher.display())))
}

/// Mở lại thanh nếu người dùng đang chọn dùng nó. Đang chạy rồi thì người canh mới tự thôi.
pub fn start_if_wanted() {
    if is_wanted()
        && let Ok(watcher) = beside(WATCHER)
    {
        // Không mở được thì taskbar Windows vẫn còn đó.
        _ = Command::new(watcher).arg(WATCH).spawn();
    }
}

/// Đóng thanh và trả taskbar Windows, kể cả khi thanh đã hỏng. Không đổi lựa chọn của người dùng.
pub fn close(bar: &Path) -> io::Result<()> {
    if bar.exists() {
        Command::new(bar).arg("--tra-taskbar").status()?;
    }
    Ok(())
}

/// Như [`close`], với thanh trong thư mục `folder`.
pub fn close_in(folder: &Path) -> io::Result<()> {
    close(&folder.join(BAR))
}
