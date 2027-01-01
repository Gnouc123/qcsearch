//! Kho chữ của tài liệu, và việc tìm qua kho phải cho đúng kết quả như đọc thẳng từ file.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::sync::Mutex;

use common::*;
use memchr::memmem::Finder;
use qc_core::engine::CancelToken;
use qc_core::protocol::FileHit;
use qc_ui::content::needle::{Needle, Snippet, Text};
use qc_ui::content::pdf_helper::Pdfs;
use qc_ui::content::recognise::Pace;
use qc_ui::content::scan::{Extras, MAX_FOUND, Remembered, Skipped, remember, scan};
use qc_ui::content::store::{Document, End, Store};
use qc_ui::content::texts::Stamp;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("qcsearch-kho-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }

    fn add(&self, name: &str, data: &[u8]) -> FileHit {
        let p = self.0.join(name);
        std::fs::write(&p, data).unwrap();
        FileHit { path: p.to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 }
    }

    fn store(&self) -> Store {
        Store::new(self.0.join("kho.dat"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

type Answer = (Vec<(String, Snippet)>, usize, Skipped);

fn look(files: &[FileHit], text: &str, store: Option<&Store>, most: usize) -> Answer {
    let (found, last) = (Mutex::new(Vec::new()), Mutex::new((0, Skipped::default())));
    let ticket = CancelToken::default().begin();
    let extras = Extras { store, ..Extras::default() };
    scan(files, &Needle::new(text).unwrap(), most, &ticket, &Pdfs::new(app()), extras, &|p| {
        found.lock().unwrap().extend(p.found.into_iter().map(|(f, s)| (String::from_utf8(f.path).unwrap(), s)));
        *last.lock().unwrap() = (p.checked, p.skipped);
    });
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let (checked, skipped) = last.into_inner().unwrap();
    (found, checked, skipped)
}

fn document(text: &str) -> Document {
    Document { end: End::Fine, letters: 7, text: Text::new(text.into()) }
}

const A: Stamp = Stamp { size: 1, time: 2 };
const B: Stamp = Stamp { size: 1, time: 3 };

/// Chữ của file nếu kho còn nhớ.
fn text(s: &Store, path: &str, stamp: Stamp) -> Option<String> {
    s.look(path.as_bytes(), stamp, &Finder::new(""), &mut Vec::new()).map(|s| s.text.unwrap())
}

#[test]
fn documents_are_remembered_until_the_file_changes() {
    let f = Folder::new("nho");
    let s = f.store();
    assert_eq!(text(&s, "a", A), None);
    s.put(b"a", A, &document("Số lô"));
    s.put(b"b", A, &Document { end: End::Damaged, letters: 0, text: Text::new(String::new()) });
    drop(s);
    let s = f.store();
    assert_eq!((text(&s, "a", A).as_deref(), text(&s, "a", B)), (Some("Số lô"), None));
    let look = |needle: &str, path: &str| s.look(path.as_bytes(), A, &Finder::new(needle), &mut Vec::new()).unwrap();
    assert_eq!((look("so lo", "a").text.is_some(), look("so la", "a").text), (true, None));
    assert_eq!((look("x", "a").letters, look("x", "b").end), (7, End::Damaged));
    s.put(b"a", B, &document("mới"));
    assert_eq!((text(&s, "a", A), text(&s, "a", B).as_deref()), (None, Some("mới")));
    s.forget().unwrap();
    s.put(b"a", A, &document("x"));
    assert!(text(&s, "a", A).is_none() && !f.0.join("kho.dat").exists() && !f.0.join("kho.idx").exists());
}

/// Hỏng ở đâu thì cũng chỉ mất phần đã nhớ: không dừng, không bao giờ trả về chữ sai, và ghi tiếp được.
#[test]
fn a_damaged_store_never_gives_wrong_text() {
    let f = Folder::new("hong");
    let s = f.store();
    let texts = [("a", "Số lô bốn hai"), ("b", ""), ("c", "Hợp đồng mua bán số 7")];
    for (path, t) in texts {
        s.put(path.as_bytes(), A, &document(t));
    }
    drop(s);
    let whole = ["kho.dat", "kho.idx"].map(|n| (f.0.join(n), std::fs::read(f.0.join(n)).unwrap()));
    let restore = || whole.iter().for_each(|(p, d)| std::fs::write(p, d).unwrap());
    let check = |what: String| {
        let s = f.store();
        for (path, t) in texts {
            let got = text(&s, path, A);
            assert!(got.is_none() || got.as_deref() == Some(t), "{what}: {path} thành {got:?}");
        }
        s.put(b"d", A, &document("thêm"));
        drop(s);
        assert_eq!(text(&f.store(), "d", A).as_deref(), Some("thêm"), "{what}");
        restore();
    };
    for (path, data) in &whole {
        for at in 0..data.len() {
            std::fs::write(path, &data[..at]).unwrap();
            check(format!("{} cắt ở {at}", path.display()));
            for flip in [1, 0x80] {
                let mut bad = data.clone();
                bad[at] ^= flip;
                std::fs::write(path, &bad).unwrap();
                check(format!("{} hỏng ở {at}", path.display()));
            }
        }
        std::fs::remove_file(path).unwrap();
        check(format!("mất {}", path.display()));
    }
}

#[test]
fn text_of_deleted_files_is_removed() {
    let f = Folder::new("don");
    let s = f.store();
    for (path, t) in [("a", "Cũ kỹ"), ("b", "Bí mật"), ("c", "Còn lại"), ("a", "Mới")] {
        s.put(path.as_bytes(), if t == "Mới" { B } else { A }, &document(t));
    }
    let raw = || {
        let read = |n| String::from_utf8_lossy(&std::fs::read(f.0.join(n)).unwrap()).into_owned();
        read("kho.dat") + &read("kho.idx")
    };
    s.tidy(|p| p != b"b", || false).unwrap();
    assert!(text(&s, "b", A).is_some(), "bị bảo thôi thì giữ nguyên");
    s.tidy(|p| p != b"b", || true).unwrap();
    for s in [s, f.store()] {
        assert_eq!((text(&s, "a", B).as_deref(), text(&s, "b", A)), (Some("Mới"), None));
        assert_eq!(text(&s, "c", A).as_deref(), Some("Còn lại"));
        s.put(b"d", A, &document("Thêm"));
        assert_eq!(text(&s, "d", A).as_deref(), Some("Thêm"));
        drop(s);
        let raw = raw();
        assert!(["Cũ kỹ", "cu ky", "Bí mật", "bi mat"].iter().all(|t| !raw.contains(t)));
    }
    let s = f.store();
    s.forget().unwrap();
    s.put(b"a", A, &document("x"));
    assert!(!s.has(b"a", A));
    s.resume();
    s.put(b"a", A, &document("x"));
    assert!(s.has(b"a", A));
}

#[test]
fn a_file_is_remembered_without_searching() {
    let f = Folder::new("doc-truoc");
    let s = f.store();
    let files = [f.add("a.txt", "Số lô 42".as_bytes()), f.add("lon.txt", "a b ".repeat(2_000_000).as_bytes())];
    let pdfs = Pdfs::new(app());
    let mut reader = pdfs.reader(Pace::Idle);
    let mut read = |file: &FileHit, go: bool| remember(&file.path, &s, &mut reader, &mut || go);
    assert_eq!(read(&files[0], false), Remembered::Stopped);
    assert_eq!(read(&files[0], true), Remembered::Yes);
    assert_eq!(read(&files[1], true), Remembered::No, "quá dài");
    assert_eq!(look(&files[..1], "số lô", Some(&s), MAX_FOUND).0.len(), 1);
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const WORDS: &str = "Công ty hợp đồng số lô lỗ LÔ 42 423 thanh toán đơn giá Nguyễn Văn Đức khách hàng Đà Nẵng \
    ngày 01/01/2027 người lao động thuế GTGT 10% kho hàng ho\u{301}a đơn Straße ﬁle 日本 がぎ k\u{1ec7} \
    so\u{302}\u{301} to\u{ad}án gi\u{200b}á tie\u{302}\u{301}ng";

/// So từng kết quả, từng đoạn trích, từng số đếm, ở cả ba lúc: kho trống, kho đầy một phần, kho đầy.
#[test]
fn a_search_through_the_store_is_the_same_as_reading_the_files() {
    let f = Folder::new("so-sanh");
    let words: Vec<&str> = WORDS.split(' ').filter(|w| !w.is_empty()).collect();
    let mut r = Random(0x1234_5678_9abc_def1);
    let breaks = [" ", " ", " ", "  ", "\n", "\r\n", "\t", "\u{a0}"];
    let (mut files, mut written) = (Vec::new(), Vec::new());
    for i in 0..60 {
        // Vài file dài hơn bộ đệm của `Seeker`.
        let count = if i % 30 == 0 { 60_000 } else { 5 + r.below(300) };
        let mut t = String::new();
        for _ in 0..count {
            t += words[r.below(words.len())];
            t += breaks[r.below(breaks.len())];
        }
        let file = match i % 4 {
            0 => f.add(&format!("{i}.txt"), t.as_bytes()),
            1 => f.add(&format!("{i}.docx"), &docx(&t.replace('\n', "</w:t><w:br/><w:t>"))),
            2 => f.add(
                &format!("{i}.xlsx"),
                &zip(&[("xl/sharedStrings.xml", format!("<si><t>{t}</t></si>").as_bytes(), true)]),
            ),
            _ => f.add(&format!("{i}.csv"), &t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()),
        };
        files.push(file);
        written.push(t);
    }
    let cut = docx(&written[2]);
    files.push(f.add("cut.docx", &cut[..cut.len() / 2]));
    files.push(f.add("nhi-phan.txt", &[0, 1, 2, 0, 0, 9]));
    files.push(f.add("trong.txt", b""));
    files.push(FileHit { path: f.0.join("da-xoa.txt").to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 });

    let mut needles: Vec<String> =
        ["không có ở đâu", "khong co", "ss", "file", "hoá đơn", "tiếng", "số lỗ"].map(String::from).into();
    while needles.len() < 260 {
        // Một đoạn bất kỳ lấy từ file, rồi đổi kiểu gõ.
        let t: Vec<char> = written[r.below(written.len())].chars().take(3000).collect();
        let from = r.below(t.len() - 20);
        let piece: String = t[from..from + 3 + r.below(16)].iter().collect();
        let piece = match needles.len() % 4 {
            0 => piece,
            1 => qc_core::text::fold(&piece),
            2 => piece.to_uppercase(),
            _ => piece.replace('ô', "ồ").split_whitespace().collect::<Vec<_>>().join("   "),
        };
        if Needle::new(&piece).is_some() {
            needles.push(piece);
        }
    }
    let store = f.store();
    let mut matched = 0;
    // 20 cụm đầu tìm khi kho còn trống dần đầy, sau đó kho đã đầy. Cứ 50 cụm thì mở lại kho một lần.
    let mut stores = Some(store);
    for (n, needle) in needles.iter().enumerate() {
        if n % 50 == 0 {
            stores = None;
            stores.get_or_insert_with(|| f.store());
        }
        let plain = look(&files, needle, None, usize::MAX);
        if n < 10 {
            // Kho trống: mọi file được đọc và ghi trong chính lượt này.
            let g = Folder::new("so-sanh-trong");
            assert_eq!(look(&files, needle, Some(&g.store()), usize::MAX), plain, "kho trống, {needle:?}");
        }
        assert_eq!(look(&files, needle, stores.as_ref(), usize::MAX), plain, "{needle:?}");
        matched += plain.0.len();
    }
    assert!(matched > 2000, "phải có đủ chỗ khớp để so: {matched}");
    // Mọi file đọc được đều đã vào kho, kể cả file khớp.
    let s = stores.unwrap();
    let stamp = |f: &FileHit| Stamp::of(&std::fs::metadata(std::str::from_utf8(&f.path).unwrap()).unwrap());
    assert!(files[..files.len() - 1].iter().all(|f| s.has(&f.path, stamp(f))));
}

#[test]
fn changed_renamed_and_deleted_files_are_noticed() {
    let f = Folder::new("doi");
    let s = f.store();
    let files = [f.add("a.txt", b"mot hai"), f.add("b.txt", b"mot ba")];
    let names = |files: &[FileHit], t: &str| look(files, t, Some(&s), MAX_FOUND).0.len();
    assert_eq!((names(&files, "mot"), names(&files, "mot")), (2, 2));
    f.add("a.txt", b"da sua lai");
    assert_eq!((names(&files, "mot"), names(&files, "da sua")), (1, 1));
    std::fs::rename(f.0.join("b.txt"), f.0.join("c.txt")).unwrap();
    assert_eq!(look(&files, "mot", Some(&s), MAX_FOUND), (vec![], 2, Skipped { unreadable: 1, ..Skipped::default() }));
    let moved = [FileHit { path: f.0.join("c.txt").to_str().unwrap().into(), ..files[1].clone() }];
    assert_eq!((names(&moved, "mot ba"), names(&moved, "mot ba")), (1, 1));
}

/// Hủy giữa chừng: chữ của file đọc dở không được vào kho.
#[test]
fn a_cancelled_search_stores_only_whole_files() {
    let f = Folder::new("huy");
    let long = "dau tien roi tiep theo ".repeat(40_000) + "o cuoi";
    let files: Vec<_> = (0..12).map(|i| f.add(&format!("{i}.txt"), long.as_bytes())).collect();
    let s = f.store();
    for most in 1..6 {
        let token = CancelToken::default();
        let (ticket, reports) = (token.begin(), Mutex::new(0));
        let extras = Extras { store: Some(&s), ..Extras::default() };
        scan(&files, &Needle::new("dau tien").unwrap(), MAX_FOUND, &ticket, &Pdfs::new(app()), extras, &|_| {
            let mut n = reports.lock().unwrap();
            *n += 1;
            if *n == most {
                token.begin();
            }
        });
        assert_eq!(look(&files, "o cuoi", Some(&s), MAX_FOUND).0.len(), files.len());
    }
}

/// File đang bị chương trình khác khóa thì không được nhớ là hỏng.
#[cfg(windows)]
#[test]
fn a_locked_file_is_read_again_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Folder::new("khoa");
    let s = f.store();
    let files = [f.add("a.txt", b"mot hai")];
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(f.0.join("a.txt")).unwrap();
    assert!(look(&files, "mot", Some(&s), MAX_FOUND).0.is_empty());
    drop(lock);
    assert_eq!(look(&files, "mot", Some(&s), MAX_FOUND).0.len(), 1);
}

#[cfg(windows)]
#[test]
fn text_of_a_pdf_is_stored() {
    let f = Folder::new("pdf");
    let files =
        [f.add("a.pdf", &pdf("Phiếu xuất kho, số lô 42")), f.add("b.pdf", &pdf("khac")), f.add("c.pdf", b"hong")];
    let s = f.store();
    for needle in ["số lô 42", "phieu xuat", "khac", "khong co"] {
        let plain = look(&files, needle, None, MAX_FOUND);
        for _ in 0..2 {
            assert_eq!(look(&files, needle, Some(&s), MAX_FOUND), plain, "{needle}");
        }
    }
    let stamp = Stamp::of(&std::fs::metadata(f.0.join("a.pdf")).unwrap());
    assert!(s.has(&files[0].path, stamp));
}

/// So cách đọc thẳng với kho chữ trên 3.000 file Word, Excel và file chữ.
#[test]
#[ignore = "chỉ để đo"]
fn time_to_search_many_documents() {
    let f = Folder::new("do");
    let words: Vec<&str> = WORDS.split(' ').filter(|w| !w.is_empty()).collect();
    let mut r = Random(0x1234_5678_9abc_def1);
    let mut files = Vec::new();
    for i in 0..3000 {
        let mut t = String::new();
        for _ in 0..2000 + r.below(6500) {
            t += words[r.below(words.len())];
            t += " ";
        }
        if i % 190 == 0 {
            t += "ZQ7788";
        }
        files.push(match i {
            0..1500 => f.add(&format!("{i}.docx"), &docx(&t)),
            1500..2200 => {
                let cells = format!("<si><t>{}</t></si>", t.replace(" 42 ", "</t></si><si><t>"));
                f.add(&format!("{i}.xlsx"), &zip(&[("xl/sharedStrings.xml", cells.as_bytes(), true)]))
            }
            _ => f.add(&format!("{i}.txt"), t.as_bytes()),
        });
    }
    let time = |needle: &str, store: Option<&Store>| {
        let clock = std::time::Instant::now();
        let found = look(&files, needle, store, MAX_FOUND).0.len();
        (clock.elapsed().as_micros() as f64 / 1000.0, found)
    };
    let show = |what: &str, mut all: Vec<(f64, usize)>| {
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (low, middle, high) = (all[0].0, all[all.len() / 2], all[all.len() - 1].0);
        println!("{what}: {:.0} ms ({low:.0} đến {high:.0}), {} file khớp", middle.0, middle.1);
    };
    // Xen kẽ hai cách, để lúc máy chậm thì cả hai cùng chậm.
    let (mut plain, mut empty) = (Vec::new(), Vec::new());
    for _ in 0..5 {
        plain.push(time("tau vu tru", None));
        let s = f.store();
        empty.push(time("tau vu tru", Some(&s)));
        s.forget().unwrap();
    }
    show("Đọc thẳng", plain);
    show("Kho trống", empty);
    time("tau vu tru", Some(&f.store()));
    show("Kho đầy, vừa mở", (0..5).map(|_| time("tau vu tru", Some(&f.store()))).collect());
    let s = f.store();
    for needle in ["ZQ7788", "tàu vũ trụ", "tau vu tru", "hợp đồng"] {
        show(&format!("Kho đầy, {needle}"), (0..5).map(|_| time(needle, Some(&s))).collect());
    }
    let changed = |round: u64| {
        for file in files.iter().step_by(60) {
            let file = std::fs::File::options().write(true).open(std::str::from_utf8(&file.path).unwrap()).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + round);
            file.set_modified(at).unwrap();
        }
        time("tau vu tru", Some(&s))
    };
    show("Kho đầy, 50 file vừa sửa", (0..5).map(changed).collect());
    let clock = std::time::Instant::now();
    for file in &files {
        std::hint::black_box(std::fs::symlink_metadata(std::str::from_utf8(&file.path).unwrap()).unwrap());
    }
    println!("Riêng hỏi giờ sửa, một luồng: {} ms", clock.elapsed().as_millis());
    let size = |name: &str| std::fs::metadata(f.0.join(name)).unwrap().len() >> 20;
    println!("Kho: {} MB chữ gốc, {} MB chữ bỏ dấu", size("kho.dat"), size("kho.idx"));
}
