//! Icon nào dùng cho kết quả nào.

use qc_core::protocol::FileHit;

use crate::format::split_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconKey {
    Folder,
    /// Đuôi file viết thường. Hỏi Windows theo đuôi, không đụng tới file.
    Type(String),
    /// Loại file mang icon riêng: phải đọc chính file đó (đường dẫn WTF-8).
    File(Vec<u8>),
}

impl IconKey {
    pub fn of(hit: &FileHit) -> Self {
        if hit.is_dir {
            return Self::Folder;
        }
        let ext = extension(&hit.path);
        if ["exe", "lnk", "ico"].contains(&ext.as_str()) { Self::File(hit.path.clone()) } else { Self::Type(ext) }
    }
}

/// Đuôi file viết thường, trống nếu không có.
pub fn extension(path: &[u8]) -> String {
    let name = split_path(path).0;
    let ext = name.iter().rposition(|b| *b == b'.').map_or(&b""[..], |i| &name[i + 1..]);
    String::from_utf8_lossy(ext).to_lowercase()
}
