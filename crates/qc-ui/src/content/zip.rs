//! Đọc file nén ZIP, chỉ những gì file Office cần.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::ControlFlow;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

/// Danh sách file bên trong lớn hơn mức này thì coi là hỏng.
const MAX_LIST: u32 = 16 << 20;
const BLOCK: usize = 32 << 10;

pub struct Entry {
    pub name: String,
    packed: bool,
    size: u32,
    at: u32,
}

pub struct Archive<R> {
    file: R,
    pub entries: Vec<Entry>,
}

fn broken() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*b.get(at..)?.first_chunk()?))
}

impl<R: Read + Seek> Archive<R> {
    pub fn open(mut file: R) -> io::Result<Self> {
        // Mục lục được chỉ ra ở cuối file, trước một lời ghi chú dài tối đa 65.535 byte.
        let len = file.seek(SeekFrom::End(0))?;
        let mut end = vec![0; len.min(65_535 + 22) as usize];
        file.seek(SeekFrom::Start(len - end.len() as u64))?;
        file.read_exact(&mut end)?;
        let at = end.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or_else(broken)?;
        let (size, start) = u32_at(&end, at + 12).zip(u32_at(&end, at + 16)).ok_or_else(broken)?;
        if size > MAX_LIST || u64::from(start) + u64::from(size) > len {
            return Err(broken());
        }
        let mut list = vec![0; size as usize];
        file.seek(SeekFrom::Start(start.into()))?;
        file.read_exact(&mut list)?;
        let mut entries = Vec::new();
        let mut rest = list.as_slice();
        while !rest.is_empty() {
            let (entry, next) = parse_entry(rest).ok_or_else(broken)?;
            entries.extend(entry);
            rest = next;
        }
        Ok(Self { file, entries })
    }

    /// Đưa nội dung đã giải nén của mục thứ `index` cho `sink`, từng khối nhỏ.
    /// `left` là số byte còn được phép giải nén.
    pub fn read(
        &mut self,
        index: usize,
        left: &mut u64,
        mut sink: impl FnMut(&[u8]) -> ControlFlow<()>,
    ) -> io::Result<ControlFlow<()>> {
        let e = &self.entries[index];
        let mut head = [0; 30];
        self.file.seek(SeekFrom::Start(e.at.into()))?;
        self.file.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(broken());
        }
        // Độ dài tên và phần phụ ở đây có thể khác trong mục lục.
        let skip = [26, 28].into_iter().filter_map(|i| u16_at(&head, i)).map(i64::from).sum();
        self.file.seek(SeekFrom::Current(skip))?;
        let mut source = (&mut self.file).take(e.size.into());
        let mut give = |bytes: &[u8]| {
            *left = left.checked_sub(bytes.len() as u64).ok_or(io::ErrorKind::FileTooLarge)?;
            io::Result::Ok(sink(bytes))
        };
        let mut input = vec![0; BLOCK];
        if !e.packed {
            loop {
                match source.read(&mut input)? {
                    0 if source.limit() > 0 => return Err(broken()),
                    0 => return Ok(ControlFlow::Continue(())),
                    n if give(&input[..n])?.is_break() => return Ok(ControlFlow::Break(())),
                    _ => {}
                }
            }
        }
        let mut state = InflateState::new_boxed(DataFormat::Raw);
        let mut output = vec![0; BLOCK];
        let (mut from, mut to) = (0, 0);
        loop {
            if from == to {
                (from, to) = (0, source.read(&mut input)?);
            }
            let r = inflate(&mut state, &input[from..to], &mut output, MZFlush::None);
            from += r.bytes_consumed;
            if r.bytes_written > 0 && give(&output[..r.bytes_written])?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
            match r.status {
                Ok(MZStatus::StreamEnd) => return Ok(ControlFlow::Continue(())),
                Ok(_) if r.bytes_consumed + r.bytes_written > 0 => {}
                _ => return Err(broken()),
            }
        }
    }
}

/// Một dòng của mục lục và phần còn lại. Mục có mật khẩu hoặc nén kiểu lạ thì bỏ qua.
fn parse_entry(b: &[u8]) -> Option<(Option<Entry>, &[u8])> {
    if !b.starts_with(b"PK\x01\x02") {
        return None;
    }
    let long = |at| u16_at(b, at).map(usize::from);
    let (flags, method, size, at) = (u16_at(b, 8)?, u16_at(b, 10)?, u32_at(b, 20)?, u32_at(b, 42)?);
    let name_end = 46 + long(28)?;
    let name = String::from_utf8_lossy(b.get(46..name_end)?).into_owned();
    let rest = b.get(name_end + long(30)? + long(32)?..)?;
    let readable = flags & 1 == 0 && matches!(method, 0 | 8);
    Some((readable.then_some(Entry { name, packed: method == 8, size, at }), rest))
}
