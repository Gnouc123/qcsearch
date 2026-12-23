//! Vùng nhớ chứa tên file.
//!
//! `fold` nối liền tên đã bỏ dấu của mọi mục để quét một mạch. Sau mỗi tên là một byte
//! vừa ngăn cách vừa cho biết cách dựng lại tên gốc:
//!
//! - [`PLAIN`]: tên gốc trùng bản bỏ dấu, không lưu gì thêm.
//! - [`CASED`]: tên ASCII có chữ hoa, lưu thêm 1 bit cho mỗi ký tự.
//! - [`RAW`]: tên có dấu, lưu thêm nguyên bản (2 byte độ dài + WTF-8).
//!
//! Phần lưu thêm nằm nối tiếp trong `extra`. Chỉ ghi vị trí cho mỗi [`STRIDE`] mục,
//! các mục ở giữa được tính bằng cách cộng dồn.

use std::io::{self, Read, Write};
use std::ops::Range;

use memchr::memmem::Finder;

use crate::store::{Loader, Saver, corrupt};
use crate::text::fold_wtf8;

pub(crate) const PLAIN: u8 = 0;
pub(crate) const CASED: u8 = 1;
pub(crate) const RAW: u8 = 2;
/// Byte không bao giờ có trong UTF-8/WTF-8, dùng để xóa tên cũ tại chỗ.
const ERASED: u8 = 0xFF;
const STRIDE: usize = 32;

/// Thêm phần tử mà không để `Vec` tăng gấp đôi dung lượng.
pub(crate) fn push_tight<T>(v: &mut Vec<T>, x: T) {
    reserve_tight(v, 1);
    v.push(x);
}

fn reserve_tight<T>(v: &mut Vec<T>, extra: usize) {
    if v.capacity() - v.len() < extra {
        v.reserve_exact(extra.max(v.len() / 8).max(256));
    }
}

#[derive(Default)]
pub(crate) struct Names {
    fold: Vec<u8>,
    /// Vị trí bắt đầu của từng tên. Luôn tăng dần.
    starts: Vec<u32>,
    extra: Vec<u8>,
    extra_at: Vec<u32>,
}

impl Names {
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// Còn chỗ cho một tên dài `len` byte nữa không (vị trí lưu bằng `u32`).
    pub fn has_room(&self, len: usize) -> bool {
        // Bỏ dấu và chữ thường có thể làm vài ký tự dài ra, nên chừa dư.
        self.fold.len() + len * 3 < u32::MAX as usize && self.extra.len() + len + 2 < u32::MAX as usize
    }

    fn begin_entry(&mut self) {
        if self.len().is_multiple_of(STRIDE) {
            push_tight(&mut self.extra_at, self.extra.len() as u32);
        }
        push_tight(&mut self.starts, self.fold.len() as u32);
    }

    pub fn push(&mut self, name: &[u8]) {
        debug_assert!(name.len() <= usize::from(u16::MAX));
        self.begin_entry();
        let start = self.fold.len();
        reserve_tight(&mut self.fold, name.len() * 3 + 1);
        fold_wtf8(name, &mut self.fold);
        let kind = if self.fold[start..] == *name {
            PLAIN
        } else if name.is_ascii() {
            reserve_tight(&mut self.extra, name.len().div_ceil(8));
            self.extra.extend(
                name.chunks(8)
                    .map(|c| c.iter().enumerate().fold(0, |m, (i, b)| m | u8::from(b.is_ascii_uppercase()) << i)),
            );
            CASED
        } else {
            reserve_tight(&mut self.extra, name.len() + 2);
            self.extra.extend_from_slice(&(name.len() as u16).to_le_bytes());
            self.extra.extend_from_slice(name);
            RAW
        };
        self.fold.push(kind);
    }

    /// Vị trí byte ngăn cách ngay sau tên `i`.
    fn end(&self, i: usize) -> usize {
        self.starts.get(i + 1).map_or(self.fold.len(), |s| *s as usize) - 1
    }

    pub fn start(&self, i: usize) -> usize {
        self.starts.get(i).map_or(self.fold.len(), |s| *s as usize)
    }

    pub fn fold(&self, i: usize) -> &[u8] {
        &self.fold[self.start(i)..self.end(i)]
    }

    /// Gọi `found` cho mỗi tên trong `range` có chứa chuỗi của `needle`, theo thứ tự.
    pub fn find_all(&self, needle: &Finder, range: Range<usize>, mut found: impl FnMut(u32, &[u8])) {
        let limit = self.start(range.end);
        let mut i = range.start;
        let mut from = self.start(i);
        while let Some(at) = needle.find(&self.fold[from..limit]) {
            let at = from + at;
            // Tên sau bắt đầu ở đâu thì tên này hết ở đó; `at` luôn thuộc một tên trong `range`.
            while self.start(i + 1) <= at {
                i += 1;
            }
            found(i as u32, self.fold(i));
            i += 1;
            from = self.start(i);
        }
    }

