//! PDF làm treo hoặc sập tiến trình phụ không được ảnh hưởng tới lượt tìm.
//!
//! Chương trình đọc PDF ở đây là giả: chính file thử này, chạy lại với tham số mà QCsearch dùng. Tên file quyết định nó
//! làm gì. Vì thế file thử tự có `main` và không nhận bộ lọc tên bài thử.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use qc_core::engine::CancelToken;
use qc_core::protocol::FileHit;
use qc_ui::content::Sink;
use qc_ui::content::needle::Needle;
use qc_ui::content::pdf_helper::{ARGUMENT, Pdfs, serve};
use qc_ui::content::recognise::{Partial, Recognise, Stop};
use qc_ui::content::scan::{Extras, MAX_FOUND, Progress, scan};
use qc_ui::content::texts::{Known, Texts};

const PATIENCE: Duration = Duration::from_millis(1500);
const FOREVER: Duration = Duration::from_secs(120);

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some(ARGUMENT) => _ = serve(&mut io::stdin().lock(), &mut io::stdout().lock(), &mut fake_read),
        // Đóng vai QCsearch bị tắt ngang trong lúc tiến trình phụ đang treo.
        Some("--parent") => {
            let folder = PathBuf::from(std::env::args().nth(2).unwrap());
            Pdfs::with_patience(std::env::current_exe().unwrap(), FOREVER).look(&[hit(&folder, "treo.pdf")]);
        }
        _ => run_all(),
    }
}

