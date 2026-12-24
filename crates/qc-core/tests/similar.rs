//! Gợi ý chữ gần giống khi gõ sai.

use qc_core::engine::{CancelToken, LocalEngine, Request, SearchEngine};
use qc_core::index::{Index, NewEntry};
use qc_core::query::{Clock, Input, Query, parse, with_words};

const CLOCK: Clock = Clock { now: 1_796_000_000, utc_offset: 7 * 3600 };

fn query(text: &str) -> Query {
    match parse(text, &CLOCK) {
        Ok(Input::Files(q)) => q,
        other => panic!("{other:?}"),
    }
}

fn engine(names: &[&str]) -> LocalEngine {
    let mut ix = Index::new();
    let root = ix.add_root("C:").unwrap();
    for n in names {
        ix.add(NewEntry { parent: Some(root), name: n.as_bytes(), is_dir: false, size: 1, mtime: 1 }).unwrap();
    }
    ix.finish();
    LocalEngine::with_threads(ix, 2)
}

/// Câu tìm sau khi sửa. Mọi gợi ý đều phải có kết quả.
fn fixed(e: &mut LocalEngine, text: &str) -> Vec<String> {
    let q = query(text);
    let near = e.similar(&q, None).unwrap();
    let out: Vec<String> = near.iter().map(|n| with_words(text, &n.words).unwrap()).collect();
    for t in &out {
        assert!(e.search(&Request::new(&query(t), 1)).unwrap().total > 0, "{text} -> {t}");
    }
    out
}

#[test]
fn common_mistakes_are_corrected() {
    let mut e = engine(&["Hóa đơn tháng 12.pdf", "Invoice 2024.docx", "BaoCaoQuy.xlsx", "receive.txt"]);
    for (typed, want) in [
        ("hoa dno", "hoa don"),
        ("hoas don", "hoa don"),
        ("hoadon", "hoa don"),
        ("invocie", "invoice"),
        ("invoce 2024", "invoice 2024"),
        ("recieve", "receive"),
        ("baocoa", "baocaoquy"),
        ("thnag hoa", "thang hoa"),
    ] {
        assert_eq!(fixed(&mut e, typed).first().map(String::as_str), Some(want), "{typed}");
    }
}

#[test]
fn two_wrong_words_are_corrected_together() {
    let mut e = engine(&["Hợp đồng thuê nhà.docx", "hop.txt", "thue.txt"]);
    assert_eq!(fixed(&mut e, "hopp dogn"), ["hop dong"]);
}

#[test]
fn accents_are_kept_for_those_who_type_them() {
    let mut e = engine(&["Hóa đơn.pdf", "don.txt"]);
    assert_eq!(fixed(&mut e, "hóa đnơ"), ["hóa đơn"]);
    assert_eq!(fixed(&mut e, "hoa dno"), ["hoa don"]);
}

#[test]
fn filters_still_apply_and_stay_in_place() {
    let mut e = engine(&["invoice.txt", "involve.pdf"]);
    assert_eq!(fixed(&mut e, "ext:pdf involce"), ["ext:pdf involve"]);
    assert_eq!(fixed(&mut e, "ext:txt involce"), ["ext:txt invoice"]);
    assert_eq!(fixed(&mut e, "involce !pdf"), ["invoice !pdf"]);
    assert!(fixed(&mut e, "ext:mp4 involce").is_empty());
}

#[test]
fn some_things_are_never_corrected() {
    let mut e = engine(&["2024.txt", "ab.txt", "img12.jpg", "hoa don.txt"]);
    for text in ["2025", "ac", "img13", "hao | dno", "khongcogigiong", "h*x", "ext:pdf", "\"hoa dno\""] {
        assert!(fixed(&mut e, text).is_empty(), "{text}");
    }
}

#[test]
fn the_more_common_word_comes_first() {
    let mut e = engine(&["note.txt", "nota.txt", "note 2.txt", "note 3.txt"]);
    assert_eq!(fixed(&mut e, "notr"), ["note", "nota"]);
}

#[test]
fn renamed_files_count_and_deleted_ones_do_not() {
    let mut e = engine(&["cu.txt", "invoice.txt"]);
    let id = |e: &LocalEngine, name: &str| e.index().ids().find(|i| e.index().name(*i) == name.as_bytes()).unwrap();
    let (old, invoice) = (id(&e, "cu.txt"), id(&e, "invoice.txt"));
    e.index_mut().rename(old, b"Budget.txt").unwrap();
    e.index_mut().remove(invoice);
    assert_eq!(fixed(&mut e, "bugdet"), ["budget"]);
    assert!(fixed(&mut e, "invocie").is_empty());
}

#[test]
fn a_newer_query_stops_the_work() {
    let mut e = engine(&["invoice.txt"]);
    let token = CancelToken::default();
    let ticket = token.begin();
    token.begin();
    assert_eq!(e.similar(&query("invocie"), Some(&ticket)), None);
}
