//! Chạy truy vấn trên chỉ mục.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::index::{EntryId, Index};
use crate::matcher::{DirSet, Plan, dirs_in_path};
use crate::names::{GROUP, keep};
use crate::query::{Atom, PathFilter, Query, Test};
use crate::similar::{Near, Search as SimilarSearch};

/// Số mục trong một phần việc. Giữa hai phần có kiểm tra lệnh hủy.
const BLOCK: usize = 8192;
/// Dưới mức này, tạo thêm luồng tốn hơn là lợi.
const PARALLEL_FROM: usize = 40_000;
/// Chỉ nhớ tập kết quả khi không quá lớn, để không tốn RAM.
const MAX_REMEMBERED: usize = 200_000;

/// Số thứ tự của truy vấn mới nhất. Có truy vấn mới thì truy vấn cũ tự dừng.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicU64>);

pub struct Ticket {
    number: u64,
    latest: Arc<AtomicU64>,
}

impl CancelToken {
    pub fn begin(&self) -> Ticket {
        Ticket { number: self.0.fetch_add(1, Ordering::Relaxed) + 1, latest: Arc::clone(&self.0) }
    }
}

impl Ticket {
    pub fn is_cancelled(&self) -> bool {
        self.latest.load(Ordering::Relaxed) != self.number
    }
}

pub struct Request<'a> {
    pub query: &'a Query,
    pub limit: usize,
    /// Điểm cộng cho mục hay mở, xếp theo mã tăng dần. Xem [`crate::rank::usage_boost`].
    pub boosts: &'a [(EntryId, u16)],
    pub ticket: Option<&'a Ticket>,
}

