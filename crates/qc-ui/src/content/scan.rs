//! Đọc lần lượt nhiều file để tìm chữ.

use std::fs::{File, Metadata};
use std::io;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use memchr::memmem::Finder;
use qc_core::engine::Ticket;
use qc_core::protocol::FileHit;
use qc_core::query::PICTURE_EXTENSIONS;

use super::Sink;
use super::needle::{Needle, Seeker, Snippet, Text, clean};
use super::office::{self, Office};
use super::pdf_helper::{Pdfs, Reader};
use super::program::Pace;
use super::recognise::{Partial, Recognise, Stop};
use super::store::{Document, End, MAX_TEXT, Store};
use super::text::read_text;
use super::texts::{Known, Stamp, Texts};
use crate::icon::extension;

/// File lớn hơn mức này không được đọc.
pub const MAX_SIZE: u64 = 50 << 20;
/// Thấy đủ chừng này file thì dừng.
pub const MAX_FOUND: usize = 200;
const THREADS: usize = 2;
/// Khi chưa thấy gì, báo tiến độ thưa như thế này.
const PACE: Duration = Duration::from_millis(100);
/// PDF có từ chừng này chữ thì chắc chắn không phải bản quét. Ít hơn thì chương trình nhận dạng tự quyết định
/// theo số trang.
const SURELY_TEXT: u32 = 3000;

/// Những thứ giúp tìm mà không có thì vẫn tìm được file thường.
#[derive(Default)]
pub struct Extras<'a> {
    /// Chữ của tài liệu đã đọc từ trước.
    pub store: Option<&'a Store>,
    /// Chữ đã nhận dạng từ ảnh và PDF quét. `None` khi người dùng tắt việc này.
    pub texts: Option<&'a Texts>,
    /// Để nhận dạng ngay những ảnh chưa có chữ. `None` thì bỏ qua chúng.
    pub helper: Option<Box<dyn Recognise>>,
}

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
    /// Đang nhận dạng các ảnh chưa đọc lần nào, chậm hơn đọc file nhiều.
    pub pictures: bool,
    pub done: bool,
}

struct Tally {
    checked: usize,
    skipped: Skipped,
    found: usize,
    told: Instant,
    /// Ảnh và PDF quét chưa nhận dạng: thứ tự trong danh sách và số chữ đã đọc được theo cách thường.
    later: Vec<(usize, u32)>,
}

impl Tally {
    /// Trả về file khớp, nếu có.
    fn add(&mut self, file: &FileHit, outcome: Outcome) -> Vec<(FileHit, Snippet)> {
        self.checked += 1;
        let mut found = Vec::new();
        match outcome {
            Outcome::Found(s) => found.push((file.clone(), s)),
            Outcome::Missing | Outcome::Later(_) => {}
            Outcome::Big => self.skipped.big += 1,
            Outcome::Cloud => self.skipped.cloud += 1,
            Outcome::Unreadable => self.skipped.unreadable += 1,
        }
        self.found += found.len();
        found
    }
}

