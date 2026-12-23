//! Đọc trạng thái hiện tại của một file từ bảng file.

use std::io;

use crate::disk::{Geometry, ReadAt, RecordSource, attribute_list};
use crate::record::{Facts, FileRef, Record, Sealed, listed_records, unseal};

/// Bản ghi dưới số này là của riêng NTFS, trừ thư mục gốc.
const FIRST_USER: u32 = 16;
pub const ROOT: u32 = 5;

pub fn is_internal(record: u32) -> bool {
    record < FIRST_USER && record != ROOT
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileState {
    pub seq: u16,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u32,
    /// Thư mục cha và tên (WTF-8), mỗi hard link một mục.
    pub links: Vec<(FileRef, Vec<u8>)>,
}

/// Nơi đọc được cả bản ghi lẫn byte trên ổ.
pub trait FileSource: ReadAt + RecordSource {
    fn layout(&self) -> &Geometry;
}

impl<R: ReadAt> FileSource for crate::disk::Disk<R> {
    fn layout(&self) -> &Geometry {
        &self.geometry
    }
}

fn read<'a>(src: &impl RecordSource, number: u32, buf: &'a mut Vec<u8>) -> io::Result<Option<Record<'a>>> {
    if !src.record(number, buf)? {
        return Ok(None);
    }
    // Khi hỏi qua Windows, số kiểm tra cuối sector có thể đã được bỏ sẵn: lúc đó dùng nguyên bản ghi.
    if unseal(buf) == Sealed::Empty {
        return Ok(None);
    }
    Ok(Some(Record(buf)).filter(Record::in_use))
}

/// `None` nếu bản ghi không còn là một file.
pub fn load(src: &impl FileSource, number: u32) -> io::Result<Option<FileState>> {
    let mut buf = Vec::new();
    let Some(r) = read(src, number, &mut buf)? else { return Ok(None) };
    if r.base().is_some() {
        return Ok(None);
    }
    let mut facts = Facts::default();
    facts.read(r);
    let (seq, is_dir) = (r.seq(), r.is_dir());
    if let Some(list) = attribute_list(src, src.layout(), r)? {
        let mut more: Vec<u32> = listed_records(&list).into_iter().map(|l| l.1).filter(|n| *n != number).collect();
        more.sort_unstable();
        more.dedup();
        for ext in more {
            let mut buf = Vec::new();
            if let Some(e) = read(src, ext, &mut buf)?
                && e.base() == Some(FileRef { record: number, seq })
            {
                facts.read(e);
            }
        }
    }
    let size = if is_dir { 0 } else { facts.size.unwrap_or(0) };
    Ok(Some(FileState { seq, is_dir, size, mtime: facts.mtime.unwrap_or(0), links: facts.links }))
}
