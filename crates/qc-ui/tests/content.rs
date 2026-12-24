//! Đọc chữ trong file và tìm trong đó.

#[path = "common/mod.rs"]
mod common;

use std::io::Cursor;
use std::ops::ControlFlow::{self, Continue};

use common::*;
use qc_ui::content::needle::{Needle, Seeker, Snippet};
use qc_ui::content::office::{self, Office};
use qc_ui::content::text::read_text;

fn look(needle: &str, pieces: &[&str]) -> Option<Snippet> {
    let needle = Needle::new(needle).unwrap();
    let mut s = Seeker::new(&needle);
    for p in pieces {
        if s.feed(p).is_break() {
            break;
        }
    }
    s.finish()
}

fn hit(s: &Snippet) -> &str {
    &s.text[s.hit.clone()]
}

#[test]
fn text_is_found_without_accents_or_case() {
    for text in ["Hóa đơn", "HOÁ ĐƠN", "hoa don", "Ho\u{301}a đơn", "hoa\n\t don", "hóa\u{a0}đơn", "hó\u{ad}a đơn"]
    {
        assert!(look("hoa don", &[text]).is_some(), "{text:?}");
    }
    assert!(look("hoa don", &["hoadon"]).is_none());
}

/// Khác với tên file: trong nội dung, bỏ dấu cho quá nhiều kết quả thừa.
#[test]
fn accents_typed_must_match() {
    assert!(look("số lô", &["Số lô: 12"]).is_some());
    assert!(look("số lô", &["sợ lo, so lo, số lỗ"]).is_none());
    assert_eq!(hit(&look("số lô", &["so lo rồi SỐ LÔ 7"]).unwrap()), "SỐ LÔ");
    assert!(look("hoá đơn", &["hóa đơn"]).is_some(), "vị trí đặt dấu thanh không quan trọng");
    assert!(look("hó", &["hóa đơn"]).is_some());
}

#[test]
fn text_split_between_pieces_is_found() {
    assert!(look("số lô", &["s", "ố ", " l", "ô"]).is_some());
    assert!(look("ab cd", &["ab", "cd"]).is_none());
}

#[test]
fn every_position_in_a_long_text_is_searched_once() {
    // Quanh các mốc cắt bộ đệm.
    for before in (0..600_000).step_by(37_123).chain(262_100..262_160).chain(253_900..253_960) {
        let long = "ẩ ".repeat(before / 4);
        let s = look("mã số 77", &[&long, "x mã số 77 y"]).unwrap_or_else(|| panic!("{before}"));
        assert_eq!(hit(&s), "mã số 77");
    }
}

#[test]
fn the_snippet_shows_the_words_around() {
    let s = look("so lo", &["Phiếu xuất kho. ", "Số lô 123 hết hạn."]).unwrap();
    assert_eq!((s.text.as_str(), hit(&s)), ("Phiếu xuất kho. Số lô 123 hết hạn.", "Số lô"));
    let s = look("số lô", &[&"trước ".repeat(100), "số lô ", &"sau ".repeat(100)]).unwrap();
    assert!(s.text.starts_with("…trước") && s.text.ends_with('…'), "{}", s.text);
    assert!(s.text.chars().count() < 200);
    assert_eq!(hit(&s), "số lô");
}

#[test]
fn a_needle_needs_two_letters() {
    assert!(Needle::new(" a ").is_none());
    assert!(Needle::new("12").is_some());
}

fn text_of(bytes: &[u8]) -> Result<String, std::io::Error> {
    let mut out = String::new();
    read_text(&mut Cursor::new(bytes), &mut |s| {
        out += s;
        Continue(())
    })?;
    Ok(out)
}

#[test]
fn common_encodings_are_recognised() {
    let text = "Số lô: 123\nHóa đơn đỏ";
    let wide = |f: fn(u16) -> [u8; 2]| text.encode_utf16().flat_map(f).collect::<Vec<u8>>();
    assert_eq!(text_of(text.as_bytes()).unwrap(), text);
    assert_eq!(text_of(&[b"\xEF\xBB\xBF", text.as_bytes()].concat()).unwrap(), text);
    assert_eq!(text_of(&[&b"\xFF\xFE"[..], &wide(u16::to_le_bytes)].concat()).unwrap(), text);
    assert_eq!(text_of(&[&b"\xFE\xFF"[..], &wide(u16::to_be_bytes)].concat()).unwrap(), text);
    let plain: Vec<u8> = "khong dau 1234".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(text_of(&plain).unwrap(), "khong dau 1234", "UTF-16 không có dấu nhận biết");
    // Windows-1258: dấu thanh đứng rời sau nguyên âm.
    let old = b"S\xF4\xEC l\xF4 h\xF3a \xF0\xF5n";
    assert_eq!(text_of(old).unwrap(), "Sô\u{301} lô hóa đơn");
    assert!(text_of(b"").unwrap().is_empty());
}

#[test]
fn a_stray_old_byte_does_not_spoil_utf8() {
    let mut bytes = "đường ".repeat(20_000).into_bytes();
    bytes.extend(b"\xF0\xE1 ");
    bytes.extend("số lô".as_bytes());
    let got = text_of(&bytes).unwrap();
    assert!(got.starts_with("đường đường") && got.ends_with("đường đá số lô"));
    assert!(!got.contains('\u{fffd}'));
}

#[test]
fn binary_files_are_refused() {
    let mut video = vec![0x47, 0x40, 0, 0x10];
    video.resize(5000, 0);
    assert!(text_of(&video).is_err());
}

