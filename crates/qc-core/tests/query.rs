//! Cú pháp tìm kiếm (SPEC mục 9 và 6.4).

use qc_core::query::*;

/// 10:00 ngày 23/12/2026 giờ Việt Nam.
const NOW: Clock = Clock { now: 1_797_994_800, utc_offset: 7 * 3600 };
/// 00:00 ngày 23/12/2026 giờ Việt Nam.
const TODAY: i64 = NOW.now - 10 * 3600;
const DAY: i64 = 86_400;

fn files(s: &str) -> Query {
    match parse(s, &NOW) {
        Ok(Input::Files(q)) => q,
        other => panic!("{s}: {other:?}"),
    }
}

fn one(s: &str) -> Test {
    let mut q = files(s);
    assert_eq!((q.alternatives.len(), q.alternatives[0].len()), (1, 1), "{s}");
    let atom = q.alternatives.remove(0).remove(0);
    assert!(!atom.negated);
    atom.test
}

fn error(s: &str) -> String {
    parse(s, &NOW).expect_err(s).to_string()
}

fn texts(alt: &[Atom]) -> Vec<(bool, &str)> {
    alt.iter()
        .map(|a| match &a.test {
            Test::Text(t) => (a.negated, t.fold.as_str()),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn words_are_folded_and_separate() {
    assert_eq!(texts(&files("  Hóa   ĐƠN ").alternatives[0]), [(false, "hoa"), (false, "don")]);
}

#[test]
fn accents_are_remembered_only_when_typed() {
    let Test::Text(t) = one("hoá") else { panic!() };
    assert_eq!(t.accent.unwrap().exact, "hoá");
    let Test::Text(t) = one("HOA") else { panic!() };
    assert_eq!(t.accent, None);
}

#[test]
fn quotes_make_a_phrase_even_when_unclosed() {
    assert_eq!(texts(&files("\"hoa don\" a").alternatives[0]), [(false, "hoa don"), (false, "a")]);
    assert_eq!(texts(&files("\"hoa don").alternatives[0]), [(false, "hoa don")]);
    assert!(files("\"\"").alternatives.is_empty());
}

#[test]
fn bang_excludes() {
    assert_eq!(texts(&files("a !b !\"c d\" !").alternatives[0]), [(false, "a"), (true, "b"), (true, "c d")]);
}

#[test]
fn pipe_splits_whole_alternatives() {
    let q = files("hoa don | bien|\"x|y\" |");
    let got: Vec<_> = q.alternatives.iter().map(|a| texts(a)).collect();
    assert_eq!(got, [vec![(false, "hoa"), (false, "don")], vec![(false, "bien")], vec![(false, "x|y")]]);
}

#[test]
fn stars_and_question_marks_are_wildcards_outside_quotes() {
    assert_eq!(one("Hóa*.PD?"), Test::Wildcard("hoa*.pd?".into()));
    assert!(matches!(one("\"a*\""), Test::Text(_)));
}

#[test]
fn empty_input_has_no_alternatives() {
    for s in ["", "   ", "|", " | |"] {
        assert!(files(s).alternatives.is_empty(), "{s:?}");
    }
}

#[test]
fn kinds() {
    for (s, k) in [
        ("loai:anh", Kind::Image),
        ("type:ảnh", Kind::Image),
        ("LOAI:Video", Kind::Video),
        ("loai:tailieu", Kind::Document),
        ("loai:thumuc", Kind::Folder),
        ("loai:nhac", Kind::Audio),
    ] {
        assert_eq!(one(s), Test::Kind(k), "{s}");
    }
    assert!(error("loai:xyz").contains("xyz"));
}

#[test]
fn extensions() {
    assert_eq!(one("ext:pdf;.DOCX;;*.xls"), Test::Ext(vec!["pdf".into(), "docx".into(), "xls".into()]));
}

#[test]
fn sizes() {
    const MB: u64 = 1 << 20;
    for (s, min, max) in [
        ("size:>100mb", 100 * MB + 1, u64::MAX),
        ("size:>=1kb", 1024, u64::MAX),
        ("size:<1gb", 0, (1 << 30) - 1),
        ("size:<=10", 0, 10),
        ("size:1mb..5mb", MB, 5 * MB),
        ("size:1,5mb..", MB * 3 / 2, u64::MAX),
        ("size:..2KB", 0, 2048),
        ("size:500b", 500, 500),
        ("size:0", 0, 0),
        // Không có dấu so sánh: hiểu là "khoảng chừng", theo độ chính xác đã gõ.
        ("size:2mb", MB * 3 / 2, MB * 5 / 2 - 1),
    ] {
        assert_eq!(one(s), Test::Size { min, max }, "{s}");
    }
    for s in ["size:abc", "size:>", "size:5mb..1mb", "size:-1", "size:1xb", "size:1.2.3mb", "size:<0"] {
        assert!(error(s).contains("size"), "{s}");
    }
}

#[test]
fn dates() {
    let d = |from, to| Test::Date { from, to };
    let dec1 = TODAY - 22 * DAY;
    for (s, want) in [
        ("ngay:homnay", d(TODAY, TODAY + DAY)),
        ("ngay:hômnay", d(TODAY, TODAY + DAY)),
        ("date:homqua", d(TODAY - DAY, TODAY)),
        ("ngay:7ngay", d(NOW.now - 7 * DAY, i64::MAX)),
        ("ngay:01/12/2026", d(dec1, dec1 + DAY)),
        ("ngay:>=01/12/2026", d(dec1, i64::MAX)),
        ("ngay:>1/12/2026", d(dec1 + DAY, i64::MAX)),
        ("ngay:<01/12/2026", d(i64::MIN, dec1)),
        ("ngay:<=01/12/2026", d(i64::MIN, dec1 + DAY)),
        ("ngay:01/12/2026..23/12/2026", d(dec1, TODAY + DAY)),
    ] {
        assert_eq!(one(s), want, "{s}");
    }
    assert!(parse("ngay:29/02/2024", &NOW).is_ok());
    for s in [
        "ngay:29/02/2026",
        "ngay:32/01/2026",
        "ngay:1/13/2026",
        "ngay:mai",
        "ngay:23/12/2026..1/1/2026",
        "ngay:1/1/99999999999",
        "ngay:99999999999999999999ngay",
    ] {
        assert!(error(s).contains("ngay"), "{s}");
    }
}

#[test]
fn paths() {
    let p = |absolute, parts: &[&str]| {
        Test::Path(PathFilter { absolute, parts: parts.iter().map(|s| s.to_string()).collect() })
    };
    assert_eq!(one(r#"path:"D:\Kho Hàng\""#), p(true, &["d:", "kho hang"]));
    assert_eq!(one("path:D:/Kho"), p(true, &["d:", "kho"]));
    assert_eq!(one("path:kho"), p(false, &["kho"]));
    assert_eq!(one(r"path:kho\2026"), p(false, &["kho", "2026"]));
}

#[test]
fn filters_can_be_excluded() {
    let q = files("!ext:tmp");
    assert!(q.alternatives[0][0].negated);
}

#[test]
fn empty_filters_explain_what_is_missing() {
    for s in ["ext:", "loai:", "size:", "ngay:", "path:", "nd:", "path:\"\""] {
        assert!(error(s).contains(s.split(':').next().unwrap()), "{s}");
    }
}

#[test]
fn unknown_prefixes_are_plain_text() {
    assert_eq!(texts(&files("abc:def").alternatives[0]), [(false, "abc:def")]);
}

#[test]
fn content_is_split_from_the_file_query() {
    let q = files("nd:\"số lô\" ext:docx");
    assert_eq!(q.content.as_deref(), Some("số lô"));
    assert_eq!(q.alternatives[0].len(), 1);
    assert_eq!(files("content:abc").content.as_deref(), Some("abc"));
    assert!(error("nd:a nd:b").contains("nd"));
}

#[test]
fn web_and_dictionary_prefixes() {
    assert_eq!(parse("g thời tiết", &NOW), Ok(Input::Web("thời tiết".into())));
    assert_eq!(parse("td warehouse", &NOW), Ok(Input::Dictionary("warehouse".into())));
    assert!(matches!(parse("g", &NOW), Ok(Input::Files(_))));
    assert!(matches!(parse("gx a", &NOW), Ok(Input::Files(_))));
}

#[test]
fn control_characters_are_dropped() {
    assert_eq!(texts(&files("a\0\u{1}b").alternatives[0]), [(false, "ab")]);
}
