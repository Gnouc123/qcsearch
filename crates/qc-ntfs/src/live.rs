//! Chỉ mục của một ổ đang chạy: dựng lần đầu, bám theo thay đổi, lưu và khôi phục.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};
use std::sync::{Mutex, MutexGuard};

use qc_core::engine::LocalEngine;
use qc_core::index::{EntryId, Index, NewEntry};
use qc_core::store::{Loader, Saver, corrupt};

use crate::disk::{Disk, Geometry, ReadAt};
use crate::file::{FileSource, FileState, ROOT, is_internal, load};
use crate::map::FileMap;
use crate::record::FileRef;
use crate::scan::{full, scan_with};
use crate::usn::{Dirty, parse};

/// Tăng số cuối khi bản lưu cũ có thể sai, để dịch vụ quét lại. Bản 1 có thể thiếu cả thư mục.
const MAGIC: u64 = u64::from_le_bytes(*b"QCSNAP\0\x02");
/// Thay đổi có thể nằm trong bộ nhớ đệm của Windows trước khi xuống đĩa. Sau khi quét,
/// đọc lại mọi file đã đổi trong khoảng này trước lúc quét (100 nano giây).
const UNFLUSHED: i64 = 5 * 60 * 10_000_000;

/// Chỉ mục của một ổ cùng bảng mã file.
pub struct VolumeIndex {
    pub engine: LocalEngine,
    map: FileMap,
}

/// Vị trí đã xử lý trong nhật ký thay đổi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub journal: u64,
    pub next: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct JournalInfo {
    pub id: u64,
    pub first: i64,
    pub next: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum JournalRead {
    /// Trang nhật ký nằm trong bộ đệm.
    Data,
    /// Nhật ký đã bị xóa, tạo lại hoặc ghi đè mất phần cần đọc.
    Lost,
    /// Được yêu cầu dừng trong lúc chờ.
    Stopped,
}

/// Ổ đang được Windows sử dụng.
pub trait LiveVolume: ReadAt + crate::disk::RecordSource {
    fn geometry(&self) -> &Geometry;
    fn journal(&self) -> io::Result<JournalInfo>;
    /// Đọc nhật ký từ `from` (0 là từ đầu). `wait`: chờ đến khi có thay đổi.
    fn read_journal(&self, id: u64, from: i64, wait: bool, buf: &mut Vec<u8>) -> io::Result<JournalRead>;
    /// Giờ hiện tại dạng FILETIME.
    fn now(&self) -> i64;
}

/// Cho phép dùng [`load`] với ổ đang chạy.
struct Source<'a, V>(&'a V);

impl<V: LiveVolume> ReadAt for Source<'_, V> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.0.read_at(offset, buf)
    }
}

impl<V: LiveVolume> crate::disk::RecordSource for Source<'_, V> {
    fn record(&self, number: u32, buf: &mut Vec<u8>) -> io::Result<bool> {
        self.0.record(number, buf)
    }
}

impl<V: LiveVolume> FileSource for Source<'_, V> {
    fn layout(&self) -> &Geometry {
        self.0.geometry()
    }
}

type States = BTreeMap<u32, Option<FileState>>;

impl VolumeIndex {
    pub fn new(index: Index, map: FileMap) -> Self {
        Self { engine: LocalEngine::new(index), map }
    }

    pub fn index(&self) -> &Index {
        self.engine.index()
    }

    /// RAM của chỉ mục và bảng mã file, tự tính.
    pub fn heap_bytes(&self) -> usize {
        self.index().heap_bytes() + self.map.heap_bytes()
    }

    /// Thư mục cha được nhắc tới nhưng chưa có ở cả chỉ mục lẫn `states`.
    fn missing_parents(&self, states: &States) -> BTreeSet<u32> {
        let links = states.values().flatten().flat_map(|s| &s.links);
        links
            .filter(|(p, _)| self.map.get(*p).is_none() && !states.contains_key(&p.record) && !is_internal(p.record))
            .map(|(p, _)| p.record)
            .collect()
    }

    fn drop_file(&mut self, record: u32) {
        for id in self.map.entries(record) {
            self.map.remove(record, id);
            self.engine.index_mut().remove(id);
        }
    }

