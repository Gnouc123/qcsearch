//! Chỉ mục của mọi ổ và việc tìm trên tất cả các ổ.

use std::cmp::Reverse;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use qc_core::engine::{Request, SearchEngine, Ticket};
use qc_core::index::EntryId;
use qc_core::protocol::{DriveState, DriveStatus, FileHit};
use qc_core::query::Query;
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
}

impl Drive {
    pub fn new(letter: char) -> Self {
        let shown = Shown { state: DriveState::Scanning, problem: String::new(), index: None };
        Self { letter, shown: Mutex::new(shown) }
    }

    /// Đưa chỉ mục vào sử dụng, thay chỉ mục cũ nếu có.
    pub fn publish(&self, index: Arc<Mutex<VolumeIndex>>) {
        *locked(&self.shown) = Shown { state: DriveState::Ready, problem: String::new(), index: Some(index) };
    }

    /// Bắt đầu quét. Chỉ mục cũ vẫn được dùng để tìm.
    pub fn scanning(&self) {
        let mut s = locked(&self.shown);
        s.state = if s.index.is_some() { DriveState::Updating } else { DriveState::Scanning };
    }

    pub fn failed(&self, problem: String) {
        let mut s = locked(&self.shown);
        s.state = DriveState::Failed;
        s.problem = problem;
    }

    fn index(&self) -> Option<Arc<Mutex<VolumeIndex>>> {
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
}

impl Catalog {
    pub fn new(letters: impl IntoIterator<Item = char>) -> Self {
        Self { drives: letters.into_iter().map(Drive::new).collect() }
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

    /// `None` nếu truy vấn bị hủy giữa chừng.
    pub fn search(&self, query: &Query, limit: usize, usage: &Usage, ticket: &Ticket) -> Option<Found> {
        let mut found = Vec::new();
        let mut total = 0;
        for index in self.drives.iter().filter_map(Drive::index) {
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
        let updating = self.drives.iter().any(|d| locked(&d.shown).state != DriveState::Ready);
        Some(Found { total, updating, hits: hits.collect() })
    }
}
