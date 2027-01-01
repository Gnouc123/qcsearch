//! Nơi lưu của thanh: `%LOCALAPPDATA%\QCsearch\thanh`. Nhật ký chỉ ghi việc của thanh, không ghi tên cửa sổ hay
//! tên mạng.

use std::io::Write;
use std::path::PathBuf;

fn folder() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("QCsearch").join("thanh");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder)
}

/// Chỗ của các biểu tượng.
pub fn icons() -> Option<PathBuf> {
    Some(folder()?.join("bieu-tuong.txt"))
}

/// Các ứng dụng đã ghim. Chưa có file này nghĩa là chưa lấy từ taskbar Windows.
pub fn pins() -> Option<PathBuf> {
    Some(folder()?.join("ghim.txt"))
}

/// Bản chép các lối tắt lấy từ taskbar Windows.
pub fn links() -> Option<PathBuf> {
    Some(folder()?.join("ghim"))
}

/// Trạng thái của taskbar Windows trước khi bị ẩn. Còn file này nghĩa là chưa trả lại.
pub fn stock() -> Option<PathBuf> {
    Some(folder()?.join("taskbar-cu.txt"))
}

pub fn log(text: &str) {
    const MOST: u64 = 100_000;
    let Some(path) = folder().map(|f| f.join("nhat-ky.txt")) else { return };
    if path.metadata().is_ok_and(|m| m.len() > MOST) {
        _ = std::fs::rename(&path, path.with_file_name("nhat-ky-cu.txt"));
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        _ = writeln!(file, "{now} {text}");
    }
}
