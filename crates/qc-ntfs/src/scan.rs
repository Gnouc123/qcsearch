//! Quét toàn bộ bảng file để dựng chỉ mục.

use std::collections::{BTreeSet, HashMap};
use std::io;

use qc_core::index::{EntryId, Index, IndexError, NewEntry};

use crate::disk::{Disk, ReadAt};
use crate::file::{FileState, ROOT, is_internal};
use crate::live::VolumeIndex;
use crate::map::FileMap;
use crate::record::{Facts, FileRef, Record, Sealed, unseal};

pub struct Scan {
    pub volume: VolumeIndex,
    /// Bản ghi không đọc được trọn vẹn vì đang bị ghi dở: cần đọc lại sau.
    pub torn: Vec<u32>,
}

pub(crate) fn full(e: IndexError) -> io::Error {
    io::Error::other(e)
}

/// Thông tin nằm trong bản ghi mở rộng, chờ ghép vào file gốc.
struct Extra {
    base: FileRef,
    facts: Facts,
}

struct Builder {
    index: Index,
    map: FileMap,
    /// Thư mục cha của từng mục, theo thứ tự thêm vào. Chỉ dùng khi quét.
    parents: Vec<FileRef>,
    /// File mà mọi tên đều nằm ở bản ghi mở rộng: (là thư mục, dung lượng, ngày).
    nameless: HashMap<FileRef, (bool, u64, u32)>,
}

impl Builder {
    fn add(&mut self, file: FileRef, link: &(FileRef, Vec<u8>), is_dir: bool, size: u64, mtime: u32) -> io::Result<()> {
        let id = self.index.add(NewEntry { parent: None, name: &link.1, is_dir, size, mtime }).map_err(full)?;
        self.map.add(file, id);
        self.parents.push(link.0);
        Ok(())
    }
}

/// `root` là tên hiển thị của gốc ổ, ví dụ `C:`.
pub fn scan(disk: &Disk<impl ReadAt>, root: &str) -> io::Result<Scan> {
    scan_with(disk, root, |_| Ok(None))
}

/// Như [`scan`]. `reread` đọc lại một bản ghi khi lượt quét không thấy một thư mục mà file khác nói là đang ở trong đó:
/// thiếu một thư mục là mất mọi thứ bên trong nó.
pub fn scan_with(
    disk: &Disk<impl ReadAt>,
    root: &str,
    reread: impl Fn(u32) -> io::Result<Option<FileState>>,
) -> io::Result<Scan> {
    let size = disk.geometry.record;
    let mut b = Builder {
        index: Index::new(),
        map: FileMap::with_records(disk.records()),
        parents: Vec::new(),
        nameless: HashMap::new(),
    };
    let root_id = b.index.add_root(root).map_err(full)?;
    b.parents.push(FileRef { record: ROOT, seq: 0 });
    let mut torn = Vec::new();
    let mut extras: Vec<Extra> = Vec::new();
    let mut facts = Facts::default();
    disk.read_all(|start, block| {
        for (number, bytes) in (start..).zip(block.chunks_exact_mut(size)) {
            if is_internal(number) {
                continue;
            }
            match unseal(bytes) {
                Sealed::Ok => {}
                Sealed::Empty => continue,
                Sealed::Torn => {
                    torn.push(number);
                    continue;
                }
            }
            let r = Record(bytes);
            if !r.in_use() {
                continue;
            }
            let file = FileRef { record: number, seq: r.seq() };
            if number == ROOT {
                b.map.add(file, root_id);
                continue;
            }
            facts.links.clear();
            (facts.mtime, facts.size) = (None, None);
            facts.read(r);
            if let Some(base) = r.base() {
                if !facts.links.is_empty() || facts.size.is_some() {
                    extras.push(Extra { base, facts: std::mem::take(&mut facts) });
                }
                continue;
            }
            let size = if r.is_dir() { 0 } else { facts.size.unwrap_or(0) };
            for link in &facts.links {
                b.add(file, link, r.is_dir(), size, facts.mtime.unwrap_or(0))?;
            }
            if facts.links.is_empty() {
                b.nameless.insert(file, (r.is_dir(), size, facts.mtime.unwrap_or(0)));
            }
        }
        Ok(())
    })?;
    torn.extend(join_extras(&mut b, extras)?);
    if b.map.seq(ROOT).is_none() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "không đọc được thư mục gốc"));
    }
    // File có tên nằm ở bản ghi mở rộng, mà bản ghi đó không đọc được.
    torn.extend(b.nameless.keys().filter(|f| b.map.get(**f).is_none()).map(|f| f.record));
    find_folders(&mut b, reread)?;
    connect(&mut b);
    b.index.finish();
    Ok(Scan { volume: VolumeIndex::new(b.index, b.map), torn })
}

