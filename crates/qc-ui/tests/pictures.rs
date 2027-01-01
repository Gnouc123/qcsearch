//! Nhận dạng chữ bằng chương trình thật. `QC_OCR` là đường dẫn của `qcsearch-ocr.exe`.
#![cfg(windows)]

#[path = "catalog/mod.rs"]
mod catalog;
#[path = "common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qc_core::engine::CancelToken;
use qc_core::protocol::FileHit;
use qc_ntfs::win::Event;
use qc_service::pipe::listen;
use qc_service::security::{Permissions, Sid};
use qc_ui::content::background::{Background, is_idle};
use qc_ui::content::needle::Needle;
use qc_ui::content::needle::Text;
use qc_ui::content::pdf_helper::Pdfs;
use qc_ui::content::recognise::{Helper, Pace, Partial, Recognise};
use qc_ui::content::scan::{Extras, MAX_FOUND, Progress, scan};
use qc_ui::content::store::{Document, End, Store};
use qc_ui::content::texts::{Known, Stamp, Texts};

const PAPER: &[u8] = include_bytes!("anh/quet.jpg");
const PHOTO: &[u8] = include_bytes!("anh/chup-doc.jpg");
const SCREEN: &[u8] = include_bytes!("anh/man-hinh.png");
const PAPER_SIZE: (u32, u32) = (1240, 1754);

fn program() -> PathBuf {
    std::env::var_os("QC_OCR").expect("cần QC_OCR").into()
}

fn pdfs() -> Pdfs {
    Pdfs::new(common::app())
}

