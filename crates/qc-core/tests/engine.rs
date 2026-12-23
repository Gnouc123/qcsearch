//! Truy vấn và xếp hạng trên những bộ file nhỏ, viết tay.

use qc_core::engine::*;
use qc_core::index::*;
use qc_core::query::{Clock, Input, Query, parse};
use qc_core::rank::usage_boost;

const CLOCK: Clock = Clock { now: 1_797_994_800, utc_offset: 7 * 3600 };

fn query(s: &str) -> Query {
    match parse(s, &CLOCK) {
        Ok(Input::Files(q)) => q,
        other => panic!("{s}: {other:?}"),
    }
}

/// Dựng chỉ mục từ đường dẫn; kết thúc bằng `\` là thư mục. File sau mới hơn file trước.
fn engine(paths: &[&str]) -> LocalEngine {
    let mut ix = Index::new();
    let mut dirs = std::collections::HashMap::<String, EntryId>::new();
    for (n, path) in paths.iter().enumerate() {
        let is_dir = path.ends_with('\\');
        let parts: Vec<&str> = path.trim_end_matches('\\').split('\\').collect();
        let mut parent = None;
        let mut prefix = String::new();
        for (i, part) in parts.iter().enumerate() {
            prefix = format!("{prefix}{part}\\");
            let last = i + 1 == parts.len();
            parent = Some(match (dirs.get(&prefix), parent) {
                (Some(id), _) => *id,
                (None, None) => ix.add_root(part).unwrap(),
                (None, Some(p)) => {
                    let e = NewEntry {
                        parent: Some(p),
                        name: part.as_bytes(),
                        is_dir: !last || is_dir,
                        size: 1000 * n as u64,
                        mtime: 1000 + n as u32,
                    };
                    ix.add(e).unwrap()
                }
            });
            dirs.insert(prefix.clone(), parent.unwrap());
        }
    }
    ix.finish();
    LocalEngine::new(ix)
}

fn run(e: &mut LocalEngine, q: &str) -> Vec<String> {
    let q = query(q);
    let r = e.search(&Request::new(&q, 50)).unwrap();
    assert_eq!(r.total, r.hits.len());
    r.hits.iter().map(|h| String::from_utf8(e.info(h.id).unwrap().path).unwrap()).collect()
}