/// Ghép bản ghi mở rộng vào file gốc. Trả về các file gốc chưa có trong chỉ mục.
fn join_extras(b: &mut Builder, extras: Vec<Extra>) -> io::Result<Vec<u32>> {
    // Tên trước, dung lượng sau: tên mới thêm cũng phải nhận đúng dung lượng.
    for e in &extras {
        let known = match b.map.get(e.base) {
            Some(id) => Some((b.index.is_dir(id), b.index.size(id), b.index.mtime(id))),
            None => b.nameless.get(&e.base).copied(),
        };
        if let Some((is_dir, size, mtime)) = known.filter(|_| e.base.record != ROOT) {
            for link in &e.facts.links {
                b.add(e.base, link, is_dir, size, mtime)?;
            }
        }
    }
    let mut missing = Vec::new();
    for e in &extras {
        if is_internal(e.base.record) {
            continue;
        }
        if b.map.get(e.base).is_none() {
            missing.push(e.base.record);
        } else if let Some(size) = e.facts.size {
            for id in b.map.entries(e.base.record) {
                if !b.index.is_dir(id) {
                    b.index.set_meta(id, size, b.index.mtime(id));
                }
            }
        }
    }
    missing.sort_unstable();
    missing.dedup();
    Ok(missing)
}

/// Đọc lại các thư mục được nhắc tới mà lượt quét không thấy, cùng các thư mục chứa chúng.
fn find_folders(b: &mut Builder, reread: impl Fn(u32) -> io::Result<Option<FileState>>) -> io::Result<()> {
    let mut asked = BTreeSet::new();
    let mut from = 1;
    loop {
        let missing = |p: &&FileRef| b.map.get(**p).is_none() && !is_internal(p.record) && !asked.contains(&p.record);
        let wanted: BTreeSet<u32> = b.parents[from..].iter().filter(missing).map(|p| p.record).collect();
        if wanted.is_empty() {
            return Ok(());
        }
        from = b.parents.len();
        for record in wanted {
            asked.insert(record);
            // Bản ghi đã thuộc về một file khác thì thư mục cũ không còn nữa.
            if b.map.seq(record).is_some() {
                continue;
            }
            let Some(s) = reread(record)?.filter(|s| s.is_dir) else { continue };
            for link in &s.links {
                b.add(FileRef { record, seq: s.seq }, link, true, 0, s.mtime)?;
            }
        }
    }
}

/// Nối mỗi mục với thư mục cha; bỏ các mục không nối được về gốc (file nội bộ của NTFS, file mồ côi).
fn connect(b: &mut Builder) {
    let mut lost = vec![false; b.parents.len()];
    for (id, parent) in b.parents.iter().enumerate().skip(1) {
        match b.map.get(*parent) {
            Some(p) if b.index.is_dir(p) => b.index.set_parent(id as EntryId, p),
            _ => lost[id] = true,
        }
    }
    if !lost.contains(&true) {
        return;
    }
    loop {
        let mut more = false;
        for id in 1..lost.len() {
            if !lost[id] && b.index.parent(id as EntryId).is_some_and(|p| lost[p as usize]) {
                lost[id] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    for record in 0..b.map.records() {
        for id in b.map.entries(record) {
            if lost[id as usize] {
                b.map.remove(record, id);
                b.index.remove(id);
            }
        }
    }
}