/// Ghi mã tiến trình và tên file vào nhật ký, rồi làm theo tên file.
fn fake_read(path: &[u8], sink: Sink) -> io::Result<()> {
    let path = PathBuf::from(String::from_utf8(path.to_vec()).unwrap());
    let name = path.file_name().unwrap().to_str().unwrap();
    let mut log = std::fs::File::options().create(true).append(true).open(path.with_file_name("nhat-ky")).unwrap();
    log.write_all(format!("{} {name}\n", std::process::id()).as_bytes()).unwrap();
    let text = std::fs::read_to_string(&path)?;
    match name.split(['.', '-']).next().unwrap() {
        "treo" => std::thread::sleep(FOREVER),
        "sap" => std::process::abort(),
        "rac" => io::stdout().write_all(&[200; 64]).and_then(|()| io::stdout().flush())?,
        "quet" => return Err(io::ErrorKind::InvalidData.into()),
        "hong" => return Err(io::ErrorKind::PermissionDenied.into()),
        "dodang" => {
            _ = sink(&text);
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Cả file lâu hơn hạn, nhưng lúc nào cũng có thêm chữ.
        "cham" => {
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(250));
                if sink("chữ khác ").is_break() {
                    return Ok(());
                }
            }
        }
        _ => {}
    }
    for piece in text.split_inclusive(' ') {
        if sink(piece).is_break() {
            return Ok(());
        }
    }
    Ok(())
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("qcsearch-pdf-Tài liệu-{}-{n}", std::process::id()));
        _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }

    fn add(&self, name: &str, text: &str) -> FileHit {
        std::fs::write(self.0.join(name), text).unwrap();
        hit(&self.0, name)
    }

    /// `(mã tiến trình, tên file)` theo thứ tự được đọc.
    fn log(&self) -> Vec<(u32, String)> {
        let text = std::fs::read_to_string(self.0.join("nhat-ky")).unwrap_or_default();
        text.lines().map(|l| l.split_once(' ').unwrap()).map(|(p, n)| (p.parse().unwrap(), n.to_owned())).collect()
    }

    fn times(&self, name: &str) -> usize {
        self.log().iter().filter(|(_, n)| n == name).count()
    }

    fn wait_for(&self, name: &str) -> u32 {
        let clock = Instant::now();
        loop {
            if let Some((process, _)) = self.log().iter().find(|(_, n)| n == name) {
                return *process;
            }
            assert!(clock.elapsed() < Duration::from_secs(20), "{name} chưa được đọc");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hit(folder: &Path, name: &str) -> FileHit {
    FileHit { path: folder.join(name).to_str().unwrap().into(), is_dir: false, size: 1, mtime: 0 }
}

trait Look {
    fn look(&self, files: &[FileHit]) -> (Vec<String>, Progress);
    fn look_with(&self, files: &[FileHit], pictures: Extras) -> (Vec<String>, Progress);
}

impl Look for Pdfs {
    fn look(&self, files: &[FileHit]) -> (Vec<String>, Progress) {
        self.look_with(files, Extras::default())
    }

    fn look_with(&self, files: &[FileHit], pictures: Extras) -> (Vec<String>, Progress) {
        let all = Mutex::new(Vec::new());
        let ticket = CancelToken::default().begin();
        let report = |p| all.lock().unwrap().push(p);
        scan(files, &Needle::new("số lô 42").unwrap(), MAX_FOUND, &ticket, self, pictures, &report);
        let mut all: Vec<Progress> = all.into_inner().unwrap();
        let name = |f: &FileHit| Path::new(std::str::from_utf8(&f.path).unwrap()).file_name().unwrap().to_owned();
        let mut names: Vec<_> =
            all.iter().flat_map(|p| &p.found).map(|(f, _)| name(f).into_string().unwrap()).collect();
        names.sort();
        (names, all.pop().unwrap())
    }
}

fn fake() -> Pdfs {
    Pdfs::with_patience(std::env::current_exe().unwrap(), PATIENCE)
}

#[cfg(unix)]
fn is_running(process: u32) -> bool {
    // Tiến trình đã chết mà chưa ai nhận thì vẫn còn thư mục này.
    let state = std::fs::read_to_string(format!("/proc/{process}/stat")).unwrap_or_default();
    state.rsplit(") ").next().is_some_and(|s| !s.is_empty() && !s.starts_with('Z'))
}

#[cfg(windows)]
fn is_running(process: u32) -> bool {
    let list = std::process::Command::new("tasklist").args(["/nh", "/fi", &format!("pid eq {process}")]).output();
    String::from_utf8_lossy(&list.unwrap().stdout).contains(&process.to_string())
}

fn wait_gone(process: u32) {
    let clock = Instant::now();
    while is_running(process) {
        assert!(clock.elapsed() < Duration::from_secs(5), "tiến trình phụ {process} còn sót lại");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn good_files_share_one_process_per_thread() {
    let f = Folder::new();
    let files: Vec<_> = (0..40).map(|i| f.add(&format!("tot-{i}.pdf"), "Phiếu xuất, số lô 42")).collect();
    let (names, last) = fake().look(&files);
    assert_eq!((names.len(), last.checked, last.skipped.unreadable), (40, 40, 0));
    let mut processes: Vec<_> = f.log().into_iter().map(|(p, _)| p).collect();
    assert_eq!(processes.len(), 40);
    processes.sort_unstable();
    processes.dedup();
    assert!(processes.len() <= 2, "{processes:?}");
    processes.into_iter().for_each(wait_gone);
}

fn long_text_arrives_whole() {
    let f = Folder::new();
    let filler = "chữ khác ".repeat(40_000);
    let files = [
        f.add("cuoi.pdf", &format!("{filler}số lô 42")),
        f.add("dau.pdf", &format!("số lô 42 {filler}")),
        f.add("khong.pdf", &filler),
        f.add("sau.pdf", "số lô 42"),
    ];
    let (names, last) = fake().look(&files);
    assert_eq!(names, ["cuoi.pdf", "dau.pdf", "sau.pdf"]);
    assert_eq!((last.checked, last.skipped.unreadable), (4, 0));
}

fn broken_files_are_skipped_and_not_tried_again() {
    let f = Folder::new();
    let files = [
        f.add("treo.pdf", ""),
        f.add("sap.pdf", ""),
        f.add("rac.pdf", ""),
        f.add("hong.pdf", ""),
        f.add("treo-2.pdf", ""),
        f.add("tot-1.pdf", "số lô 42"),
        f.add("tot-2.pdf", "số lô 42"),
        f.add("ghi-chu.txt", "số lô 42"),
    ];
    let pdfs = fake();
    let clock = Instant::now();
    let (names, last) = pdfs.look(&files);
    assert_eq!(names, ["ghi-chu.txt", "tot-1.pdf", "tot-2.pdf"]);
    assert_eq!((last.checked, last.skipped.unreadable, last.done), (8, 5, true));
    assert!(clock.elapsed() < 2 * PATIENCE + Duration::from_secs(5), "{:?}", clock.elapsed());
    f.log().into_iter().for_each(|(p, _)| wait_gone(p));

    // Lượt sau bỏ qua ngay các file đó, nhưng vẫn báo là không đọc được.
    let clock = Instant::now();
    let (names, last) = pdfs.look(&files);
    assert_eq!((names.len(), last.skipped.unreadable), (3, 5));
    assert!(clock.elapsed() < PATIENCE, "{:?}", clock.elapsed());
    assert_eq!(["treo.pdf", "sap.pdf", "rac.pdf", "treo-2.pdf"].map(|n| f.times(n)), [1; 4]);
    // File sửa xong thì được thử lại.
    f.add("sap.pdf", "đã sửa");
    pdfs.look(&files);
    assert_eq!((f.times("sap.pdf"), f.times("rac.pdf")), (2, 1));
}

fn slow_files_are_not_taken_for_stuck_ones() {
    let f = Folder::new();
    let clock = Instant::now();
    let (names, _) = fake().look(&[f.add("cham.pdf", "số lô 42")]);
    assert_eq!(names, ["cham.pdf"]);
    assert!(clock.elapsed() > PATIENCE);
}

/// Chỉ PDF đọc được mà không có chữ mới là bản quét.
fn only_empty_files_are_recognised() {
    struct Fake;
    impl Recognise for Fake {
        fn read(&mut self, _: &[u8], _: u32, _: &mut Partial, _: &mut dyn FnMut() -> bool) -> Result<Known, Stop> {
            Ok(Known::Text("số lô 42".into()))
        }
    }
    let f = Folder::new();
    let files = [
        f.add("quet.pdf", ""),
        f.add("hong.pdf", ""),
        f.add("sap.pdf", ""),
        f.add("treo.pdf", ""),
        f.add("dodang.pdf", "khác"),
        f.add("dodang-2.pdf", "có số lô 42"),
    ];
    let texts = Texts::new(f.0.join("chu.dat"));
    let pictures = Extras { texts: Some(&texts), helper: Some(Box::new(Fake)), ..Extras::default() };
    let (names, last) = fake().look_with(&files, pictures);
    assert_eq!(names, ["dodang-2.pdf", "quet.pdf"]);
    assert_eq!((last.checked, last.skipped.unreadable), (6, 4));
}

fn a_cancelled_search_stops_the_process_at_once() {
    let f = Folder::new();
    let files = [f.add("treo.pdf", ""), f.add("treo-2.pdf", "")];
    let (token, needle) = (CancelToken::default(), Needle::new("abc").unwrap());
    let ticket = token.begin();
    let pdfs = Pdfs::with_patience(std::env::current_exe().unwrap(), FOREVER);
    std::thread::scope(|s| {
        let search =
            s.spawn(|| scan(&files, &needle, MAX_FOUND, &ticket, &pdfs, Extras::default(), &|_| panic!("đã hủy")));
        let processes = [f.wait_for("treo.pdf"), f.wait_for("treo-2.pdf")];
        let clock = Instant::now();
        token.begin();
        search.join().unwrap();
        assert!(clock.elapsed() < Duration::from_secs(2), "{:?}", clock.elapsed());
        processes.into_iter().for_each(wait_gone);
    });
    // Bị hủy không có nghĩa là file hỏng.
    std::fs::remove_file(f.0.join("nhat-ky")).unwrap();
    let ticket = token.begin();
    std::thread::scope(|s| {
        s.spawn(|| scan(&files, &needle, MAX_FOUND, &ticket, &pdfs, Extras::default(), &|_| panic!("đã hủy")));
        f.wait_for("treo.pdf");
        token.begin();
    });
}

fn a_missing_program_does_not_stop_the_search() {
    let f = Folder::new();
    let files = [f.add("a.pdf", ""), f.add("b.pdf", ""), f.add("c.txt", "số lô 42")];
    let (names, last) = Pdfs::new(f.0.join("khong-co.exe")).look(&files);
    assert_eq!(names, ["c.txt"]);
    assert_eq!((last.checked, last.skipped.unreadable), (3, 2));
}

/// Trên Linux không có cơ chế này; bản Linux chỉ để thử.
#[cfg(windows)]
fn a_stuck_process_dies_with_its_parent() {
    let f = Folder::new();
    f.add("treo.pdf", "");
    let program = std::env::current_exe().unwrap();
    let mut parent = std::process::Command::new(program).arg("--parent").arg(&f.0).spawn().unwrap();
    let process = f.wait_for("treo.pdf");
    assert!(is_running(process));
    parent.kill().unwrap();
    parent.wait().unwrap();
    wait_gone(process);
}

fn run_all() {
    let tests: &[(&str, fn())] = &[
        ("good_files_share_one_process_per_thread", good_files_share_one_process_per_thread),
        ("long_text_arrives_whole", long_text_arrives_whole),
        ("broken_files_are_skipped_and_not_tried_again", broken_files_are_skipped_and_not_tried_again),
        ("slow_files_are_not_taken_for_stuck_ones", slow_files_are_not_taken_for_stuck_ones),
        ("only_empty_files_are_recognised", only_empty_files_are_recognised),
        ("a_cancelled_search_stops_the_process_at_once", a_cancelled_search_stops_the_process_at_once),
        ("a_missing_program_does_not_stop_the_search", a_missing_program_does_not_stop_the_search),
        #[cfg(windows)]
        ("a_stuck_process_dies_with_its_parent", a_stuck_process_dies_with_its_parent),
    ];
    for (name, test) in tests {
        let clock = Instant::now();
        test();
        println!("đạt: {name} ({} ms)", clock.elapsed().as_millis());
    }
}
