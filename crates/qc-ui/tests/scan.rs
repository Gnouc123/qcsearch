//! Tìm nội dung trên các file thật trong thư mục tạm.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::sync::Mutex;

use common::*;
use qc_core::engine::CancelToken;
use qc_core::protocol::FileHit;
use qc_ui::content::needle::Needle;
use qc_ui::content::pdf_helper::Pdfs;
use qc_ui::content::recognise::{Partial, Recognise, Stop};
use qc_ui::content::scan::{Extras, MAX_FOUND, MAX_SIZE, Progress, Skipped, scan};
use qc_ui::content::texts::{Known, Texts};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("qcsearch-{name}-Tài liệu-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }

    fn add(&self, name: &str, data: &[u8]) -> FileHit {
        let p = self.0.join(name);
        std::fs::write(&p, data).unwrap();
        self.missing(name)
    }

    fn missing(&self, name: &str) -> FileHit {
        FileHit { path: self.0.join(name).to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pdfs() -> Pdfs {
    Pdfs::new(common::app())
}

fn run(files: &[FileHit], text: &str) -> Vec<Progress> {
    run_with(files, text, Extras::default())
}

fn run_with(files: &[FileHit], text: &str, pictures: Extras) -> Vec<Progress> {
    let all = Mutex::new(Vec::new());
    let ticket = CancelToken::default().begin();
    let report = |p| all.lock().unwrap().push(p);
    scan(files, &Needle::new(text).unwrap(), MAX_FOUND, &ticket, &pdfs(), pictures, &report);
    all.into_inner().unwrap()
}

fn names(all: &[Progress]) -> Vec<String> {
    let path = |f: &FileHit| String::from_utf8(f.path.clone()).unwrap();
    let mut v: Vec<_> = all
        .iter()
        .flat_map(|p| &p.found)
        .map(|(f, _)| path(f).rsplit(std::path::MAIN_SEPARATOR).next().unwrap().to_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn matching_files_of_every_kind_are_reported_with_their_text() {
    let f = Folder::new("loai");
    let files = [
        f.add("Ghi chú.txt", "Số lô 42".as_bytes()),
        f.add("b.DOCX", &zip(&[("word/document.xml", "<w:p><w:t>có số lô 42</w:t></w:p>".as_bytes(), true)])),
        f.add("c.xlsx", &zip(&[("xl/sharedStrings.xml", "<si><t>số lô 42</t></si>".as_bytes(), true)])),
        f.add("d.pptm", &zip(&[("ppt/slides/slide1.xml", "<a:t>số lô 42</a:t>".as_bytes(), true)])),
        f.add("khong.txt", b"khac"),
    ];
    let all = run(&files, "số lô 42");
    assert_eq!(names(&all), ["Ghi chú.txt", "b.DOCX", "c.xlsx", "d.pptm"]);
    let last = all.last().unwrap();
    assert!(last.done);
    assert_eq!((last.checked, last.skipped), (5, Skipped::default()));
    assert!(all.windows(2).all(|w| w[0].checked <= w[1].checked && !w[0].done));
    let snippet = &all.iter().flat_map(|p| &p.found).find(|(f, _)| f.path.ends_with(b"b.DOCX")).unwrap().1;
    assert_eq!(snippet.text, "có số lô 42");
}

#[test]
fn files_that_cannot_be_read_are_counted() {
    let f = Folder::new("hong");
    let big = f.add("lon.txt", b"");
    std::fs::File::options().write(true).open(f.0.join("lon.txt")).unwrap().set_len(MAX_SIZE + 1).unwrap();
    let files = [big, f.add("hong.docx", b"khong phai zip"), f.missing("da-xoa.txt"), f.add("phim.ts", &[0; 100])];
    let last = run(&files, "abc").pop().unwrap();
    assert_eq!((last.checked, last.skipped), (4, Skipped { big: 1, cloud: 0, unreadable: 3 }));
}

#[test]
fn a_search_stops_after_enough_files() {
    let f = Folder::new("nhieu");
    let files: Vec<_> = (0..MAX_FOUND + 50).map(|i| f.add(&format!("{i}.txt"), b"abc")).collect();
    let all = run(&files, "abc");
    assert_eq!(names(&all).len(), MAX_FOUND);
    assert!(all.last().unwrap().done);
}

#[test]
fn a_cancelled_search_reports_nothing_more() {
    let f = Folder::new("huy");
    let files: Vec<_> = (0..50).map(|i| f.add(&format!("{i}.txt"), b"abc")).collect();
    let (token, needle) = (CancelToken::default(), Needle::new("abc").unwrap());
    let ticket = token.begin();
    let count = Mutex::new(0);
    scan(&files, &needle, MAX_FOUND, &ticket, &pdfs(), Extras::default(), &|_| {
        *count.lock().unwrap() += 1;
        token.begin();
    });
    assert_eq!(*count.lock().unwrap(), 1);
}

/// Nhận dạng giả: chữ trong "ảnh" là chính nội dung file.
struct Fake {
    seen: std::sync::Arc<Mutex<Vec<String>>>,
    works: bool,
}

impl Recognise for Fake {
    fn read(&mut self, path: &[u8], _: u32, _: &mut Partial, go: &mut dyn FnMut() -> bool) -> Result<Known, Stop> {
        if !self.works {
            return Err(Stop::Unavailable);
        }
        if !go() {
            return Err(Stop::Asked);
        }
        let path = String::from_utf8(path.to_vec()).unwrap();
        self.seen.lock().unwrap().push(path.rsplit(std::path::MAIN_SEPARATOR).next().unwrap().to_owned());
        let text = std::fs::read_to_string(path).unwrap();
        Ok(if text == "hong" { Known::Bad } else { Known::Text(text) })
    }
}

#[test]
fn pictures_are_recognised_once_and_after_other_files() {
    let f = Folder::new("anh");
    let texts = Texts::new(f.0.join("chu.dat"));
    let files = [
        f.add("a.PNG", "Hóa đơn, số lô 42".as_bytes()),
        f.add("b.jpg", b"khac"),
        f.add("c.webp", b"hong"),
        f.add("d.txt", "số lô 42".as_bytes()),
    ];
    let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
    let fake = |works| Some(Box::new(Fake { seen: seen.clone(), works }) as Box<dyn Recognise>);

    // Tắt việc đọc ảnh.
    let last = run(&files, "số lô").pop().unwrap();
    assert_eq!((last.checked, last.skipped.unreadable), (4, 3));
    // Tìm mọi thứ: ảnh chưa đọc thì bỏ qua, không bắt người dùng chờ.
    let all = run_with(&files, "số lô", Extras { texts: Some(&texts), helper: None, ..Extras::default() });
    assert_eq!((names(&all), all.last().unwrap().skipped.unreadable), (vec!["d.txt".to_owned()], 0));
    // Không chạy được chương trình nhận dạng: không được ghi nhớ là ảnh hỏng.
    let last = run_with(&files, "số lô", Extras { texts: Some(&texts), helper: fake(false), ..Extras::default() })
        .pop()
        .unwrap();
    assert_eq!((last.checked, last.skipped.unreadable), (4, 3));

    let all = run_with(&files, "số lô", Extras { texts: Some(&texts), helper: fake(true), ..Extras::default() });
    assert_eq!(names(&all), ["a.PNG", "d.txt"]);
    assert_eq!(*seen.lock().unwrap(), ["a.PNG", "b.jpg", "c.webp"]);
    let (first, last) = (all.iter().position(|p| p.pictures).unwrap(), all.last().unwrap());
    assert!(all[..first].iter().any(|p| !p.found.is_empty()), "file chữ phải có trước");
    assert_eq!((last.checked, last.skipped.unreadable, last.done, last.pictures), (4, 1, true, false));

    // Lần sau có ngay, kể cả khi mở lại chương trình.
    for texts in [texts, Texts::new(f.0.join("chu.dat"))] {
        let all = run_with(&files, "so lo", Extras { texts: Some(&texts), helper: None, ..Extras::default() });
        assert_eq!((names(&all).len(), all.last().unwrap().skipped.unreadable), (2, 1));
        assert_eq!(seen.lock().unwrap().len(), 3);
    }
    // Dấu đọc sai trong ảnh không làm mất kết quả; file chữ thì dấu vẫn phải đúng.
    let wrong = [f.add("e.png", "Sö lỗ 42".as_bytes()), f.add("e.txt", "Sö lỗ 42".as_bytes())];
    let texts = Texts::new(f.0.join("chu.dat"));
    let all = run_with(&wrong, "số lô 42", Extras { texts: Some(&texts), helper: fake(true), ..Extras::default() });
    assert_eq!(names(&all), ["e.png"]);
    seen.lock().unwrap().pop();
    drop(texts);
    // Ảnh đổi thì đọc lại.
    f.add("b.jpg", "số lô mới".as_bytes());
    let texts = Texts::new(f.0.join("chu.dat"));
    let all = run_with(&files, "số lô mới", Extras { texts: Some(&texts), helper: fake(true), ..Extras::default() });
    assert_eq!((names(&all), seen.lock().unwrap().len()), (vec!["b.jpg".to_owned()], 4));
}

#[cfg(windows)]
#[test]
fn text_inside_a_pdf_is_found() {
    let f = Folder::new("pdf");
    let files =
        [f.add("a.pdf", &pdf("Phiếu xuất kho, số lô 42")), f.add("b.pdf", &pdf("khac")), f.add("c.pdf", b"hong")];
    let all = run(&files, "số lô 42");
    assert_eq!(names(&all), ["a.pdf"], "{:?}", all.last());
    let last = all.last().unwrap();
    assert_eq!((last.checked, last.skipped.unreadable), (3, 1), "file hỏng phải được đếm");
}

/// Đo thời gian đọc 300 PDF; đặt `QC_PDFS` là một thư mục để đo với PDF có sẵn.
#[cfg(windows)]
#[test]
#[ignore = "chỉ để đo"]
fn time_to_read_many_pdfs() {
    let f = Folder::new("nhieu-pdf");
    let files: Vec<_> = if let Some(folder) = std::env::var_os("QC_PDFS") {
        let all = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
        let pdfs = all.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")));
        pdfs.map(|p| FileHit { path: p.to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 }).collect()
    } else {
        let text = "Biên bản bàn giao hàng hóa tại kho ".repeat(60);
        (0..300).map(|i| f.add(&format!("{i}.pdf"), &pdf(&text))).collect()
    };
    for _ in 0..3 {
        let clock = std::time::Instant::now();
        let last = run(&files, "không có chữ này").pop().unwrap();
        println!(
            "{} PDF, {} không đọc được: {} ms",
            last.checked,
            last.skipped.unreadable,
            clock.elapsed().as_millis()
        );
    }
}

/// File chỉ có trên mây mang các cờ này; đọc nó sẽ làm máy tải về.
#[cfg(windows)]
#[test]
fn files_kept_in_the_cloud_are_not_opened() {
    let f = Folder::new("may");
    let files = [f.add("a.txt", b"abc")];
    assert!(std::process::Command::new("attrib").arg("+O").arg(f.0.join("a.txt")).status().unwrap().success());
    let last = run(&files, "abc").pop().unwrap();
    assert_eq!(last.skipped, Skipped { cloud: 1, ..Skipped::default() });
}
