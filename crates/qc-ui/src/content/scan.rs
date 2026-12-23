//! Đọc lần lượt nhiều file để tìm chữ.

use std::fs::{File, Metadata};
use std::io;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use qc_core::engine::Ticket;
use qc_core::protocol::FileHit;

use super::Sink;
use super::needle::{Needle, Seeker, Snippet};
use super::office::{self, Office};
use super::text::read_text;
use crate::icon::extension;

/// File lớn hơn mức này không được đọc.
pub const MAX_SIZE: u64 = 50 << 20;
/// Thấy đủ chừng này file thì dừng.
pub const MAX_FOUND: usize = 200;
const THREADS: usize = 2;
/// Khi chưa thấy gì, báo tiến độ thưa như thế này.
const PACE: Duration = Duration::from_millis(100);

/// Số file bị bỏ qua, theo lý do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skipped {
    pub big: usize,
    /// Chỉ có trên OneDrive; đọc sẽ làm máy tải về.
    pub cloud: usize,
    /// Hỏng, có mật khẩu, không được phép mở, không phải chữ, hoặc máy không đọc được PDF.
    pub unreadable: usize,
}

#[derive(Debug, Clone)]
pub struct Progress {
    /// File khớp mới thấy từ lần báo trước.
    pub found: Vec<(FileHit, Snippet)>,
    /// Số file đã xét từ đầu, kể cả file bị bỏ qua.
    pub checked: usize,
    pub skipped: Skipped,
    pub done: bool,
}

struct Tally {
    checked: usize,
    skipped: Skipped,
    found: usize,
    told: Instant,
}

/// Chạy cho đến khi hết file, đủ `most` kết quả, hoặc bị hủy. Bị hủy thì không báo gì thêm.
/// `report` luôn được gọi lần lượt, không bao giờ cùng lúc.
pub fn scan(files: &[FileHit], needle: &Needle, most: usize, ticket: &Ticket, report: &(dyn Fn(Progress) + Sync)) {
    let next = AtomicUsize::new(0);
    let tally = Mutex::new(Tally { checked: 0, skipped: Skipped::default(), found: 0, told: Instant::now() });
    let locked = || tally.lock().unwrap_or_else(|e| e.into_inner());
    let work = || {
        let _quiet = Quiet::start();
        while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            let outcome = look_in(file, needle, ticket);
            let mut t = locked();
            if ticket.is_cancelled() || t.found >= most {
                return;
            }
            t.checked += 1;
            let mut found = Vec::new();
            match outcome {
                Outcome::Found(s) => found.push((file.clone(), s)),
                Outcome::Missing => {}
                Outcome::Big => t.skipped.big += 1,
                Outcome::Cloud => t.skipped.cloud += 1,
                Outcome::Unreadable => t.skipped.unreadable += 1,
            }
            t.found += found.len();
            if !found.is_empty() || t.told.elapsed() >= PACE {
                t.told = Instant::now();
                report(Progress { found, checked: t.checked, skipped: t.skipped, done: false });
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(work);
        }
    });
    let t = locked();
    if !ticket.is_cancelled() {
        report(Progress { found: Vec::new(), checked: t.checked, skipped: t.skipped, done: true });
    }
}

enum Outcome {
    Found(Snippet),
    Missing,
    Big,
    Cloud,
    Unreadable,
}

fn look_in(file: &FileHit, needle: &Needle, ticket: &Ticket) -> Outcome {
    let path = native_path(&file.path);
    // Hỏi lại dung lượng vì chỉ mục có thể chậm hơn thực tế.
    match std::fs::symlink_metadata(&path) {
        Err(_) => return Outcome::Unreadable,
        Ok(m) if is_cloud_only(&m) => return Outcome::Cloud,
        Ok(m) if m.len() > MAX_SIZE => return Outcome::Big,
        Ok(_) => {}
    }
    let mut seeker = Seeker::new(needle);
    let read = read_words(&path, &extension(&file.path), &mut |text| {
        if ticket.is_cancelled() { ControlFlow::Break(()) } else { seeker.feed(text) }
    });
    // File hỏng giữa chừng vẫn có thể đã cho thấy chữ cần tìm.
    match (seeker.finish(), read) {
        (Some(s), _) => Outcome::Found(s),
        (None, Ok(())) => Outcome::Missing,
        (None, Err(e)) if e.kind() == io::ErrorKind::FileTooLarge => Outcome::Big,
        (None, Err(_)) => Outcome::Unreadable,
    }
}

fn read_words(path: &PathBuf, extension: &str, sink: Sink) -> io::Result<()> {
    let kind = match extension {
        "docx" | "docm" => Office::Word,
        "xlsx" | "xlsm" => Office::Excel,
        "pptx" | "pptm" => Office::PowerPoint,
        #[cfg(windows)]
        "pdf" => return super::pdf::read(path, sink),
        #[cfg(not(windows))]
        "pdf" => return Err(io::ErrorKind::Unsupported.into()),
        _ => return read_text(&mut File::open(path)?, sink),
    };
    office::read(File::open(path)?, kind, sink)
}

#[cfg(windows)]
fn native_path(path: &[u8]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(&qc_core::text::wtf8_to_utf16(path)).into()
}

#[cfg(not(windows))]
fn native_path(path: &[u8]) -> PathBuf {
    String::from_utf8_lossy(path).into_owned().into()
}

#[cfg(windows)]
fn is_cloud_only(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    };
    let away = FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN;
    m.file_attributes() & away != 0
}

#[cfg(not(windows))]
fn is_cloud_only(_: &Metadata) -> bool {
    false
}

/// Nhường CPU và ổ đĩa cho mọi việc khác trong lúc còn sống.
#[cfg(windows)]
use super::pdf::Quiet;

#[cfg(not(windows))]
struct Quiet;

#[cfg(not(windows))]
impl Quiet {
    fn start() -> Self {
        Self
    }
}
