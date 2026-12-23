//! Đọc bảng file ($MFT) và nhật ký thay đổi (USN Journal) của ổ NTFS. Chỉ đọc, không ghi.

pub mod check;
pub mod disk;
pub mod file;
pub mod live;
pub mod map;
mod record;
pub mod scan;
pub mod usn;
#[cfg(windows)]
pub mod win;