/// Chạy cho đến khi hết file, đủ `most` kết quả, hoặc bị hủy. Bị hủy thì không báo gì thêm.
/// `report` luôn được gọi lần lượt, không bao giờ cùng lúc.
pub fn scan(
    files: &[FileHit],
    needle: &Needle,
    most: usize,
    ticket: &Ticket,
    pdfs: &Pdfs,
    mut extras: Extras,
    report: &(dyn Fn(Progress) + Sync),
) {
    let next = AtomicUsize::new(0);
    let empty = Tally { checked: 0, skipped: Skipped::default(), found: 0, told: Instant::now(), later: Vec::new() };
    let tally = Mutex::new(empty);
    let locked = || tally.lock().unwrap_or_else(|e| e.into_inner());
    let (store, texts, patient) = (extras.store, extras.texts, extras.helper.is_some());
    // File đã thấy chữ nên chưa đọc hết.
    let unfinished = Mutex::new(Vec::new());
    let tell = |i: usize, outcome: Outcome| {
        let mut t = locked();
        if ticket.is_cancelled() || t.found >= most {
            return false;
        }
        if let (Outcome::Later(letters), true) = (&outcome, patient) {
            t.later.push((i, *letters));
            return true;
        }
        let found = t.add(&files[i], outcome);
        if !found.is_empty() || t.told.elapsed() >= PACE {
            t.told = Instant::now();
            report(Progress { found, checked: t.checked, skipped: t.skipped, pictures: false, done: false });
        }
        true
    };
    let work = || {
        let _quiet = Quiet::start();
        // Mỗi luồng một tiến trình phụ, chỉ chạy khi gặp PDF đầu tiên và tắt khi luồng xong việc.
        let mut reader = pdfs.reader(Pace::Waited);
        let mut look = Look { needle, finder: Finder::new(needle.folded()), ticket, store, texts, buf: Vec::new() };
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(file) = files.get(i) else { return };
            let (outcome, lesson) = look.look_in(file, &mut reader);
            let more = tell(i, outcome);
            // Báo kết quả trước rồi mới ghi vào kho. Lượt tìm vừa bị hủy cũng ghi, vì công đọc đã bỏ ra rồi.
            match (lesson, store) {
                (Lesson::Whole(stamp, document), Some(store)) => learn(store, &file.path, stamp, &document),
                (Lesson::Partial, _) => unfinished.lock().unwrap_or_else(|e| e.into_inner()).push(i),
                _ => {}
            }
            if !more {
                return;
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(work);
        }
    });
    if let Some(store) = store {
        store.flush();
    }
    let mut t = tally.into_inner().unwrap_or_else(|e| e.into_inner());
    if let (Some(texts), Some(helper)) = (texts, &mut extras.helper) {
        // File thường xong hết rồi mới tới phần chậm, theo thứ tự ban đầu.
        let mut later = std::mem::take(&mut t.later);
        later.sort_unstable();
        let mut works = true;
        for (i, letters) in later {
            if ticket.is_cancelled() || t.found >= most {
                break;
            }
            let (checked, skipped) = (t.checked, t.skipped);
            report(Progress { found: Vec::new(), checked, skipped, pictures: true, done: false });
            let file = &files[i];
            let known = works.then(|| recognise(file, letters, texts, helper.as_mut(), &mut || !ticket.is_cancelled()));
            let outcome = match known {
                Some(Ok(known)) => look_at(&known, letters, needle),
                Some(Err(Stop::Asked)) => break,
                Some(Err(Stop::Unavailable)) | None => {
                    works = false;
                    Outcome::Unreadable
                }
            };
            let found = t.add(file, outcome);
            if !found.is_empty() {
                report(Progress { found, checked: t.checked, skipped: t.skipped, pictures: true, done: false });
            }
        }
    }
    if !ticket.is_cancelled() {
        let (checked, skipped) = (t.checked, t.skipped);
        report(Progress { found: Vec::new(), checked, skipped, pictures: false, done: true });
    }
    if let Some(store) = store {
        // Người dùng đã có đủ kết quả; giờ mới đọc nốt các file khớp, để lần sau cũng có ngay.
        let _quiet = Quiet::start();
        let mut reader = pdfs.reader(Pace::Waited);
        for i in unfinished.into_inner().unwrap_or_else(|e| e.into_inner()) {
            if remember(&files[i].path, store, &mut reader, &mut || !ticket.is_cancelled()) == Remembered::Stopped {
                break;
            }
        }
        store.flush();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remembered {
    Yes,
    /// Không đọc được lúc này, quá dài, hoặc kho đã đầy.
    No,
    /// `go` bảo thôi.
    Stopped,
}

/// Đọc hết một file và ghi vào kho.
pub fn remember(path: &[u8], store: &Store, reader: &mut Reader, go: &mut dyn FnMut() -> bool) -> Remembered {
    let native = native_path(path);
    let Ok(meta) = std::fs::symlink_metadata(&native) else { return Remembered::No };
    let stamp = Stamp::of(&meta);
    if store.has(path, stamp) {
        return Remembered::Yes;
    }
    if is_cloud_only(&meta) || meta.len() > MAX_SIZE {
        return Remembered::No;
    }
    let extension = extension(path);
    let (mut text, mut letters, mut stopped) = (String::new(), 0, false);
    let mut asked = false;
    // `go` được hỏi cả giữa các đoạn chữ lẫn trong lúc chờ tiến trình đọc PDF.
    let go = std::cell::RefCell::new(go);
    let mut sink = |part: &str| {
        if extension == "pdf" {
            letters += count_letters(part);
        }
        clean(part, &mut text);
        asked = !(go.borrow_mut())();
        stopped = asked || text.len() > MAX_TEXT;
        if stopped { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    };
    let read = if extension == "pdf" {
        reader.read(path, stamp, &mut sink, &mut || (go.borrow_mut())())
    } else {
        read_words(&native, &extension, &mut sink)
    };
    if asked || read.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::Interrupted) {
        return Remembered::Stopped;
    }
    if let (false, Some(end)) = (stopped, End::of(&read)) {
        learn(store, path, stamp, &Document { end, letters, text: Text::new(text) });
    }
    if store.has(path, stamp) { Remembered::Yes } else { Remembered::No }
}

/// Ghi vào kho, trừ khi file đổi trong lúc đọc.
fn learn(store: &Store, path: &[u8], before: Stamp, document: &Document) {
    if std::fs::symlink_metadata(native_path(path)).is_ok_and(|m| Stamp::of(&m) == before) {
        store.put(path, before, document);
    }
}

/// Nhận dạng một file và ghi nhớ kết quả.
fn recognise(
    file: &FileHit,
    letters: u32,
    texts: &Texts,
    helper: &mut dyn Recognise,
    go: &mut dyn FnMut() -> bool,
) -> Result<Known, Stop> {
    read_picture(&file.path, letters, texts, helper, &mut Partial::default(), go)
}

/// Như trên, và làm tiếp được từ `partial` sau khi bị dừng.
pub fn read_picture(
    path: &[u8],
    letters: u32,
    texts: &Texts,
    helper: &mut dyn Recognise,
    partial: &mut Partial,
    go: &mut dyn FnMut() -> bool,
) -> Result<Known, Stop> {
    let native = native_path(path);
    // Không mở được lúc này (chương trình khác đang ghi, vừa bị xóa) không có nghĩa là file hỏng: đừng ghi nhớ.
    let stamp = |p: &PathBuf| File::open(p).and_then(|f| f.metadata()).map(|m| Stamp::of(&m));
    let Ok(before) = stamp(&native) else { return Ok(Known::Bad) };
    let known = helper.read(path, letters, partial, go)?;
    if stamp(&native).is_ok_and(|after| after == before) {
        texts.put(path, before, known.clone());
    }
    Ok(known)
}

/// Số chữ đọc được theo cách thường, nếu file này là ảnh hoặc PDF quét chưa được nhận dạng.
/// `go` trả về `false` thì thôi đọc PDF, và kết quả là `None`.
pub fn unread_picture(
    path: &[u8],
    texts: &Texts,
    store: Option<&Store>,
    reader: &mut Reader,
    go: &mut dyn FnMut() -> bool,
) -> Option<u32> {
    let native = native_path(path);
    let meta = std::fs::symlink_metadata(&native).ok()?;
    let stamp = Stamp::of(&meta);
    if is_cloud_only(&meta) || meta.len() > MAX_SIZE || texts.has(path, stamp) {
        return None;
    }
    let extension = extension(path);
    if extension != "pdf" {
        return PICTURE_EXTENSIONS.contains(&extension.as_str()).then_some(0);
    }
    let known = store.and_then(|s| s.letters(path, stamp));
    let mut letters = known.as_ref().map_or(0, |k| k.1);
    let mut count = |text: &str| {
        letters += count_letters(text);
        if letters >= SURELY_TEXT { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    };
    let read = match known {
        Some((end, _)) => end.result(),
        None => reader.read(path, stamp, &mut count, go),
    };
    if letters >= SURELY_TEXT {
        // Nhớ là không cần nhận dạng, để lần sau khỏi mở lại.
        texts.put(path, stamp, Known::Text(String::new()));
        return None;
    }
    maybe_scanned(&read).then_some(letters)
}

fn count_letters(text: &str) -> u32 {
    text.chars().filter(|c| c.is_alphanumeric()).count() as u32
}

/// Đọc được PDF, hoặc PDF không có chữ nào.
fn maybe_scanned(read: &io::Result<()>) -> bool {
    read.as_ref().err().is_none_or(|e| e.kind() == io::ErrorKind::InvalidData)
}

enum Outcome {
    Found(Snippet),
    Missing,
    Big,
    Cloud,
    Unreadable,
    /// Chưa nhận dạng; kèm số chữ đã đọc được theo cách thường.
    Later(u32),
}

/// Tìm trong chữ đã nhận dạng.
fn look_at(known: &Known, letters: u32, needle: &Needle) -> Outcome {
    let Known::Text(text) = known else {
        return if letters > 0 { Outcome::Missing } else { Outcome::Unreadable };
    };
    needle.look_in_picture(text).map_or(Outcome::Missing, Outcome::Found)
}

/// Điều học được để ghi vào kho.
enum Lesson {
    Nothing,
    Whole(Stamp, Document),
    /// Thấy chữ cần tìm khi chưa đọc hết file.
    Partial,
}

/// Một luồng tìm.
struct Look<'a> {
    needle: &'a Needle,
    finder: Finder<'a>,
    ticket: &'a Ticket,
    store: Option<&'a Store>,
    texts: Option<&'a Texts>,
    buf: Vec<u8>,
}

impl Look<'_> {
    fn look_in(&mut self, file: &FileHit, reader: &mut Reader) -> (Outcome, Lesson) {
        let path = native_path(&file.path);
        // Hỏi lại dung lượng vì chỉ mục có thể chậm hơn thực tế.
        let stamp = match std::fs::symlink_metadata(&path) {
            Err(_) => return (Outcome::Unreadable, Lesson::Nothing),
            Ok(m) if is_cloud_only(&m) => return (Outcome::Cloud, Lesson::Nothing),
            Ok(m) if m.len() > MAX_SIZE => return (Outcome::Big, Lesson::Nothing),
            Ok(m) => Stamp::of(&m),
        };
        let extension = extension(&file.path);
        if PICTURE_EXTENSIONS.contains(&extension.as_str()) {
            return (self.recognised(&file.path, stamp, 0), Lesson::Nothing);
        }
        let pdf = extension == "pdf";
        if let Some(saved) = self.store.and_then(|s| s.look(&file.path, stamp, &self.finder, &mut self.buf)) {
            let found = saved.text.and_then(|text| {
                let mut seeker = Seeker::new(self.needle);
                _ = seeker.feed(&text);
                seeker.finish()
            });
            let letters = pdf.then_some(saved.letters);
            return (self.judge(&file.path, stamp, found, &saved.end.result(), letters), Lesson::Nothing);
        }
        let mut seeker = Seeker::new(self.needle);
        if self.store.is_some() {
            seeker = seeker.keep(MAX_TEXT);
        }
        let (mut letters, mut stopped) = (0, false);
        let mut sink = |text: &str| {
            if pdf {
                letters += count_letters(text);
            }
            let next = if self.ticket.is_cancelled() { ControlFlow::Break(()) } else { seeker.feed(text) };
            stopped = next.is_break();
            next
        };
        let read = if pdf {
            reader.read(&file.path, stamp, &mut sink, &mut || !self.ticket.is_cancelled())
        } else {
            read_words(&path, &extension, &mut sink)
        };
        let (found, text) = seeker.finish_with_text();
        let lesson = match (End::of(&read), text) {
            _ if stopped && found.is_some() => Lesson::Partial,
            (Some(end), Some(text)) if !stopped => Lesson::Whole(stamp, Document { end, letters, text }),
            _ => Lesson::Nothing,
        };
        (self.judge(&file.path, stamp, found, &read, pdf.then_some(letters)), lesson)
    }

    /// `letters` là số chữ đọc được, chỉ có với PDF.
    fn judge(
        &self,
        path: &[u8],
        stamp: Stamp,
        found: Option<Snippet>,
        read: &io::Result<()>,
        letters: Option<u32>,
    ) -> Outcome {
        // File hỏng giữa chừng vẫn có thể đã cho thấy chữ cần tìm.
        match (found, read, letters) {
            (Some(s), ..) => Outcome::Found(s),
            (None, read, Some(n)) if self.texts.is_some() && n < SURELY_TEXT && maybe_scanned(read) => {
                self.recognised(path, stamp, n)
            }
            (None, Ok(()), _) => Outcome::Missing,
            (None, Err(e), _) if e.kind() == io::ErrorKind::FileTooLarge => Outcome::Big,
            (None, Err(_), _) => Outcome::Unreadable,
        }
    }

    fn recognised(&self, path: &[u8], stamp: Stamp, letters: u32) -> Outcome {
        match self.texts.map(|t| t.get(path, stamp)) {
            None => Outcome::Unreadable,
            Some(None) => Outcome::Later(letters),
            Some(Some(known)) => look_at(&known, letters, self.needle),
        }
    }
}

fn read_words(path: &PathBuf, extension: &str, sink: Sink) -> io::Result<()> {
    let kind = match extension {
        "docx" | "docm" => Office::Word,
        "xlsx" | "xlsm" => Office::Excel,
        "pptx" | "pptm" => Office::PowerPoint,
        _ => return read_text(&mut File::open(path)?, sink),
    };
    office::read(File::open(path)?, kind, sink)
}

#[cfg(windows)]
pub(super) fn native_path(path: &[u8]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(&qc_core::text::wtf8_to_utf16(path)).into()
}

#[cfg(not(windows))]
pub(super) fn native_path(path: &[u8]) -> PathBuf {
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