impl<'a> Request<'a> {
    pub fn new(query: &'a Query, limit: usize) -> Self {
        Self { query, limit, boosts: &[], ticket: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub id: EntryId,
    pub score: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Results {
    /// Tốt nhất trước.
    pub hits: Vec<Hit>,
    /// Tổng số mục khớp, kể cả phần không trả về.
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    /// WTF-8, xem [`crate::text::wtf8_to_utf16`].
    pub path: Vec<u8>,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u32,
}

/// Bộ máy tìm tên file. Tách thành trait để có thể thay bằng Everything (SPEC mục 1).
pub trait SearchEngine {
    /// `None` nếu truy vấn bị hủy giữa chừng.
    fn search(&mut self, request: &Request) -> Option<Results>;
    /// `None` nếu mục không còn hoặc không dựng được đường dẫn.
    fn info(&self, id: EntryId) -> Option<FileInfo>;
    /// Các chữ gần giống với chữ đã gõ, và chắc chắn có mục khớp nếu thay vào. Gọi khi `query` không có kết quả.
    /// `None` nếu bị hủy giữa chừng.
    fn similar(&mut self, query: &Query, ticket: Option<&Ticket>) -> Option<Vec<Near>>;
}

struct Remembered {
    alternative: Vec<Atom>,
    /// Tăng dần.
    ids: Vec<EntryId>,
}

pub struct LocalEngine {
    index: Index,
    threads: usize,
    last: Option<Remembered>,
    path_sets: Vec<(PathFilter, Arc<DirSet>)>,
}

impl LocalEngine {
    pub fn new(index: Index) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        Self::with_threads(index, cores - 1)
    }

    pub fn with_threads(index: Index, threads: usize) -> Self {
        Self { index, threads: threads.max(1), last: None, path_sets: Vec::new() }
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Lấy quyền sửa chỉ mục. Mọi kết quả đã nhớ bị bỏ.
    pub fn index_mut(&mut self) -> &mut Index {
        self.last = None;
        self.path_sets.clear();
        &mut self.index
    }

    /// Tập thư mục cho mọi bộ lọc `path:` trong truy vấn, dùng lại của lần gõ trước.
    fn prepare_paths(&mut self, query: &Query) -> Vec<Arc<DirSet>> {
        let mut old = std::mem::take(&mut self.path_sets);
        let mut out = Vec::new();
        for atom in query.alternatives.iter().flatten() {
            let Test::Path(filter) = &atom.test else { continue };
            let known = self.path_sets.iter().chain(&old).find(|(f, _)| f == filter).map(|(_, s)| Arc::clone(s));
            old.retain(|(f, _)| f != filter);
            let set = known.unwrap_or_else(|| Arc::new(dirs_in_path(&self.index, filter)));
            if !self.path_sets.iter().any(|(f, _)| f == filter) {
                self.path_sets.push((filter.clone(), Arc::clone(&set)));
            }
            out.push(set);
        }
        out
    }
}

impl SearchEngine for LocalEngine {
    fn search(&mut self, request: &Request) -> Option<Results> {
        self.index.refresh();
        let paths = self.prepare_paths(request.query);
        let mut paths = paths.iter().map(Arc::as_ref);
        let plans: Vec<Plan> = request.query.alternatives.iter().map(|alt| Plan::new(alt, &mut paths)).collect();
        if plans.is_empty() {
            return Some(Results { hits: Vec::new(), total: 0 });
        }

        let only = match request.query.alternatives.as_slice() {
            [one] => Some(one),
            _ => None,
        };
        let last = self.last.take();
        let narrowed = last.as_ref().filter(|l| only.is_some_and(|new| narrows(&l.alternative, new)));
        let job = Job {
            index: &self.index,
            plans: &plans,
            request,
            from: narrowed.map(|l| l.ids.as_slice()),
            remember: only.is_some(),
            remembered: AtomicUsize::new(0),
            next: AtomicUsize::new(0),
        };
        let mut parts = job.run(self.threads);
        if request.ticket.is_some_and(Ticket::is_cancelled) {
            self.last = last;
            return None;
        }

        let total = parts.iter().map(|p| p.total).sum();
        let mut top = Top::new(request.limit);
        for key in parts.iter_mut().flat_map(|p| p.top.heap.drain()) {
            top.push(key.0);
        }
        if let Some(alt) = only.filter(|_| total <= MAX_REMEMBERED) {
            let mut blocks: Vec<_> = parts.into_iter().flat_map(|p| p.blocks).collect();
            blocks.sort_unstable_by_key(|(unit, _)| *unit);
            let mut ids = Vec::with_capacity(total);
            ids.extend(blocks.into_iter().flat_map(|(_, ids)| ids));
            self.last = Some(Remembered { alternative: alt.clone(), ids });
        }
        Some(Results { hits: top.into_hits(), total })
    }

    fn info(&self, id: EntryId) -> Option<FileInfo> {
        Some(FileInfo {
            path: self.index.path(id)?,
            is_dir: self.index.is_dir(id),
            size: self.index.size(id),
            mtime: self.index.mtime(id),
        })
    }

    fn similar(&mut self, query: &Query, ticket: Option<&Ticket>) -> Option<Vec<Near>> {
        let [side] = query.alternatives.as_slice() else { return Some(Vec::new()) };
        self.index.refresh();
        let is_word = |a: &&Atom| !a.negated && matches!(a.test, Test::Text(_));
        let filters: Vec<Atom> = side.iter().filter(|a| !is_word(a)).cloned().collect();
        let filters = Query { alternatives: vec![filters], content: None };
        let paths = self.prepare_paths(&filters);
        let plan = Plan::new(&filters.alternatives[0], &mut paths.iter().map(Arc::as_ref));
        let words = side.iter().filter_map(|a| match &a.test {
            Test::Text(t) if !a.negated => Some(t),
            _ => None,
        });
        let Some(search) = SimilarSearch::new(&self.index, words, plan) else { return Some(Vec::new()) };
        search.run(self.threads, ticket)
    }
}

/// Mọi mục khớp `new` có chắc chắn đã khớp `old` không.
fn narrows(old: &[Atom], new: &[Atom]) -> bool {
    old.iter().all(|o| {
        new.iter().any(|n| match (&o.test, &n.test) {
            (Test::Text(a), Test::Text(b)) if !o.negated && !n.negated => b.fold.contains(&a.fold),
            _ => o == n,
        })
    })
}

/// Thứ tự kết quả: điểm cao, rồi mới sửa, rồi mã nhỏ.
type Key = (i32, u32, Reverse<EntryId>);

/// Giữ `limit` kết quả tốt nhất.
struct Top {
    limit: usize,
    heap: BinaryHeap<Reverse<Key>>,
}

impl Top {
    fn new(limit: usize) -> Self {
        Self { limit, heap: BinaryHeap::new() }
    }

    /// Điểm thấp nhất còn có thể lọt vào danh sách.
    fn floor(&self) -> Option<i32> {
        if self.limit == 0 {
            return Some(i32::MAX);
        }
        if self.heap.len() < self.limit { None } else { self.heap.peek().map(|k| k.0.0) }
    }

    fn push(&mut self, key: Key) {
        if self.heap.len() < self.limit {
            self.heap.push(Reverse(key));
        } else if let Some(mut worst) = self.heap.peek_mut()
            && key > worst.0
        {
            worst.0 = key;
        }
    }

    fn into_hits(self) -> Vec<Hit> {
        let keys = self.heap.into_sorted_vec();
        keys.into_iter().map(|Reverse((score, _, Reverse(id)))| Hit { id, score }).collect()
    }
}

/// Kết quả của một luồng.
struct Part {
    top: Top,
    total: usize,
    blocks: Vec<(usize, Vec<EntryId>)>,
}

struct Job<'a> {
    index: &'a Index,
    plans: &'a [Plan<'a>],
    request: &'a Request<'a>,
    /// Chỉ lọc trong các mục này; `None` là quét toàn bộ.
    from: Option<&'a [EntryId]>,
    remember: bool,
    remembered: AtomicUsize,
    next: AtomicUsize,
}

impl Job<'_> {
    fn run(&self, threads: usize) -> Vec<Part> {
        let work = self.from.map_or(self.index.capacity(), <[_]>::len);
        let threads = if work < PARALLEL_FROM { 1 } else { threads };
        std::thread::scope(|scope| {
            let others: Vec<_> = (1..threads).map(|_| scope.spawn(|| self.work(work))).collect();
            let mut parts = vec![self.work(work)];
            for t in others {
                match t.join() {
                    Ok(p) => parts.push(p),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
            parts
        })
    }

    fn work(&self, work: usize) -> Part {
        let mut part = Part { top: Top::new(self.request.limit), total: 0, blocks: Vec::new() };
        loop {
            let unit = self.next.fetch_add(1, Ordering::Relaxed);
            let start = unit * BLOCK;
            if start >= work || self.request.ticket.is_some_and(Ticket::is_cancelled) {
                return part;
            }
            let end = (start + BLOCK).min(work);
            let [plan] = self.plans else {
                part.total += self.several(self.plans, start..end, &mut part.top);
                continue;
            };
            let keep = self.remember && self.remembered.load(Ordering::Relaxed) <= MAX_REMEMBERED;
            let (count, ids) = self.single(plan, start..end, &mut part.top, keep);
            part.total += count;
            if keep {
                self.remembered.fetch_add(count, Ordering::Relaxed);
                part.blocks.push((unit, ids));
            }
        }
    }

    fn single(&self, plan: &Plan, range: Range<usize>, top: &mut Top, remember: bool) -> (usize, Vec<EntryId>) {
        let mut ids = Vec::new();
        let mut count = 0;
        let mut boosts = Boosts::new(self.request.boosts);
        self.visit(plan, range, |group| {
            count += group.len();
            if remember {
                ids.extend_from_slice(group);
            }
            // Điểm cộng có thể đưa cả tên không bắt đầu bằng chữ đã gõ vào danh sách.
            let group = if boosts.any_in(group) { group } else { plan.promising(self.index, top.floor(), group) };
            for &id in &*group {
                if let Some(score) = plan.score(self.index, id, boosts.of(id), top.floor()) {
                    top.push((score, self.index.mtime(id), Reverse(id)));
                }
            }
        });
        // Mục vừa đổi tên được xét sau cùng nên có thể sai thứ tự.
        if !ids.is_sorted() {
            ids.sort_unstable();
        }
        (count, ids)
    }

    /// Truy vấn có `|`: một mục khớp nhiều phương án chỉ tính một lần, lấy điểm cao nhất.
    fn several(&self, plans: &[Plan], range: Range<usize>, top: &mut Top) -> usize {
        let mut found = Vec::new();
        let mut boosts = Boosts::new(self.request.boosts);
        for plan in plans {
            self.visit(plan, range.clone(), |group| {
                for &id in &*group {
                    let score = plan.score(self.index, id, boosts.of(id), None).unwrap_or(i32::MIN);
                    found.push((id, Reverse(score)));
                }
            });
        }
        found.sort_unstable();
        found.dedup_by_key(|(id, _)| *id);
        for (id, Reverse(score)) in &found {
            top.push((*score, self.index.mtime(*id), Reverse(*id)));
        }
        found.len()
    }

    /// Đưa cho `found` mọi mục trong `range` khớp `plan`, từng nhóm nhỏ.
    fn visit(&self, plan: &Plan, range: Range<usize>, mut found: impl FnMut(&mut [EntryId])) {
        let ix = self.index;
        let mut group = [0; GROUP];
        if let Some(from) = self.from {
            for part in from[range].chunks(GROUP) {
                let group = &mut group[..part.len()];
                group.copy_from_slice(part);
                found(plan.filter(ix, group, false));
            }
            return;
        }
        let ids = range.start as u32..range.end as u32;
        if let Some(driver) = &plan.driver {
            ix.names().find_all(driver, plan.letters, range, |group| found(plan.filter(ix, group, true)));
        } else {
            for first in range.clone().step_by(GROUP) {
                let group = &mut group[..GROUP.min(range.end - first)];
                group.iter_mut().zip(first as u32..).for_each(|(slot, id)| *slot = id);
                found(plan.filter(ix, keep(group, |id| ix.in_main(id)), true));
            }
        }
        for (id, _) in ix.moved_in(ids) {
            found(plan.filter(ix, &mut [id], false));
        }
    }
}

/// Tra điểm cộng. Các mục được hỏi hầu như theo mã tăng dần nên chỉ việc đi tới.
struct Boosts<'a> {
    list: &'a [(EntryId, u16)],
    /// Mọi phần tử trước vị trí này có mã nhỏ hơn mã vừa hỏi.
    at: usize,
}

impl<'a> Boosts<'a> {
    fn new(list: &'a [(EntryId, u16)]) -> Self {
        Self { list, at: 0 }
    }

    /// Có mục nào từ mã đầu đến mã cuối của nhóm (xếp tăng dần) được cộng điểm không.
    fn any_in(&mut self, group: &[EntryId]) -> bool {
        let (Some(first), Some(last)) = (group.first(), group.last()) else { return false };
        self.of(*first);
        self.list.get(self.at).is_some_and(|(next, _)| next <= last)
    }

    fn of(&mut self, id: EntryId) -> u16 {
        if self.at > 0 && self.list[self.at - 1].0 >= id {
            self.at = 0;
        }
        while let Some((next, boost)) = self.list.get(self.at) {
            if *next >= id {
                return if *next == id { *boost } else { 0 };
            }
            self.at += 1;
        }
        0
    }
}
