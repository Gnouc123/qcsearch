//! Đọc file chữ thuần: UTF-8, UTF-16 và Windows-1258 (tiếng Việt kiểu cũ).

use std::io::{self, Read};
use std::ops::ControlFlow;

use super::Sink;

const BLOCK: usize = 64 << 10;

enum Encoding {
    Utf8,
    Utf16(fn([u8; 2]) -> u16),
    Windows1258,
}

/// Báo lỗi `InvalidData` nếu không phải file chữ.
pub fn read_text(file: &mut impl Read, sink: Sink) -> io::Result<()> {
    let mut block = vec![0; BLOCK];
    let mut len = fill(file, &mut block)?;
    let (encoding, mark) = recognise(&block[..len]).ok_or(io::ErrorKind::InvalidData)?;
    let mut start = mark;
    // Phần đầu của `block` là chữ còn dở của khối trước.
    loop {
        let last = len < block.len();
        let used = match encoding {
            Encoding::Utf8 => utf8(&block[start..len], last, sink),
            Encoding::Utf16(unit) => utf16(&block[start..len], unit, last, sink),
            Encoding::Windows1258 => windows1258(&block[start..len], sink).map_continue(|()| len - start),
        };
        let ControlFlow::Continue(used) = used else { return Ok(()) };
        if last {
            return Ok(());
        }
        block.copy_within(start + used..len, 0);
        let kept = len - start - used;
        len = kept + fill(file, &mut block[kept..])?;
        start = 0;
    }
}

/// Đọc cho đầy `buf` hoặc hết file.
fn fill(file: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut len = 0;
    while len < buf.len() {
        match file.read(&mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(len)
}

/// Bảng mã và số byte đánh dấu ở đầu file. `None` nếu là file nhị phân.
fn recognise(head: &[u8]) -> Option<(Encoding, usize)> {
    match head {
        [0xEF, 0xBB, 0xBF, ..] => return Some((Encoding::Utf8, 3)),
        [0xFF, 0xFE, ..] => return Some((Encoding::Utf16(u16::from_le_bytes), 2)),
        [0xFE, 0xFF, ..] => return Some((Encoding::Utf16(u16::from_be_bytes), 2)),
        _ => {}
    }
    let zeros = |first| head.iter().skip(first).step_by(2).filter(|b| **b == 0).count();
    let (even, odd) = (zeros(0), zeros(1));
    if even + odd > 0 {
        // Chữ Latin ở dạng UTF-16 có byte 0 xen kẽ, luôn ở cùng một bên.
        let many = head.len() / 8;
        return match (even, odd) {
            (0, n) if n > many => Some((Encoding::Utf16(u16::from_le_bytes), 0)),
            (n, 0) if n > many => Some((Encoding::Utf16(u16::from_be_bytes), 0)),
            _ => None,
        };
    }
    let (mut good, mut bad) = (0, 0);
    for chunk in head.utf8_chunks() {
        good += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        bad += usize::from(!chunk.invalid().is_empty());
    }
    // Khối đầu có thể cắt ngang một chữ, nên một chỗ hỏng chưa nói lên điều gì khi có chữ UTF-8 khác.
    Some((if bad > good { Encoding::Windows1258 } else { Encoding::Utf8 }, 0))
}

/// Trả về số byte đã dùng; phần còn lại là một chữ bị cắt ngang.
fn utf8(bytes: &[u8], last: bool, sink: Sink) -> ControlFlow<(), usize> {
    let mut used = 0;
    for chunk in bytes.utf8_chunks() {
        sink(chunk.valid())?;
        used += chunk.valid().len();
        let bad = chunk.invalid();
        let unfinished =
            used + bad.len() == bytes.len() && std::str::from_utf8(bad).is_err_and(|e| e.error_len().is_none());
        if unfinished && !last {
            return ControlFlow::Continue(used);
        }
        // Vài byte lạc của bảng mã cũ trong file UTF-8.
        windows1258(bad, sink)?;
        used += bad.len();
    }
    ControlFlow::Continue(used)
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16, last: bool, sink: Sink) -> ControlFlow<(), usize> {
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|p| unit(*p)).collect();
    // Nửa đầu của một ký tự ngoài bảng cơ bản phải chờ nửa sau.
    if !last && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop();
    }
    sink(&String::from_utf16_lossy(&units))?;
    ControlFlow::Continue(units.len() * 2)
}

fn windows1258(bytes: &[u8], sink: Sink) -> ControlFlow<()> {
    if bytes.is_empty() {
        return ControlFlow::Continue(());
    }
    sink(&bytes.iter().map(|b| from_1258(*b)).collect::<String>())
}

/// Chỗ trống trong bảng mã thành dấu thay thế.
fn from_1258(b: u8) -> char {
    const C1: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', '\u{fffd}', '‹', 'Œ', '\u{fffd}', '\u{fffd}',
        '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', '\u{fffd}', '›', 'œ', '\u{fffd}',
        '\u{fffd}', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => C1[usize::from(b - 0x80)],
        0xC3 => 'Ă',
        0xCC => '\u{300}',
        0xD0 => 'Đ',
        0xD2 => '\u{309}',
        0xD5 => 'Ơ',
        0xDD => 'Ư',
        0xDE => '\u{303}',
        0xE3 => 'ă',
        0xEC => '\u{301}',
        0xF0 => 'đ',
        0xF2 => '\u{323}',
        0xF5 => 'ơ',
        0xFD => 'ư',
        0xFE => '₫',
        _ => char::from(b),
    }
}
