//! Icon nào dùng cho kết quả nào.

use qc_core::protocol::FileHit;

use crate::apps::APPS_FOLDER;
use crate::format::split_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IconKey {
    Folder,
    /// Đuôi file viết thường. Hỏi Windows theo đuôi, không đụng tới file.
    Type(String),
    /// Ứng dụng, hoặc loại file mang icon riêng: phải đọc chính mục đó (đường dẫn WTF-8).
    File(Vec<u8>),
}

impl IconKey {
    pub fn of(hit: &FileHit) -> Self {
        Self::of_path(&hit.path, hit.is_dir)
    }

    pub fn of_path(path: &[u8], is_dir: bool) -> Self {
        if is_dir {
            return Self::Folder;
        }
        let ext = extension(path);
        let own = path.starts_with(APPS_FOLDER.as_bytes()) || ["exe", "lnk", "ico"].contains(&ext.as_str());
        if own { Self::File(path.to_vec()) } else { Self::Type(ext) }
    }
}

/// Đuôi file viết thường, trống nếu không có.
pub fn extension(path: &[u8]) -> String {
    let name = split_path(path).0;
    let ext = name.iter().rposition(|b| *b == b'.').map_or(&b""[..], |i| &name[i + 1..]);
    String::from_utf8_lossy(ext).to_lowercase()
}
