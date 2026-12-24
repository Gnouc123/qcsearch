//! Chỉ mục của mọi ổ và việc tìm trên tất cả các ổ.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use qc_core::engine::{Request, SearchEngine, Ticket};
use qc_core::index::EntryId;
use qc_core::protocol::{Answer, DriveState, DriveStatus, FileHit, Response, Scope};
use qc_core::query::{Atom, PathFilter, Query, Test};
use qc_core::similar;
use qc_ntfs::live::VolumeIndex;

pub(crate) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Shown {
    state: DriveState,
    problem: String,
    index: Option<Arc<Mutex<VolumeIndex>>>,
}

pub struct Drive {
    pub letter: char,
    shown: Mutex<Shown>,
    on: AtomicBool,
    /// Đánh thức luồng của ổ này.
    wake: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Drive {
    pub fn new(letter: char) -> Self {
        let shown = Shown { state: DriveState::Scanning, problem: String::new(), index: None };
        Self { letter, shown: Mutex::new(shown), on: AtomicBool::new(true), wake: Mutex::default() }
    }

    /// Có lập chỉ mục ổ này không.
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    /// Gọi `f` mỗi khi ổ được bật hoặc tắt.
    pub fn on_switch(&self, f: impl Fn() + Send + Sync + 'static) {
        *locked(&self.wake) = Some(Box::new(f));
    }

    fn switch(&self, on: bool) {
        {
            // Đổi trong lúc giữ khóa, để một lượt quét vừa xong không đưa chỉ mục của ổ đã tắt vào dùng.
            let mut s = locked(&self.shown);
            if self.on.swap(on, Ordering::Relaxed) == on {
                return;
            }
            let state = if on { DriveState::Scanning } else { DriveState::Off };
            *s = Shown { state, problem: String::new(), index: None };
        }
        if let Some(f) = &*locked(&self.wake) {
            f();
        }
    }

    /// Đưa chỉ mục vào sử dụng, thay chỉ mục cũ nếu có.
    pub fn publish(&self, index: Arc<Mutex<VolumeIndex>>) {
        let mut s = locked(&self.shown);
        if self.is_on() {
            *s = Shown { state: DriveState::Ready, problem: String::new(), index: Some(index) };
        }
    }

    /// Bắt đầu quét. Chỉ mục cũ vẫn được dùng để tìm.
    pub fn scanning(&self) {
        let mut s = locked(&self.shown);
        if self.is_on() {
            s.state = if s.index.is_some() { DriveState::Updating } else { DriveState::Scanning };
        }
    }

    pub fn failed(&self, problem: String) {
        let mut s = locked(&self.shown);
        if self.is_on() {
            s.state = DriveState::Failed;
            s.problem = problem;
        }
    }

    pub fn index(&self) -> Option<Arc<Mutex<VolumeIndex>>> {
        locked(&self.shown).index.clone()
    }

    fn status(&self) -> DriveStatus {
        let s = locked(&self.shown);
        let (state, problem, index) = (s.state, s.problem.clone(), s.index.clone());
        // Không giữ khóa trạng thái trong lúc chờ một truy vấn đang chạy.
        drop(s);
        let entries = index.map_or(0, |i| locked(&i).index().len() as u32);
        DriveStatus { letter: self.letter, state, entries, problem }
    }
}

pub struct Found {
    pub total: u64,
    /// Có ổ chưa quét xong nên kết quả có thể thiếu hoặc cũ.
    pub updating: bool,
    pub hits: Vec<FileHit>,
}

/// Điểm cộng của các mục hay mở trên một chỉ mục.
struct Boosts {
    /// Không giữ chỉ mục cũ trong RAM khi ổ đã được quét lại.
    index: Weak<Mutex<VolumeIndex>>,
    /// Tăng dần theo mã.
    list: Vec<(EntryId, u16)>,
}

/// Các mục hay mở của một người dùng, đã tìm ra chỗ trong chỉ mục.
#[derive(Default)]
pub struct Usage(Vec<Boosts>);

impl Usage {
    fn of(&self, index: &Arc<Mutex<VolumeIndex>>) -> &[(EntryId, u16)] {
        let same = |b: &&Boosts| std::ptr::eq(b.index.as_ptr(), Arc::as_ptr(index));
        self.0.iter().find(same).map_or(&[], |b| &b.list)
    }
}

pub struct Catalog {
    pub drives: Vec<Drive>,
    scope: Mutex<Scope>,
    /// Nơi ghi phạm vi; `None` thì chỉ nhớ trong RAM.
    file: Option<PathBuf>,
}

impl Catalog {
    pub fn new(letters: impl IntoIterator<Item = char>) -> Self {
        let drives = letters.into_iter().map(Drive::new).collect();
        Self { drives, scope: Mutex::default(), file: None }
    }

    /// Dùng phạm vi đã ghi trong `file`. File không có hoặc hỏng thì lập chỉ mục mọi ổ.
    pub fn with_scope(letters: impl IntoIterator<Item = char>, file: PathBuf) -> Self {
        let mut c = Self::new(letters);
        c.apply(read_scope(&file).unwrap_or_default());
        c.file = Some(file);
        c
    }