    fn apply(&mut self, states: States) -> io::Result<()> {
        let mut todo = Vec::new();
        for (record, state) in states {
            if record == ROOT {
                continue;
            }
            match state {
                Some(s) => {
                    let same =
                        self.map.entries(record).first().is_none_or(|id| {
                            self.map.seq(record) == Some(s.seq) && self.index().is_dir(*id) == s.is_dir
                        });
                    if !same {
                        self.drop_file(record);
                    }
                    todo.push((record, s));
                }
                None => self.drop_file(record),
            }
        }
        // Thư mục cha có thể đứng sau con trong cùng một đợt.
        loop {
            let (ready, wait): (Vec<_>, Vec<_>) =
                todo.into_iter().partition(|(_, s)| s.links.iter().all(|(p, _)| self.map.get(*p).is_some()));
            let stuck = ready.is_empty();
            for (record, s) in if stuck { &wait } else { &ready } {
                self.place(*record, s)?;
            }
            if stuck {
                return Ok(());
            }
            todo = wait;
        }
    }

    /// Làm cho các mục của file khớp với trạng thái mới. Tên có thư mục cha lạ bị bỏ qua.
    fn place(&mut self, record: u32, s: &FileState) -> io::Result<()> {
        let file = FileRef { record, seq: s.seq };
        let mut want: Vec<(EntryId, &[u8])> =
            s.links.iter().filter_map(|(p, name)| Some((self.map.get(*p)?, name.as_slice()))).collect();
        let index = self.engine.index();
        // Mục giữ nguyên tên nhưng đổi dung lượng hay ngày, và mục mang tên không còn dùng.
        let (mut changed, mut spare) = (Vec::new(), Vec::new());
        for id in self.map.entries(record) {
            match want.iter().position(|(p, name)| index.parent(id) == Some(*p) && index.name(id) == *name) {
                Some(i) => {
                    want.swap_remove(i);
                    if (index.size(id), index.mtime(id)) != (s.size, s.mtime) {
                        changed.push(id);
                    }
                }
                None => spare.push(id),
            }
        }
        if changed.is_empty() && spare.is_empty() && want.is_empty() {
            return Ok(());
        }
        let index = self.engine.index_mut();
        for id in changed {
            index.set_meta(id, s.size, s.mtime);
        }
        for (parent, name) in want {
            if let Some(id) = spare.pop() {
                index.rename(id, name).map_err(full)?;
                index.set_parent(id, parent);
                index.set_meta(id, s.size, s.mtime);
            } else {
                let new = NewEntry { parent: Some(parent), name, is_dir: s.is_dir, size: s.size, mtime: s.mtime };
                let id = index.add(new).map_err(full)?;
                self.map.add(file, id);
            }
        }
        for id in spare {
            self.map.remove(record, id);
            index.remove(id);
        }
        Ok(())
    }