fn folder(name: &str) -> PathBuf {
    let p = std::env::temp_dir().canonicalize().unwrap().join(format!("QCsearch-{name}-{}", std::process::id()));
    let p = Path::new(p.to_str().unwrap().trim_start_matches(r"\\?\")).to_owned();
    _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir(&p).unwrap();
    p
}

fn find(files: &[FileHit], text: &str, texts: &Texts, helper: bool) -> (Vec<String>, Progress) {
    let all = Mutex::new(Vec::new());
    let helper = helper.then(|| Box::new(Helper::new(program(), Pace::Waited)) as Box<dyn Recognise>);
    let ticket = CancelToken::default().begin();
    let pictures = Extras { texts: Some(texts), helper, ..Extras::default() };
    let report = |p| all.lock().unwrap().push(p);
    scan(files, &Needle::new(text).unwrap(), MAX_FOUND, &ticket, &pdfs(), pictures, &report);
    let mut all: Vec<Progress> = all.into_inner().unwrap();
    let mut names: Vec<String> = all
        .iter()
        .flat_map(|p| &p.found)
        .map(|(f, _)| String::from_utf8_lossy(&f.path).rsplit('\\').next().unwrap().to_owned())
        .collect();
    names.sort();
    (names, all.pop().unwrap())
}

#[test]
#[ignore = "cần qcsearch-ocr.exe và gói tiếng Anh của Windows"]
fn vietnamese_words_in_pictures_and_scans_are_found() {
    let p = folder("anh");
    let add = |name: &str, data: &[u8]| {
        std::fs::write(p.join(name), data).unwrap();
        FileHit { path: p.join(name).to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 }
    };
    let files = [
        add("Phiếu quét.jpg", PAPER),
        add("chup-doc.jpg", PHOTO),
        add("man-hinh.png", SCREEN),
        add("quet.pdf", &common::scanned_pdf(PAPER, PAPER_SIZE, 3)),
        add("chu.pdf", &common::pdf("Biên bản bàn giao, số lô 42")),
        add("hong.png", b"khong phai anh"),
        add("hong.pdf", b"khong phai pdf"),
    ];
    let texts = Texts::new(p.join("chu.dat"));
    let clock = Instant::now();
    let (names, last) = find(&files, "số lô 42", &texts, true);
    println!("nhận dạng 6 trang và mở chương trình: {} ms", clock.elapsed().as_millis());
    assert_eq!(names, ["Phiếu quét.jpg", "chu.pdf", "chup-doc.jpg", "quet.pdf"]);
    assert_eq!((last.checked, last.skipped.unreadable), (7, 2), "{last:?}");

    // Từ đây không cần chương trình nhận dạng nữa.
    let clock = Instant::now();
    for (text, want) in [
        ("Nguyễn Văn Thưởng", &["Phiếu quét.jpg", "chup-doc.jpg", "quet.pdf"][..]),
        ("ke toan truong", &["Phiếu quét.jpg", "quet.pdf"]),
        ("doanh thu quý 4", &["man-hinh.png"]),
        ("nền trong suốt", &["man-hinh.png"]),
        ("attached invoice", &["man-hinh.png"]),
        ("CamScanner", &["quet.pdf"]),
        ("số lô 43", &[]),
        ("không có chữ này", &[]),
    ] {
        let (names, _) = find(&files, text, &texts, false);
        assert_eq!(names, want, "{text}");
    }
    println!("7 lượt tìm khi đã nhận dạng: {} ms", clock.elapsed().as_millis());

    // Cả ba trang đều được đọc, và dừng giữa chừng thì làm tiếp được.
    let mut helper = Helper::new(program(), Pace::Idle);
    let mut partial = Partial::default();
    let path = p.join("quet.pdf");
    let path = path.to_str().unwrap().as_bytes();
    let mut left = 1;
    let mut go = || {
        left -= 1;
        left >= 0
    };
    assert!(helper.read(path, 20, &mut partial, &mut go).is_err());
    helper.rest();
    let Ok(Known::Text(text)) = helper.read(path, 20, &mut partial, &mut || true) else { panic!() };
    assert_eq!(qc_core::text::fold(&text).matches("phieu xuat kho").count(), 3, "{text}");
    // Đọc xong thì không giữ file nữa, dù chương trình nhận dạng còn chạy.
    let copy = p.join("quet-2.pdf");
    std::fs::rename(p.join("quet.pdf"), &copy).unwrap();
    let path = copy.to_str().unwrap().as_bytes();
    // PDF đã có đủ chữ thì không phải nhận dạng.
    let none = helper.read(path, 5000, &mut Partial::default(), &mut || true).unwrap();
    assert_eq!(none, Known::Text(String::new()));
    std::fs::remove_file(&copy).unwrap();
    drop((helper, texts));
    std::fs::remove_dir_all(&p).unwrap();
}

#[test]
#[ignore = "cần qcsearch-ocr.exe và gói tiếng Anh của Windows"]
fn pictures_are_read_in_the_background() {
    println!("máy đang rảnh: {}", is_idle());
    let p = folder("nen");
    std::fs::write(p.join("a.png"), SCREEN).unwrap();
    std::fs::write(p.join("b.pdf"), common::scanned_pdf(PAPER, PAPER_SIZE, 1)).unwrap();
    let pipe = format!(r"\\.\pipe\QCsearch-nen-{}", std::process::id());
    let stop = Arc::new(Event::new().unwrap());
    std::fs::write(p.join("c.docx"), common::docx("Số lô 42")).unwrap();
    let catalog = catalog::catalog(&p, &["a.png", "b.pdf", "c.docx"]);
    // Thư mục bị loại trừ, viết khác hoa thường và dấu như dịch vụ cho phép.
    let hidden = p.join("Bí mật");
    std::fs::create_dir(&hidden).unwrap();
    std::fs::write(hidden.join("d.txt"), "rieng tu").unwrap();
    let excluded = vec![p.join("bi MAT").to_str().unwrap().to_owned()];
    catalog.set_scope(qc_core::protocol::Scope { off: Vec::new(), excluded }).unwrap();
    let mine = Permissions::parse(&format!("D:P(A;;GA;;;{})", Sid::current().unwrap().as_str())).unwrap();
    let store = folder("nen-chu").join("chu.dat");
    let texts = Arc::new(Texts::new(store.clone()));
    let folders = vec![p.to_str().unwrap().to_owned()];
    let documents = Arc::new(Store::new(store.with_file_name("kho.dat")));
    let stamp = |path: &std::path::Path| Stamp::of(&std::fs::metadata(path).unwrap());
    let has = |path: &std::path::Path| documents.has(path.to_str().unwrap().as_bytes(), stamp(path));
    let secret = hidden.join("d.txt");
    let old = Document { end: End::Fine, letters: 0, text: Text::new("rieng tu".into()) };
    documents.put(secret.to_str().unwrap().as_bytes(), stamp(&secret), &old);
    let new = |idle| Background::new(pipe.clone(), folders.clone(), Arc::new(pdfs()), idle);
    let start = |b: &Background| b.start(Some((Arc::clone(&texts), program())), Some(Arc::clone(&documents)));
    let (busy, rested) = (new(|| false), new(|| true));
    let known = |name: &str| {
        let path = p.join(name);
        texts.get(path.to_str().unwrap().as_bytes(), Stamp::of(&std::fs::metadata(&path).unwrap()))
    };
    std::thread::scope(|s| {
        s.spawn(|| listen(&pipe, &mine, &catalog, &stop));
        std::thread::sleep(Duration::from_millis(500));
        start(&busy);
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(known("a.png"), None, "máy đang bận thì không được chạy");
        busy.stop();
        start(&rested);
        let clock = Instant::now();
        while (known("a.png").is_none() || known("b.pdf").is_none()) && clock.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(50));
        }
        stop.set();
    });
    let Some(Known::Text(text)) = known("b.pdf") else { panic!("chưa đọc PDF") };
    assert!(qc_core::text::fold(&text).contains("so lo 42"), "{text}");
    assert!(matches!(known("a.png"), Some(Known::Text(t)) if t.contains("doanh thu")));
    assert!(has(&p.join("b.pdf")) && has(&p.join("c.docx")), "tài liệu phải vào kho");
    assert!(!has(&secret), "chữ trong thư mục bị loại trừ phải bị bỏ");
    rested.stop();
    texts.forget().unwrap();
    assert!(!store.exists() && known("a.png").is_none());
    std::fs::remove_dir_all(&p).unwrap();
}