    pub fn scope(&self) -> Scope {
        locked(&self.scope).clone()
    }

    fn apply(&self, new: Scope) {
        for d in &self.drives {
            d.switch(!new.off.contains(&d.letter));
        }
        *locked(&self.scope) = new;
    }

    /// Áp dụng ngay. Lỗi nghĩa là không ghi lại được cho lần khởi động sau.
    pub fn set_scope(&self, new: Scope) -> std::io::Result<()> {
        self.apply(new.clone());
        let Some(file) = &self.file else { return Ok(()) };
        // Dùng luôn cách viết của giao thức: đã có phiên bản và kiểm tra độ dài.
        let data = Response { id: 0, body: Answer::Scope { scope: new, problem: String::new() } }.encode();
        let temp = file.with_extension("tmp");
        std::fs::write(&temp, data)?;
        std::fs::rename(temp, file)
    }

    pub fn status(&self) -> Vec<DriveStatus> {
        self.drives.iter().map(Drive::status).collect()
    }

    /// Đường dẫn không còn trên ổ nào thì bỏ qua.
    pub fn locate(&self, list: &[(Vec<u8>, u16)]) -> Usage {
        let paths: Vec<&[u8]> = list.iter().map(|(p, _)| p.as_slice()).collect();
        if paths.is_empty() {
            return Usage::default();
        }
        let boosts = self.drives.iter().filter_map(Drive::index).map(|index| {
            let ids = locked(&index).index().locate(&paths);
            let mut found: Vec<_> = ids.into_iter().zip(list).filter_map(|(id, (_, b))| Some((id?, *b))).collect();
            found.sort_unstable();
            found.dedup_by_key(|(id, _)| *id);
            Boosts { index: Arc::downgrade(&index), list: found }
        });
        Usage(boosts.collect())
    }

    fn excluded(&self) -> Vec<PathFilter> {
        locked(&self.scope).excluded.iter().filter_map(|e| PathFilter::new(e)).filter(|f| f.absolute).collect()
    }

    /// Các cách sửa câu tìm không có kết quả, tốt nhất trước. `None` nếu bị hủy giữa chừng.
    pub fn similar(&self, query: &Query, ticket: &Ticket) -> Option<Vec<Vec<(String, String)>>> {
        let mut found = Vec::new();
        let excluded = self.excluded();
        for drive in &self.drives {
            let Some(index) = drive.index() else { continue };
            let narrowed = without(query, &excluded, drive.letter);
            found.extend(locked(&index).engine.similar(narrowed.as_ref().unwrap_or(query), Some(ticket))?);
        }
        Some(similar::best(found).into_iter().map(|n| n.words).collect())
    }

    /// `None` nếu truy vấn bị hủy giữa chừng.
    pub fn search(&self, query: &Query, limit: usize, usage: &Usage, ticket: &Ticket) -> Option<Found> {
        let mut found = Vec::new();
        let mut total = 0;
        let excluded = self.excluded();
        for drive in &self.drives {
            let Some(index) = drive.index() else { continue };
            let narrowed = without(query, &excluded, drive.letter);
            let query = narrowed.as_ref().unwrap_or(query);
            let mut volume = locked(&index);
            let r = volume.engine.search(&Request {
                boosts: usage.of(&index),
                ticket: Some(ticket),
                ..Request::new(query, limit)
            })?;
            total += r.total as u64;
            found.extend(r.hits.iter().filter_map(|h| Some((h.score, volume.engine.info(h.id)?))));
        }
        // Kết quả của mỗi ổ đã đúng thứ tự; sắp xếp ổn định giữ nguyên thứ tự đó khi bằng điểm.
        found.sort_by_key(|(score, i)| Reverse((*score, i.mtime)));
        found.truncate(limit);
        let hits =
            found.into_iter().map(|(_, i)| FileHit { path: i.path, is_dir: i.is_dir, size: i.size, mtime: i.mtime });
        let updating =
            self.drives.iter().any(|d| !matches!(locked(&d.shown).state, DriveState::Ready | DriveState::Off));
        Some(Found { total, updating, hits: hits.collect() })
    }
}

fn read_scope(file: &Path) -> Option<Scope> {
    match Response::decode(std::fs::read(file).ok()?.get(4..)?).ok()?.body {
        Answer::Scope { scope, .. } => Some(scope),
        _ => None,
    }
}

/// `query` bỏ đi các thư mục loại trừ nằm trên ổ `letter`; `None` nếu không có thư mục nào.
fn without(query: &Query, excluded: &[PathFilter], letter: char) -> Option<Query> {
    let here = |f: &&PathFilter| f.parts[0].starts_with(letter.to_ascii_lowercase());
    let atoms: Vec<Atom> =
        excluded.iter().filter(here).map(|f| Atom { negated: true, test: Test::Path(f.clone()) }).collect();
    (!atoms.is_empty()).then(|| {
        let mut query = query.clone();
        query.alternatives.iter_mut().for_each(|side| side.extend_from_slice(&atoms));
        query
    })
}