fn office_text(kind: Office, file: Vec<u8>) -> Result<String, std::io::Error> {
    let mut out = String::new();
    office::read(Cursor::new(file), kind, &mut |s| {
        out += s;
        Continue(())
    })?;
    Ok(out.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[test]
fn word_text_comes_from_every_part_and_joins_split_runs() {
    let body = r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body><w:p><w:pPr><w:t2/></w:pPr>
        <w:r><w:t xml:space="preserve">Số </w:t></w:r><w:r a="1>0"><w:t>l</w:t></w:r><w:r><w:t>ô &amp; m&#227; &#x1EA5;</w:t></w:r></w:p>
        <w:p><w:r><w:t>Dòng hai</w:t><w:tab/><w:t>cột</w:t><w:delText>đã xóa</w:delText></w:r></w:p></w:body></w:document>"#;
    let file = zip(&[
        ("[Content_Types].xml", b"<t>khong lay</t>", true),
        ("word/header1.xml", "<w:hdr><w:p><w:t>Đầu trang</w:t></w:p></w:hdr>".as_bytes(), false),
        ("word/document.xml", body.as_bytes(), true),
        ("word/styles.xml", b"<w:t>khong lay</w:t>", true),
    ]);
    assert_eq!(office_text(Office::Word, file).unwrap(), "Số lô & mã ấ Dòng hai cột Đầu trang");
}

#[test]
fn excel_text_has_shared_strings_and_numbers_but_not_string_indexes() {
    let shared = r#"<sst><si><t>Mã hàng</t></si><si><r><t>Số </t></r><r><t>lô</t></r><rPh sb="0"><t>phienam</t></rPh></si></sst>"#;
    let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>987</v></c><c r="B1"><f>SUM(A1)</f><v>8934567</v></c>
        <c r="C1" t="inlineStr"><is><t>tại chỗ</t></is></c><c r="D1" t="str"><v>công thức</v></c></row></sheetData></worksheet>"#;
    let file =
        zip(&[("xl/worksheets/sheet1.xml", sheet.as_bytes(), true), ("xl/sharedStrings.xml", shared.as_bytes(), true)]);
    assert_eq!(office_text(Office::Excel, file).unwrap(), "Mã hàng Số lô 8934567 tại chỗ công thức");
}

#[test]
fn slides_are_read_in_order_with_their_notes() {
    let slide = |s: &str| format!("<p:sld><a:p><a:r><a:t>{s}</a:t></a:r></a:p></p:sld>").into_bytes();
    let (a, b, c) = (slide("mười"), slide("hai"), slide("ghi chú"));
    let file = zip(&[
        ("ppt/slides/slide10.xml", &a, true),
        ("ppt/slides/slide2.xml", &b, true),
        ("ppt/notesSlides/notesSlide1.xml", &c, true),
        ("ppt/slides/_rels/slide2.xml.rels", b"<a:t>khong</a:t>", true),
    ]);
    assert_eq!(office_text(Office::PowerPoint, file).unwrap(), "hai mười ghi chú");
}

#[test]
fn a_file_that_unpacks_to_too_much_is_refused() {
    let mut huge = b"<w:t>".to_vec();
    huge.resize(300 << 20, b' ');
    let file = zip(&[("word/document.xml", &huge, true)]);
    assert!(file.len() < 1 << 20);
    let mut seen = 0;
    let r = office::read(Cursor::new(file), Office::Word, &mut |s: &str| -> ControlFlow<()> {
        seen += s.len();
        Continue(())
    });
    assert!(r.is_err());
    assert!(seen <= office::MAX_UNPACKED as usize);
}

#[test]
fn damaged_office_files_give_an_error_but_never_crash() {
    let xml = "<w:p><w:t>abc &amp; def</w:t></w:p>".repeat(50);
    let good = zip(&[("word/document.xml", xml.as_bytes(), true), ("word/footer1.xml", b"<w:t>x</w:t>", false)]);
    assert!(office_text(Office::Word, Vec::new()).is_err());
    assert!(office_text(Office::Word, vec![7; 5000]).is_err());
    assert!(office_text(Office::Word, zip(&[("a.txt", b"x", false)])).is_err(), "không phải file Word");
    // Hai byte cuối chỉ là độ dài lời ghi chú.
    for end in 0..good.len() - 2 {
        assert!(office_text(Office::Word, good[..end].to_vec()).is_err());
    }
    for i in 0..good.len() {
        for v in [0, 1, 0x7F, 0xFF, good[i] ^ 0x10] {
            let mut bad = good.clone();
            bad[i] = v;
            let _ = office_text(Office::Word, bad);
        }
    }
}

/// Các dòng do bộ nhận dạng của Windows đọc ra từ ảnh thật.
#[test]
fn words_misread_in_a_picture_are_still_found() {
    let find = |needle: &str, text: &str| Needle::new(needle).unwrap().look_in_picture(text);
    let page = "Ngåy 12 thång 11, Sö phiéu: PX-0427\nNguröi nhän hång: Nguyén Vän Thuröng\n\
                1. Våc xin dich tå heo, Sö lö 42, hon ding 06/2027\nTöng cong tién thanh toån: 12.500.000 döng";
    for (needle, seen) in [
        ("số lô 42", "Sö lö 42"),
        ("người nhận hàng", "Nguröi nhän hång"),
        ("nguyen van thuong", "Nguyén Vän Thuröng"),
        ("Tổng cộng tiền", "Töng cong tién"),
    ] {
        assert_eq!(hit(&find(needle, page).unwrap_or_else(|| panic!("{needle}"))), seen);
    }
    for needle in ["số lô 43", "số lô 77", "hạn dùng 07/2027", "PX-0428", "hợp đồng", "số bộ", "Trần Thị Hạnh"]
    {
        assert_eq!(find(needle, page), None, "{needle}");
    }
    assert_eq!(find("người nhận hàng", ""), None);
}
