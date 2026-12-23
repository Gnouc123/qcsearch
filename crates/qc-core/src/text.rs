//! Chuẩn hóa chữ: bỏ dấu, chữ thường, và mã hóa tên file không mất dữ liệu (WTF-8).

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

fn is_latin_letter(c: char) -> bool {
    matches!(c, '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}')
}

/// Dấu rời của chữ Latin, còn sót lại sau NFC khi không ghép được với chữ cái.
fn is_latin_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}')
}

/// Năm dấu thanh: huyền, sắc, ngã, hỏi, nặng.
fn is_tone_mark(c: char) -> bool {
    matches!(c, '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}')
}

fn fold_into(s: &str, out: &mut String) {
    if s.is_ascii() {
        out.extend(s.bytes().map(|b| b.to_ascii_lowercase() as char));
        return;
    }
    // NFC trước để hai cách viết của cùng một tên cho cùng kết quả, kể cả chữ Nhật, Hàn.
    for c in s.nfc() {
        match c {
            'đ' | 'Đ' => out.push('d'),
            _ if c.is_ascii() => out.push(c.to_ascii_lowercase()),
            _ if is_latin_mark(c) => {}
            _ if is_latin_letter(c) => {
                out.extend(std::iter::once(c).nfd().filter(|m| !is_combining_mark(*m)).flat_map(char::to_lowercase))
            }
            _ => out.extend(c.to_lowercase()),
        }
    }
}

/// Chữ thường, bỏ dấu, `đ` thành `d`. Chỉ bỏ dấu của chữ Latin.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    fold_into(s, &mut out);
    out
}

/// Như [`fold`] nhưng nhận WTF-8 và nối vào `out`; phần không phải UTF-8 được giữ nguyên.
pub fn fold_wtf8(name: &[u8], out: &mut Vec<u8>) {
    if name.is_ascii() {
        out.extend(name.iter().map(u8::to_ascii_lowercase));
        return;
    }
    let mut buf = String::with_capacity(name.len());
    for chunk in name.utf8_chunks() {
        buf.clear();
        fold_into(chunk.valid(), &mut buf);
        out.extend_from_slice(buf.as_bytes());
        out.extend_from_slice(chunk.invalid());
    }
}

fn push_lower(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
    } else {
        out.extend(c.to_lowercase());
    }
}

/// Chữ thường, dựng sẵn (NFC), giữ nguyên dấu.
pub fn accent_form(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // Dấu rời U+0300-U+036F luôn bắt đầu bằng byte CC hoặc CD. Không có thì khỏi ghép dấu.
    if memchr::memchr2(0xCC, 0xCD, s.as_bytes()).is_none() {
        s.chars().for_each(|c| push_lower(c, &mut out));
        out
    } else {
        s.nfc().for_each(|c| push_lower(c, &mut out));
        out.nfc().collect()
    }
}

/// Dạng so dấu không phụ thuộc vị trí đặt dấu thanh: `hoá` và `hóa` cho cùng kết quả.
/// Dấu thanh được dời về cuối từ; dấu của nguyên âm (â, ơ, ă) giữ tại chỗ.
pub fn tone_form(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut tones = String::new();
    for c in s.chars() {
        if c.is_ascii() {
            if !c.is_ascii_alphabetic() && !tones.is_empty() {
                out.push_str(&tones);
                tones.clear();
            }
            out.push(c.to_ascii_lowercase());
            continue;
        }
        for lower in c.to_lowercase() {
            decompose_canonical(lower, |d| {
                if is_tone_mark(d) {
                    tones.push(d);
                } else {
                    if !d.is_alphabetic() && !is_combining_mark(d) {
                        out.push_str(&tones);
                        tones.clear();
                    }
                    out.push(d);
                }
            });
        }
    }
    out + &tones
}

/// Đổi tên UTF-16 của NTFS sang WTF-8. Tên hợp lệ cho ra UTF-8 bình thường.
pub fn wtf8_from_utf16(units: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(units.len() * 3);
    for r in char::decode_utf16(units.iter().copied()) {
        match r {
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(e) => {
                let u = e.unpaired_surrogate();
                out.extend_from_slice(&[
                    0xE0 | (u >> 12) as u8,
                    0x80 | ((u >> 6) & 0x3F) as u8,
                    0x80 | (u & 0x3F) as u8,
                ]);
            }
        }
    }
    out
}

/// Đổi WTF-8 (do [`wtf8_from_utf16`] tạo ra) về đúng dãy UTF-16 ban đầu.
pub fn wtf8_to_utf16(bytes: &[u8]) -> Vec<u16> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        let valid = match std::str::from_utf8(rest) {
            Ok(s) => s,
            Err(e) => std::str::from_utf8(&rest[..e.valid_up_to()]).unwrap_or_default(),
        };
        out.extend(valid.encode_utf16());
        rest = &rest[valid.len()..];
        match rest {
            [a, b, c, tail @ ..] => {
                let unit = u32::from(a & 0x0F) << 12 | u32::from(b & 0x3F) << 6 | u32::from(c & 0x3F);
                out.push(unit as u16);
                rest = tail;
            }
            [] => {}
            // Dữ liệu hỏng, không thể do wtf8_from_utf16 tạo ra.
            _ => {
                out.push(0xFFFD);
                rest = &[];
            }
        }
    }
    out
}
