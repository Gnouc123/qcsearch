//! Bỏ dấu tiếng Việt và mã hóa tên file không mất dữ liệu.

use qc_core::text::*;
use unicode_normalization::UnicodeNormalization;

#[test]
fn fold_strips_vietnamese_marks() {
    assert_eq!(fold("Hóa đơn"), "hoa don");
    assert_eq!(fold("HOÁ ĐƠN"), "hoa don");
    assert_eq!(fold("Đường Nguyễn Huệ, Quận Phú Nhuận"), "duong nguyen hue, quan phu nhuan");
}

#[test]
fn fold_handles_every_vietnamese_vowel_in_nfc_and_nfd() {
    let groups = [
        ("aàáảãạăằắẳẵặâầấẩẫậ", 'a'),
        ("eèéẻẽẹêềếểễệ", 'e'),
        ("iìíỉĩị", 'i'),
        ("oòóỏõọôồốổỗộơờớởỡợ", 'o'),
        ("uùúủũụưừứửữự", 'u'),
        ("yỳýỷỹỵ", 'y'),
        ("dđ", 'd'),
    ];
    for (chars, base) in groups {
        for c in chars.chars() {
            for s in [c.to_string(), c.to_uppercase().to_string()] {
                let nfd: String = s.nfd().collect();
                assert_eq!(fold(&s), base.to_string(), "NFC {s}");
                assert_eq!(fold(&nfd), base.to_string(), "NFD {s}");
            }
        }
    }
}

#[test]
fn fold_keeps_non_latin_scripts() {
    assert_eq!(fold("ガイド 한국어 Й"), "ガイド 한국어 й");
}

#[test]
fn accent_form_is_lowercase_nfc() {
    let nfd: String = "HÓA ĐƠN".nfd().collect();
    assert_eq!(accent_form(&nfd), "hóa đơn");
    assert_eq!(accent_form("HÓA ĐƠN"), "hóa đơn");
}

#[test]
fn tone_form_ignores_where_the_tone_mark_sits() {
    assert_eq!(tone_form("Hoá Đơn"), tone_form("hóa đơn"));
    assert_eq!(tone_form("thuỷ"), tone_form("thủy"));
    assert_ne!(tone_form("hoà"), tone_form("hoá"));
    assert_ne!(tone_form("hoa"), tone_form("hoá"));
    assert_ne!(tone_form("dan"), tone_form("đan"));
    assert_ne!(tone_form("tam"), tone_form("tâm"));
}

#[test]
fn utf16_round_trips_even_when_invalid() {
    let cases: [&[u16]; 6] =
        [&[], &[0x48, 0xF3, 0x61], &[0xD83D, 0xDE00, 0x2E], &[0xD83D, 0x41], &[0x41, 0xDE00], &[0xDE00, 0xD83D]];
    for u in cases {
        assert_eq!(wtf8_to_utf16(&wtf8_from_utf16(u)), u);
    }
}

#[test]
fn valid_utf16_becomes_plain_utf8() {
    let u: Vec<u16> = "Hóa đơn 😀".encode_utf16().collect();
    assert_eq!(wtf8_from_utf16(&u), "Hóa đơn 😀".as_bytes());
}

#[test]
fn fold_wtf8_folds_text_around_a_lone_surrogate() {
    let mut u: Vec<u16> = "Hóa".encode_utf16().collect();
    u.push(0xD800);
    u.extend("ĐƠN".encode_utf16());
    let mut out = Vec::new();
    fold_wtf8(&wtf8_from_utf16(&u), &mut out);
    assert_eq!(out, b"hoa\xED\xA0\x80don");
}
