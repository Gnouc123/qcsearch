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

/// Số mục được xét cùng lúc. Các phép lọc chạy trên cả nhóm nên bộ xử lý không phải đoán từng mục.
pub(crate) const GROUP: usize = 256;

/// Dồn các mã thỏa `test` về đầu, giữ thứ tự.
pub(crate) fn keep(ids: &mut [u32], test: impl Fn(u32) -> bool) -> &mut [u32] {
    let mut n = 0;
    for i in 0..ids.len() {
        let id = ids[i];
        ids[n] = id;
        n += usize::from(test(id));
    }
    &mut ids[..n]
}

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

/// Bit cao của mỗi byte bằng `b` trong 8 byte `word`; chính xác, không báo nhầm byte bên cạnh.
pub(crate) fn equal_bytes(word: u64, b: u8) -> u64 {
    const LOW: u64 = 0x7F7F_7F7F_7F7F_7F7F;
    let x = word ^ u64::from_ne_bytes([b; 8]);
    !(((x & LOW) + LOW) | x | LOW)
}

/// Bit ứng với từng byte. Chữ cái và số 0, 1, 2 (hay gặp trong ngày tháng) có bit riêng; phần còn lại dùng chung.
const LETTER: [u32; 256] = {
    let mut bits = [1 << 31; 256];
    let mut i = 0;
    while i < 26 {
        bits[b'a' as usize + i] = 1 << i;
        i += 1;
    }
    let mut i = 0;
    while i < 10 {
        let group = if i < 3 { i } else { 3 + i / 6 };
        bits[b'0' as usize + i] = 1 << (26 + group);
        i += 1;
    }
    bits
};

/// Byte có bit riêng trong [`LETTER`].
pub(crate) fn has_own_bit(b: u8) -> bool {
    matches!(b, b'a'..=b'z' | b'0'..=b'2')
}

/// Các bit của những ký tự có trong `text`. Tên chứa `text` thì có đủ các bit này.
pub(crate) fn letters(text: &[u8]) -> u32 {
    text.iter().fold(0, |bits, b| bits | LETTER[usize::from(*b)])
}

#[derive(Default)]
pub(crate) struct Names {
    fold: Vec<u8>,
    /// Vị trí bắt đầu của từng tên. Luôn tăng dần.
    starts: Vec<u32>,
    /// [`letters`] của từng tên, để tìm 1 ký tự mà không phải đọc tên. Dựng lại khi nạp, không lưu.
    letters: Vec<u32>,
    /// Byte đầu của từng tên, [`ERASED`] nếu tên trống hoặc đã xóa. Dựng lại khi nạp, không lưu.
    first: Vec<u8>,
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

    /// [`letters`] của tên `i`.
    pub fn letters(&self, i: usize) -> u32 {
        self.letters[i]
    }

    /// Byte đầu của tên `i`; `None` nếu tên trống hoặc không nằm trong vùng chính.
    pub fn first(&self, i: usize) -> Option<u8> {
        Some(self.first[i]).filter(|b| *b != ERASED)
    }