    pub fn has_marks(&self, i: usize) -> bool {
        self.fold[self.end(i)] == RAW
    }

    fn extra_len(&self, i: usize, at: usize) -> usize {
        match self.fold[self.end(i)] {
            CASED => (self.end(i) - self.start(i)).div_ceil(8),
            RAW => 2 + usize::from(u16::from_le_bytes([self.extra[at], self.extra[at + 1]])),
            _ => 0,
        }
    }

    /// Nối tên gốc của mục `i` vào `out`.
    pub fn original(&self, i: usize, out: &mut Vec<u8>) {
        let base = i - i % STRIDE;
        let mut at = self.extra_at[i / STRIDE] as usize;
        for j in base..i {
            at += self.extra_len(j, at);
        }
        let len = self.extra_len(i, at);
        match self.fold[self.end(i)] {
            CASED => {
                let mask = &self.extra[at..at + len];
                out.extend(
                    self.fold(i)
                        .iter()
                        .enumerate()
                        .map(|(k, b)| if mask[k / 8] >> (k % 8) & 1 == 1 { b.to_ascii_uppercase() } else { *b }),
                );
            }
            RAW => out.extend_from_slice(&self.extra[at + 2..at + len]),
            _ => out.extend_from_slice(self.fold(i)),
        }
    }

    /// Chép mục `i` của `other`, bắt đầu từ vị trí `at` trong phần lưu thêm. Trả về vị trí của mục kế tiếp.
    pub fn push_copy(&mut self, other: &Names, i: usize, at: usize) -> usize {
        let len = other.extra_len(i, at);
        self.begin_entry();
        let name = &other.fold[other.start(i)..other.start(i + 1)];
        reserve_tight(&mut self.fold, name.len());
        self.fold.extend_from_slice(name);
        reserve_tight(&mut self.extra, len);
        self.extra.extend_from_slice(&other.extra[at..at + len]);
        at + len
    }

    /// Vị trí phần lưu thêm của mục đứng sau mục `i`, khi phần của mục `i` bắt đầu ở `at`.
    pub fn skip(&self, i: usize, at: usize) -> usize {
        at + self.extra_len(i, at)
    }

    /// Dành sẵn chỗ để không phải chép lại nhiều lần khi thêm cả triệu tên.
    pub fn with_capacity_of(other: &Names) -> Self {
        Self {
            fold: Vec::with_capacity(other.fold.len()),
            starts: Vec::with_capacity(other.starts.len()),
            extra: Vec::with_capacity(other.extra.len()),
            extra_at: Vec::with_capacity(other.extra_at.len()),
        }
    }

    /// Xóa chữ tại chỗ để không truy vấn nào khớp nữa. Trả về số byte bỏ phí.
    pub fn erase(&mut self, i: usize) -> usize {
        let (start, end) = (self.start(i), self.end(i));
        let bytes = &mut self.fold[start..end];
        if bytes.first() == Some(&ERASED) {
            return 0;
        }
        bytes.fill(ERASED);
        end - start
    }

    pub fn save<W: Write>(&self, out: &mut Saver<W>) -> io::Result<()> {
        out.array(&self.fold)?;
        out.array(&self.starts)?;
        out.array(&self.extra)
    }

    /// Nạp và kiểm tra để mọi hàm khác không thể đọc ra ngoài mảng.
    pub fn load<R: Read>(from: &mut Loader<R>) -> io::Result<Self> {
        let mut names = Self { fold: from.array()?, starts: from.array()?, extra: from.array()?, extra_at: Vec::new() };
        let ends = names.starts.iter().skip(1).map(|s| *s as usize).chain([names.fold.len()]);
        let tight = names.starts.first().is_none_or(|s| *s == 0);
        if !tight || names.starts.iter().zip(ends).any(|(s, end)| *s as usize >= end || end > names.fold.len()) {
            return Err(corrupt("vị trí tên sai"));
        }
        let mut at = 0;
        names.extra_at.reserve_exact(names.len().div_ceil(STRIDE));
        for i in 0..names.len() {
            if i.is_multiple_of(STRIDE) {
                names.extra_at.push(at as u32);
            }
            if names.fold[names.end(i)] == RAW && at + 2 > names.extra.len() {
                return Err(corrupt("tên gốc sai"));
            }
            at += names.extra_len(i, at);
            if at > names.extra.len() {
                return Err(corrupt("tên gốc sai"));
            }
        }
        Ok(names)
    }

    pub fn shrink(&mut self) {
        self.fold.shrink_to_fit();
        self.starts.shrink_to_fit();
        self.extra.shrink_to_fit();
        self.extra_at.shrink_to_fit();
    }

    pub fn heap_bytes(&self) -> usize {
        self.fold.capacity() + self.extra.capacity() + 4 * (self.starts.capacity() + self.extra_at.capacity())
    }
}
