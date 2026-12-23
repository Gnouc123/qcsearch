//! Tìm nội dung trên các file thật trong thư mục tạm.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::sync::Mutex;

use common::*;
use qc_core::engine::CancelToken;
use qc_core::protocol::FileHit;
use qc_ui::content::needle::Needle;
use qc_ui::content::scan::{MAX_FOUND, MAX_SIZE, Progress, Skipped, scan};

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

fn run(files: &[FileHit], text: &str) -> Vec<Progress> {
    let all = Mutex::new(Vec::new());
    let ticket = CancelToken::default().begin();
    scan(files, &Needle::new(text).unwrap(), &ticket, &|p| all.lock().unwrap().push(p));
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
    scan(&files, &needle, &ticket, &|_| {
        *count.lock().unwrap() += 1;
        token.begin();
    });
    assert_eq!(*count.lock().unwrap(), 1);
}

#[cfg(windows)]
#[test]
fn text_inside_a_pdf_is_found() {
    for k in [
        r"HKCR\.pdf",
        r"HKLM\SOFTWARE\Classes\CLSID\{F6594A6D-D57F-4EFD-B2C3-DCD9779E382E}",
        r"HKLM\SOFTWARE\Classes\CLSID\{6C337B26-3E38-4F98-813B-FBA18BAB64F5}",
    ] {
        let o = std::process::Command::new("reg").args(["query", k, "/s"]).output().unwrap();
        eprintln!("CHẨN ĐOÁN {k}\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
    let f = Folder::new("pdf");
    let files =
        [f.add("a.pdf", &pdf("Phiếu xuất kho, số lô 42")), f.add("b.pdf", &pdf("khac")), f.add("c.pdf", b"hong")];
    let all = run(&files, "số lô 42");
    assert_eq!(names(&all), ["a.pdf"], "{:?}", all.last());
    let last = all.last().unwrap();
    assert_eq!((last.checked, last.skipped.unreadable), (3, 1), "file hỏng phải được đếm");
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