fn names(e: &mut LocalEngine, q: &str) -> Vec<String> {
    run(e, q).iter().map(|p| p.rsplit('\\').next().unwrap().to_owned()).collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn finds_vietnamese_without_marks() {
    let mut e = engine(&[r"C:\Hóa đơn 1.pdf", r"C:\HOÁ ĐƠN 2.pdf", r"C:\hoa_don 3.pdf", r"C:\khác.pdf"]);
    assert_eq!(sorted(names(&mut e, "hoa don")), ["HOÁ ĐƠN 2.pdf", "Hóa đơn 1.pdf", "hoa_don 3.pdf"]);
}

#[test]
fn typed_marks_put_matching_marks_first_but_hide_nothing() {
    let mut e = engine(&[r"C:\Bản hoá đơn cũ.pdf", r"C:\hòa đon.pdf", r"C:\hoa don.pdf"]);
    let got = names(&mut e, "hóa đơn");
    assert_eq!(got[0], "Bản hoá đơn cũ.pdf");
    assert_eq!(got.len(), 3);
}

#[test]
fn words_match_in_any_order_and_all_must_match() {
    let mut e = engine(&[r"C:\bao cao thang 12.docx", r"C:\bao gia.docx"]);
    assert_eq!(names(&mut e, "12 bao"), ["bao cao thang 12.docx"]);
}

#[test]
fn matches_do_not_cross_from_one_name_to_the_next() {
    let mut e = engine(&[r"C:\ab", r"C:\cd"]);
    assert!(names(&mut e, "bc").is_empty());
}

#[test]
fn phrase_exclusion_alternatives_and_wildcards() {
    let mut e = engine(&[r"C:\hoa don.pdf", r"C:\don hoa.pdf", r"C:\bien ban.docx", r"C:\hoa.jpg"]);
    assert_eq!(names(&mut e, "\"hoa don\""), ["hoa don.pdf"]);
    assert_eq!(names(&mut e, "hoa !don"), ["hoa.jpg"]);
    assert_eq!(sorted(names(&mut e, "\"hoa don\" | bien")), ["bien ban.docx", "hoa don.pdf"]);
    assert_eq!(names(&mut e, "*.doc?"), ["bien ban.docx"]);
    assert_eq!(names(&mut e, "hoa*f"), ["hoa don.pdf"]);
    assert!(names(&mut e, "*.do?").is_empty());
}

#[test]
fn an_entry_matching_both_alternatives_appears_once() {
    let mut e = engine(&[r"C:\hoa don.pdf"]);
    assert_eq!(names(&mut e, "hoa | don").len(), 1);
}

#[test]
fn ranking_exact_then_prefix_then_word_then_middle() {
    let mut e = engine(&[r"C:\xbao.txt", r"C:\ds bao.txt", r"C:\baocao.txt", r"C:\bao.txt"]);
    assert_eq!(names(&mut e, "bao"), ["bao.txt", "baocao.txt", "ds bao.txt", "xbao.txt"]);
}

#[test]
fn exact_match_treats_separators_as_spaces() {
    let mut e = engine(&[r"C:\hoa don", r"C:\hoa-don a", r"C:\hoa_don.pdf"]);
    let top = names(&mut e, "hoa don");
    assert_eq!(top[2], "hoa-don a");
}

#[test]
fn system_and_temp_folders_sink() {
    let mut e = engine(&[
        r"C:\Du an\my readme.md",
        r"C:\Du an\node_modules\a\b\readme.md",
        r"C:\Windows\WinSxS\readme.md",
        r"C:\$Recycle.Bin\readme.md",
        r"C:\Users\An\AppData\Local\Temp\readme.md",
        r"C:\Du an\Windows\readme",
    ]);
    let got = run(&mut e, "readme");
    // Thư mục tên "Windows" không nằm ngay dưới gốc ổ thì là thư mục thường.
    assert_eq!(got[..2], [r"C:\Du an\Windows\readme", r"C:\Du an\my readme.md"]);
    assert_eq!(got.len(), 6);
}

#[test]
fn noise_follows_folder_moves_and_renames() {
    let mut e = engine(&[r"C:\temp\a\deep\", r"C:\temp\a\deep\log.txt", r"C:\ok\my log.txt"]);
    assert_eq!(names(&mut e, "log"), ["my log.txt", "log.txt"]);
    let temp = e.search(&Request::new(&query("temp"), 1)).unwrap().hits[0].id;
    e.index_mut().rename(temp, b"work").unwrap();
    assert_eq!(names(&mut e, "log"), ["log.txt", "my log.txt"]);
    let a = e.search(&Request::new(&query("\"a\" loai:thumuc"), 1)).unwrap().hits[0].id;
    let c = e.search(&Request::new(&query("\"c:\""), 1)).unwrap().hits[0].id;
    e.index_mut().rename(temp, b"tmp").unwrap();
    assert_eq!(names(&mut e, "log"), ["my log.txt", "log.txt"]);
    e.index_mut().set_parent(a, c);
    assert_eq!(names(&mut e, "log"), ["log.txt", "my log.txt"]);
}

#[test]
fn often_opened_files_rise() {
    let mut e = engine(&[r"C:\bao cao 1.txt", r"C:\bao cao 2.txt", r"C:\ds bao.txt"]);
    let q = query("bao");
    let last = e.search(&Request::new(&q, 50)).unwrap().hits[2].id;
    let boosts = [(last, usage_boost(20, 3600))];
    let r = e.search(&Request { boosts: &boosts, ..Request::new(&q, 50) }).unwrap();
    assert_eq!(r.hits[0].id, last);
}

#[test]
fn usage_boost_grows_with_use_and_fades_with_time() {
    assert_eq!(usage_boost(0, 0), 0);
    assert!(usage_boost(5, 0) > usage_boost(1, 0));
    assert!(usage_boost(5, 0) > usage_boost(5, 30 * 86_400));
    assert!(usage_boost(1, 365 * 86_400) > 0);
    assert!(usage_boost(u32::MAX, 0) <= 1500);
}

#[test]
fn filters_alone_list_newest_first() {
    let mut e = engine(&[r"C:\a.pdf", r"C:\b.txt", r"C:\c.PDF", r"C:\d.pdf\"]);
    assert_eq!(names(&mut e, "ext:pdf"), ["c.PDF", "a.pdf"]);
    assert_eq!(names(&mut e, "ext:pdf;txt"), ["c.PDF", "b.txt", "a.pdf"]);
    assert_eq!(names(&mut e, "loai:thumuc"), ["d.pdf", ""]);
}

#[test]
fn kind_size_date_and_negated_filters() {
    let mut e = engine(&[r"C:\a.jpg", r"C:\b.mp4", r"C:\c.docx", r"C:\thu muc\"]);
    assert_eq!(names(&mut e, "loai:anh"), ["a.jpg"]);
    assert_eq!(names(&mut e, "loai:tailieu"), ["c.docx"]);
    assert_eq!(names(&mut e, "size:1000..1500"), ["b.mp4"]);
    assert_eq!(names(&mut e, "size:>=0"), ["c.docx", "b.mp4", "a.jpg"]);
    assert_eq!(names(&mut e, "!loai:anh !loai:thumuc"), ["c.docx", "b.mp4"]);
    assert!(names(&mut e, "ngay:homnay").is_empty());
    assert_eq!(names(&mut e, "a ngay:<1/1/2000"), ["a.jpg"]);
}

#[test]
fn path_filter() {
    let mut e = engine(&[
        r"D:\Kho Hàng\2026\a.txt",
        r"D:\Kho Hàng\b.txt",
        r"D:\Khác\Kho Hàng\c.txt",
        r"C:\Kho Hàng\d.txt",
        r"D:\Kho Hàng 2\e.txt",
    ]);
    assert_eq!(names(&mut e, r#"path:"D:\Kho Hàng" ext:txt"#), ["b.txt", "a.txt"]);
    assert_eq!(names(&mut e, r"path:D:\ ext:txt").len(), 4);
    assert_eq!(names(&mut e, r"path:kho ext:txt").len(), 5);
    assert_eq!(names(&mut e, r"path:hang\20 ext:txt"), ["a.txt"]);
    assert_eq!(names(&mut e, r"path:khac ext:txt"), ["c.txt"]);
    assert!(names(&mut e, r"path:E:\ ext:txt").is_empty());
}

#[test]
fn an_empty_query_finds_nothing() {
    let mut e = engine(&[r"C:\a"]);
    assert!(names(&mut e, "").is_empty());
}

#[test]
fn updates_are_visible_to_the_next_search() {
    let mut e = engine(&[r"C:\cu.txt", r"C:\xoa.txt"]);
    assert_eq!(names(&mut e, "txt").len(), 2);
    let find = |e: &mut LocalEngine, s| e.search(&Request::new(&query(s), 1)).unwrap().hits[0].id;
    let (old, gone, root) = (find(&mut e, "cu"), find(&mut e, "xoa"), find(&mut e, "\"c:\""));
    e.index_mut().rename(old, "Mới.txt".as_bytes()).unwrap();
    e.index_mut().remove(gone);
    e.index_mut().add(NewEntry { parent: Some(root), name: b"them.txt", is_dir: false, size: 0, mtime: 5000 }).unwrap();
    assert_eq!(sorted(names(&mut e, "txt")), ["Mới.txt", "them.txt"]);
    assert_eq!(names(&mut e, "moi"), ["Mới.txt"]);
    assert_eq!(names(&mut e, "ext:txt"), ["them.txt", "Mới.txt"]);
    assert!(names(&mut e, "cu.txt").is_empty());
}

#[test]
fn a_newer_keystroke_cancels_the_running_search() {
    let mut e = engine(&[r"C:\a.txt"]);
    let latest = CancelToken::default();
    let q = query("a");
    let old = latest.begin();
    let new = latest.begin();
    assert!(e.search(&Request { ticket: Some(&old), ..Request::new(&q, 50) }).is_none());
    assert!(e.search(&Request { ticket: Some(&new), ..Request::new(&q, 50) }).is_some());
}

#[test]
fn only_the_limit_is_returned_but_all_are_counted() {
    let paths: Vec<String> = (0..300).map(|i| format!(r"C:\tep {i}.txt")).collect();
    let mut e = engine(&paths.iter().map(String::as_str).collect::<Vec<_>>());
    let r = e.search(&Request::new(&query("tep"), 50)).unwrap();
    assert_eq!((r.hits.len(), r.total), (50, 300));
    assert_eq!(e.search(&Request::new(&query("tep"), 0)).unwrap().hits.len(), 0);
}

/// Thư mục loại trừ được thêm vào mọi câu tìm, nên gõ tiếp vẫn phải lọc trên kết quả cũ và vẫn đúng.
#[test]
fn typing_on_with_an_exclusion_stays_correct() {
    let mut e = engine(&[r"C:\a\hoa.txt", r"C:\b\hoa don.txt", r"C:\b\hoang.txt"]);
    for q in [r"h !path:C:\a", r"ho !path:C:\a", r"hoa !path:C:\a", r"hoa !don !path:C:\a", r"hoa", r"hoa !txt"] {
        let mut fresh = engine(&[r"C:\a\hoa.txt", r"C:\b\hoa don.txt", r"C:\b\hoang.txt"]);
        assert_eq!(names(&mut e, q), names(&mut fresh, q), "{q}");
    }
}