    /// Ghi snapshot: đủ để lần sau không phải quét lại ổ.
    pub fn save(&mut self, at: &Position, serial: u64, out: impl Write) -> io::Result<()> {
        let mut out = Saver::new(out);
        out.value(MAGIC)?;
        out.value(serial)?;
        out.value(at.journal)?;
        out.value(at.next)?;
        // Đổi chỗ các mục trong chỉ mục có thể làm kết quả đã nhớ sai, nên lấy quyền sửa.
        self.engine.index_mut().save(&mut out)?;
        self.map.save(&mut out)?;
        out.finish()?;
        Ok(())
    }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Đọc lại các file trong `dirty` và cập nhật chỉ mục. Chỉ khóa chỉ mục khi thật sự sửa.
fn update<V: LiveVolume>(vol: &V, shared: &Mutex<VolumeIndex>, dirty: Dirty) -> io::Result<()> {
    let src = Source(vol);
    let mut states = States::new();
    for (record, gone) in dirty.0 {
        let state = load(&src, record)?.filter(|s| Some(s.seq) != gone);
        states.insert(record, state);
    }
    loop {
        let missing = locked(shared).missing_parents(&states);
        if missing.is_empty() {
            break;
        }
        for record in missing {
            states.insert(record, load(&src, record)?);
        }
    }
    locked(shared).apply(states)
}

/// Quét ổ từ đầu. Vị trí nhật ký được lấy trước khi quét để không sót thay đổi.
pub fn build<V: LiveVolume>(vol: &V, root: &str) -> io::Result<(VolumeIndex, Position)> {
    let journal = vol.journal()?;
    let recent = vol.now() - UNFLUSHED;
    let disk = Disk::with_geometry(vol, vol.geometry().clone())?;
    let found = scan_with(&disk, root, |record| load(&Source(vol), record))?;
    let mut dirty = Dirty::default();
    found.torn.iter().for_each(|r| dirty.add_record(*r));

    let mut at = Position { journal: journal.id, next: 0 };
    let mut buf = Vec::new();
    loop {
        match vol.read_journal(at.journal, at.next, false, &mut buf)? {
            JournalRead::Data => {}
            // Phần cũ vừa bị ghi đè trong lúc đọc: bỏ qua, chỉ cần phần từ lúc bắt đầu quét.
            JournalRead::Lost if at.next < journal.next => {
                at.next = journal.next;
                continue;
            }
            _ => return Err(io::Error::other("nhật ký thay đổi bị xóa trong lúc quét")),
        }
        let (next, changes) = parse(&buf)?;
        changes.iter().filter(|c| c.usn >= journal.next || c.time >= recent).for_each(|c| dirty.add(c));
        if next == at.next || changes.is_empty() && next >= journal.next {
            at.next = next.max(journal.next);
            break;
        }
        at.next = next;
    }
    let shared = Mutex::new(found.volume);
    update(vol, &shared, dirty)?;
    Ok((shared.into_inner().unwrap_or_else(|e| e.into_inner()), at))
}

/// Nạp snapshot. Báo lỗi nếu file hỏng, thuộc ổ khác, hoặc nhật ký không còn nối tiếp được.
pub fn resume<V: LiveVolume>(vol: &V, root: &str, from: impl Read, len: u64) -> io::Result<(VolumeIndex, Position)> {
    let mut from = Loader::new(from, len);
    if from.value::<u64>()? != MAGIC || from.value::<u64>()? != vol.geometry().serial {
        return Err(corrupt("snapshot của phiên bản hoặc ổ khác"));
    }
    let at = Position { journal: from.value()?, next: from.value()? };
    let now = vol.journal()?;
    if at.journal != now.id || at.next < now.first || at.next > now.next {
        return Err(corrupt("nhật ký thay đổi không nối tiếp snapshot"));
    }
    let index = Index::load(&mut from)?;
    let map = FileMap::load(&mut from, &index)?;
    from.finish()?;
    let root_ok = map.entries(ROOT).first().is_some_and(|id| index.name(*id) == root.as_bytes());
    if !root_ok {
        return Err(corrupt("ổ đã đổi chữ cái"));
    }
    Ok((VolumeIndex::new(index, map), at))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Stopped,
    /// Phải quét lại từ đầu.
    Lost,
}

/// Bám theo thay đổi cho đến khi được yêu cầu dừng. `after` được gọi sau mỗi đợt cập nhật.
pub fn follow<V: LiveVolume>(
    vol: &V,
    shared: &Mutex<VolumeIndex>,
    at: &mut Position,
    mut after: impl FnMut(&Position),
) -> io::Result<Ended> {
    /// Gộp tối đa chừng này file trong một đợt, để truy vấn không phải chờ lâu.
    const BATCH: usize = 4096;
    let mut buf = Vec::new();
    let mut dirty = Dirty::default();
    let mut next = at.next;
    loop {
        match vol.read_journal(at.journal, next, dirty.is_empty(), &mut buf)? {
            JournalRead::Data => {}
            JournalRead::Lost => return Ok(Ended::Lost),
            JournalRead::Stopped => return Ok(Ended::Stopped),
        }
        let (after_page, changes) = parse(&buf)?;
        changes.iter().for_each(|c| dirty.add(c));
        let end = changes.is_empty() || after_page == next;
        next = after_page;
        if dirty.is_empty() {
            at.next = next;
        } else if end || dirty.0.len() >= BATCH {
            update(vol, shared, std::mem::take(&mut dirty))?;
            at.next = next;
            after(at);
        }
    }
}