    /// Độ dài tên `i`.
    pub fn name_len(&self, i: usize) -> usize {
        self.end(i) - self.start(i)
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
        push_tight(&mut self.letters, letters(&self.fold[start..]));
        push_tight(&mut self.first, self.fold.get(start).copied().unwrap_or(ERASED));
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

    /// Đưa cho `found` mã của mọi tên trong `range` có chứa chuỗi của `needle`, theo thứ tự, từng nhóm nhỏ.
    /// `with` là các ký tự mà tên cần có thêm, dạng [`letters`].
    pub fn find_all(&self, needle: &Finder, with: u32, range: Range<usize>, mut found: impl FnMut(&mut [u32])) {
        if let [b] = *needle.needle() {
            return self.find_byte(b, with, range, found);
        }
        let limit = self.start(range.end);
        let mut ids = [0; GROUP];
        let mut n = 0;
        let mut i = range.start;
        let mut from = self.start(i);
        while let Some(at) = needle.find(&self.fold[from..limit]) {
            let at = from + at;
            // Tên sau bắt đầu ở đâu thì tên này hết ở đó; `at` luôn thuộc một tên trong `range`.
            while self.start(i + 1) <= at {
                i += 1;
            }
            ids[n] = i as u32;
            n += 1;
            if n == GROUP {
                found(&mut ids);
                n = 0;
            }
            i += 1;
            from = self.start(i);
        }
        found(&mut ids[..n]);
    }

    /// Một ký tự khớp rất nhiều tên, nên tìm trong `letters` thay vì quét vùng tên.
    fn find_byte(&self, b: u8, with: u32, range: Range<usize>, mut found: impl FnMut(&mut [u32])) {
        let with = with | LETTER[usize::from(b)];
        let exact = has_own_bit(b);
        let mut ids = [0; GROUP];
        for first in range.clone().step_by(GROUP) {
            let mut n = 0;
            // Không rẽ nhánh theo từng tên: bộ xử lý không đoán trước được tên nào khớp.
            for (id, has) in (first as u32..).zip(&self.letters[first..range.end.min(first + GROUP)]) {
                ids[n] = id;
                n += usize::from(has & with == with);
            }
            let ids = &mut ids[..n];
            found(if exact { ids } else { keep(ids, |id| memchr::memchr(b, self.fold(id as usize)).is_some()) });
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
        push_tight(&mut self.letters, other.letters[i]);
        push_tight(&mut self.first, other.first[i]);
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
            letters: Vec::with_capacity(other.letters.len()),
            first: Vec::with_capacity(other.first.len()),
            extra: Vec::with_capacity(other.extra.len()),
            extra_at: Vec::with_capacity(other.extra_at.len()),
        }
    }

    /// Xóa chữ tại chỗ để không truy vấn nào khớp nữa. Trả về số byte bỏ phí.
    pub fn erase(&mut self, i: usize) -> usize {
        let (start, end) = (self.start(i), self.end(i));
        self.first[i] = ERASED;
        let bytes = &mut self.fold[start..end];
        if bytes.first() == Some(&ERASED) {
            return 0;
        }
        bytes.fill(ERASED);
        self.letters[i] = 0;
        end - start
    }

    pub fn save<W: Write>(&self, out: &mut Saver<W>) -> io::Result<()> {
        out.array(&self.fold)?;
        out.array(&self.starts)?;
        out.array(&self.extra)
    }

    /// Nạp và kiểm tra để mọi hàm khác không thể đọc ra ngoài mảng.
    pub fn load<R: Read>(from: &mut Loader<R>) -> io::Result<Self> {
        let mut names = Self { fold: from.array()?, starts: from.array()?, extra: from.array()?, ..Self::default() };
        let ends = names.starts.iter().skip(1).map(|s| *s as usize).chain([names.fold.len()]);
        let tight = names.starts.first().is_none_or(|s| *s == 0);
        if !tight || names.starts.iter().zip(ends).any(|(s, end)| *s as usize >= end || end > names.fold.len()) {
            return Err(corrupt("vị trí tên sai"));
        }
        names.letters = (0..names.len()).map(|i| letters(names.fold(i))).collect();
        names.first = (0..names.len()).map(|i| names.fold(i).first().copied().unwrap_or(ERASED)).collect();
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
        self.letters.shrink_to_fit();
        self.first.shrink_to_fit();
        self.extra.shrink_to_fit();
        self.extra_at.shrink_to_fit();
    }

    pub fn heap_bytes(&self) -> usize {
        let words = self.starts.capacity() + self.letters.capacity() + self.extra_at.capacity();
        self.fold.capacity() + self.first.capacity() + self.extra.capacity() + 4 * words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_byte_has_its_own_bit_only_if_no_other_byte_shares_it() {
        for b in 0..=u8::MAX {
            let alone = (0..=u8::MAX).filter(|c| LETTER[usize::from(*c)] == LETTER[usize::from(b)]).count() == 1;
            assert_eq!(has_own_bit(b), alone, "{b}");
        }
    }
}
