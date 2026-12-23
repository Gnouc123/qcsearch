//! Chỉ mục của mọi ổ và việc tìm trên tất cả các ổ.

use std::cmp::Reverse;
use std::sync::{Arc, Mutex, MutexGuard};

use qc_core::engine::{Request, SearchEngine, Ticket};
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

    /// `None` nếu truy vấn bị hủy giữa chừng.
    pub fn search(&self, query: &Query, limit: usize, ticket: &Ticket) -> Option<Found> {
        let mut found = Vec::new();
        let mut total = 0;
        for index in self.drives.iter().filter_map(Drive::index) {
            let mut volume = locked(&index);
            let r = volume.engine.search(&Request { ticket: Some(ticket), ..Request::new(query, limit) })?;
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
