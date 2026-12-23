//! Nhật ký thay đổi (USN Journal): chỉ dùng để biết file nào vừa đổi, trạng thái thật luôn đọc từ bảng file.

use std::collections::BTreeMap;
use std::io;

use crate::file::is_internal;
use crate::record::{FileRef, u16_at, u32_at, u64_at};

pub mod reason {
    pub const DATA_OVERWRITE: u32 = 0x1;
    pub const DATA_EXTEND: u32 = 0x2;
    pub const DATA_TRUNCATION: u32 = 0x4;
    pub const FILE_CREATE: u32 = 0x100;
    pub const FILE_DELETE: u32 = 0x200;
    pub const RENAME_OLD_NAME: u32 = 0x1000;
    pub const RENAME_NEW_NAME: u32 = 0x2000;
    pub const BASIC_INFO_CHANGE: u32 = 0x8000;
    pub const HARD_LINK_CHANGE: u32 = 0x1_0000;
    pub const CLOSE: u32 = 0x8000_0000;

    /// Cần đọc lại ngay.
    pub(super) const NAMES: u32 = FILE_CREATE | FILE_DELETE | RENAME_NEW_NAME | HARD_LINK_CHANGE;
    /// Chỉ đọc lại khi file được đóng, vì trước đó còn thay đổi tiếp.
    pub(super) const CONTENT: u32 = DATA_OVERWRITE | DATA_EXTEND | DATA_TRUNCATION | BASIC_INFO_CHANGE;
    /// Những loại cần nhận từ Windows. Sự kiện đóng file luôn mang theo các loại đã xảy ra trước đó.
    pub const WANTED: u32 = NAMES | CONTENT;
}

pub struct Change {
    pub file: FileRef,
    pub usn: i64,
    /// FILETIME.
    pub time: i64,
    pub reason: u32,
}

/// Đọc một trang nhật ký: vị trí kế tiếp và các thay đổi (bản ghi USN phiên bản 2).
pub fn parse(page: &[u8]) -> io::Result<(i64, Vec<Change>)> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "nhật ký thay đổi có dạng lạ");
    let next = u64_at(page, 0).ok_or_else(bad)? as i64;
    let mut out = Vec::new();
    let mut at = 8;
    while at < page.len() {
        let len = u32_at(page, at).ok_or_else(bad)? as usize;
        let r = page.get(at..at + len).filter(|r| r.len() >= 60).ok_or_else(bad)?;
        if u16_at(r, 4) != Some(2) {
            return Err(bad());
        }
        let field = |at| u64_at(r, at).ok_or_else(bad);
        if let Some(file) = FileRef::new(field(8)?) {
            let reason = u32_at(r, 0x28).ok_or_else(bad)?;
            out.push(Change { file, usn: field(0x18)? as i64, time: field(0x20)? as i64, reason });
        }
        at += len;
    }
    Ok((next, out))
}

/// Các bản ghi cần đọc lại, đã gộp. Giá trị là số thứ tự của file đã bị xóa hẳn, nếu có.
#[derive(Default)]
pub struct Dirty(pub(crate) BTreeMap<u32, Option<u16>>);

impl Dirty {
    pub fn add(&mut self, c: &Change) {
        let now = c.reason & reason::NAMES != 0;
        let closed = c.reason & reason::CLOSE != 0 && c.reason & reason::CONTENT != 0;
        if (now || closed) && !is_internal(c.file.record) {
            let gone = self.0.entry(c.file.record).or_default();
            if c.reason & reason::FILE_DELETE != 0 {
                *gone = Some(c.file.seq);
            }
        }
    }

    pub fn add_record(&mut self, record: u32) {
        self.0.entry(record).or_default();
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
