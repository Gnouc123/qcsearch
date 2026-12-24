//! Chỉ mục tên file trong RAM: các mảng liền nhau, không cấp phát riêng cho từng file.

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Write};

use crate::names::{Names, letters, push_tight};
use crate::query::Kind;
use crate::store::{Loader, Saver, corrupt};
use crate::text::fold_wtf8;

/// Vị trí của một mục trong chỉ mục. Không đổi khi file được đổi tên hay di chuyển.
/// Mã của file đã xóa có thể được dùng lại cho file mới.
pub type EntryId = u32;

const NO_PARENT: u32 = u32::MAX;
/// Dung lượng từ mức này trở lên nằm trong bảng phụ.
const BIG: u32 = u32::MAX;
/// Số tên nằm ngoài vùng chính trước khi gộp lại.
const MAX_MOVED: usize = 8192;
const MAX_DEPTH: usize = 4096;

const DIR: u8 = 1;
const DELETED: u8 = 2;
/// Tên hiện tại nằm trong `moved`, không nằm trong vùng tên chính.
const MOVED: u8 = 4;
/// Thư mục hệ thống, thư mục tạm, hoặc nằm trong một thư mục như vậy.
const NOISY: u8 = 8;
/// Bốn bit cao: loại file theo đuôi, xem [`Kind::code`]. Tính lại khi nạp.
const KIND_SHIFT: u32 = 4;
const KIND: u8 = 0xF0;

/// Giá trị trạng thái của [`Index::propagate`] phải nhỏ hơn mức này.
pub(crate) const MAX_STATE: u8 = 254;
const VISITING: u8 = 254;
const UNKNOWN: u8 = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexError {
    /// Chỉ mục đã đầy (khoảng 4 tỷ mục hoặc 4 GB tên).
    Full,
    NameTooLong,
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Full => "chỉ mục đã đầy",
            Self::NameTooLong => "tên file quá dài",
        })
    }
}

impl std::error::Error for IndexError {}

pub struct NewEntry<'a> {
    /// `None` nếu chưa biết; gọi [`Index::set_parent`] sau.
    pub parent: Option<EntryId>,
    /// Tên dạng WTF-8, xem [`crate::text::wtf8_from_utf16`].
    pub name: &'a [u8],
    pub is_dir: bool,
    pub size: u64,
    /// Giây tính từ 1/1/1970 UTC.
    pub mtime: u32,
}

/// Tên đặt ngoài vùng chính: file vừa đổi tên, hoặc file mới dùng lại mã cũ.
struct MovedName {
    fold: Box<[u8]>,
    original: Box<[u8]>,
}

/// Loại file đặt vào đúng chỗ trong cờ; `flags` cho biết có phải thư mục không.
fn kind_flag(flags: u8, fold: &[u8]) -> u8 {
    if flags & DIR != 0 { 0 } else { Kind::code_of(fold) << KIND_SHIFT }
}

#[derive(Default)]
pub struct Index {
    names: Names,
    moved: BTreeMap<EntryId, MovedName>,
    parents: Vec<u32>,
    sizes: Vec<u32>,
    big_sizes: HashMap<EntryId, u64>,
    mtimes: Vec<u32>,
    flags: Vec<u8>,
    /// Mã của file đã xóa, chờ dùng lại. Không dùng lại mã thư mục vì mục con có thể còn trỏ tới.
    free: Vec<EntryId>,
    live: usize,
    garbage: usize,
    /// Cờ `NOISY` của các thư mục con cần tính lại.
    noise_stale: bool,
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    /// Thêm gốc ổ đĩa, ví dụ `C:`.
    pub fn add_root(&mut self, name: &str) -> Result<EntryId, IndexError> {
        let id = self.add(NewEntry { parent: None, name: name.as_bytes(), is_dir: true, size: 0, mtime: 0 })?;
        self.parents[id as usize] = id;
        Ok(id)
    }

    pub fn add(&mut self, e: NewEntry) -> Result<EntryId, IndexError> {
        self.check_name(e.name)?;
        let flags = if e.is_dir { DIR } else { 0 };
        let parent = e.parent.unwrap_or(NO_PARENT);
        let id = if let Some(id) = self.free.pop() {
            let i = id as usize;
            self.parents[i] = parent;
            self.flags[i] = flags;
            self.put_moved(id, e.name);
            id
        } else {
            let id = self.flags.len() as u32;
            if id == NO_PARENT {
                return Err(IndexError::Full);
            }
            self.names.push(e.name);
            let flags = flags | kind_flag(flags, self.names.fold(id as usize));
            push_tight(&mut self.parents, parent);
            push_tight(&mut self.sizes, 0);
            push_tight(&mut self.mtimes, 0);
            push_tight(&mut self.flags, flags);
            id
        };
        self.set_meta(id, e.size, e.mtime);
        self.live += 1;
        self.update_noise(id);
        self.maybe_compact();
        Ok(id)
    }

    /// Gọi sau khi nạp xong lần đầu: trả lại bộ nhớ thừa.
    pub fn finish(&mut self) {
        self.refresh();
        self.names.shrink();
        self.parents.shrink_to_fit();
        self.sizes.shrink_to_fit();
        self.mtimes.shrink_to_fit();
        self.flags.shrink_to_fit();
    }

    pub fn set_parent(&mut self, id: EntryId, parent: EntryId) {
        self.parents[id as usize] = parent;
        self.update_noise(id);
    }

    pub fn rename(&mut self, id: EntryId, name: &[u8]) -> Result<(), IndexError> {
        self.check_name(name)?;
        if self.contains(id) {
            self.garbage += self.names.erase(id as usize);
            self.put_moved(id, name);
            self.update_noise(id);
            self.maybe_compact();
        }
        Ok(())
    }

    pub fn set_meta(&mut self, id: EntryId, size: u64, mtime: u32) {
        let i = id as usize;
        self.mtimes[i] = mtime;
        if self.sizes[i] == BIG {
            self.big_sizes.remove(&id);
        }
        self.sizes[i] = match u32::try_from(size) {
            Ok(s) if s != BIG => s,
            _ => {
                self.big_sizes.insert(id, size);
                BIG
            }
        };
    }

    pub fn remove(&mut self, id: EntryId) {
        if !self.contains(id) {
            return;
        }
        self.set_meta(id, 0, 0);
        self.moved.remove(&id);
        self.garbage += self.names.erase(id as usize);
        let flags = &mut self.flags[id as usize];
        if *flags & DIR == 0 {
            self.free.push(id);
        }
        *flags = *flags & DIR | DELETED;
        self.live -= 1;
        self.maybe_compact();
    }

    /// Số mục đang có.
    pub fn len(&self) -> usize {
        self.live
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    pub fn contains(&self, id: EntryId) -> bool {
        self.flags.get(id as usize).is_some_and(|f| f & DELETED == 0)
    }

    /// Mọi mục đang có.
    pub fn ids(&self) -> impl Iterator<Item = EntryId> + '_ {
        (0..self.capacity() as EntryId).filter(|id| self.contains(*id))
    }

    /// Tên gốc dạng WTF-8.
    pub fn name(&self, id: EntryId) -> Vec<u8> {
        let mut out = Vec::new();
        self.push_name(id, &mut out);
        out
    }

    fn push_name(&self, id: EntryId, out: &mut Vec<u8>) {
        if self.flags[id as usize] & MOVED != 0 {
            out.extend_from_slice(&self.moved[&id].original);
        } else if self.contains(id) {
            self.names.original(id as usize, out);
        }
    }

    /// Đường dẫn đầy đủ dạng WTF-8. `None` nếu thư mục cha đã mất hoặc bị vòng lặp.
    pub fn path(&self, id: EntryId) -> Option<Vec<u8>> {
        let mut chain = Vec::new();
        let mut at = id;
        loop {
            if !self.contains(at) || chain.len() == MAX_DEPTH {
                return None;
            }
            chain.push(at);
            match self.parents[at as usize] {
                p if p == at => break,
                p => at = p,
            }
        }
        let mut out = Vec::new();
        for (n, id) in chain.iter().rev().enumerate() {
            if n > 1 {
                out.push(b'\\');
            }
            self.push_name(*id, &mut out);
            if n == 0 {
                out.push(b'\\');
            }
        }
        Some(out)
    }

    /// Tìm mã của các đường dẫn, phải đúng từng chữ. Quét chỉ mục một lượt nên không gọi theo từng phím.
    pub fn locate(&self, paths: &[&[u8]]) -> Vec<Option<EntryId>> {
        let mut out = vec![None; paths.len()];
        /// Bản bỏ dấu của tên, rồi số thứ tự và thư mục chứa của từng đường dẫn có tên đó.
        type Wanted = HashMap<Vec<u8>, Vec<(usize, Vec<u8>)>>;
        let mut wanted = Wanted::new();
        // Loại nhanh phần lớn tên mà không phải đọc chữ của chúng.
        let sketch = |letters: u32, len: usize| {
            ((letters ^ (len as u32).rotate_right(8)).wrapping_mul(0x9E37_79B1) >> 16) as usize
        };
        let mut likely = vec![false; 1 << 16];
        for (i, path) in paths.iter().enumerate() {
            let mut parts = path.rsplit(|b| *b == b'\\').map(|part| {
                let mut fold = Vec::new();
                fold_wtf8(part, &mut fold);
                fold
            });
            let (Some(name), Some(parent)) = (parts.next(), parts.next()) else { continue };
            likely[sketch(letters(&name), name.len())] = true;
            wanted.entry(name).or_default().push((i, parent));
        }
        if wanted.is_empty() {
            return out;
        }
        let names = &self.names;
        let in_main = (0..names.len()).filter(|i| likely[sketch(names.letters(*i), names.name_len(*i))]);
        let in_main = in_main.map(|i| i as EntryId).filter(|id| self.in_main(*id));
        for id in in_main.chain(self.moved.keys().copied()) {
            let Some(same_name) = wanted.get(self.fold(id)) else { continue };
            for (i, parent) in same_name {
                // Nhiều file trùng tên ở các thư mục khác nhau: xem tên thư mục trước khi dựng cả đường dẫn.
                let near = self.parent(id).is_some_and(|p| self.fold(p) == parent);
                if near && self.path(id).is_some_and(|p| p == paths[*i]) {
                    out[*i] = Some(id);
                }
            }
        }
        out
    }

    pub fn is_dir(&self, id: EntryId) -> bool {
        self.flags[id as usize] & DIR != 0
    }

    pub fn size(&self, id: EntryId) -> u64 {
        match self.sizes[id as usize] {
            BIG => self.big_sizes[&id],
            s => u64::from(s),
        }
    }

    pub fn mtime(&self, id: EntryId) -> u32 {
        self.mtimes[id as usize]
    }

    /// Ghi toàn bộ chỉ mục. Gộp các tên đang nằm ngoài vùng chính trước khi ghi.
    pub fn save<W: Write>(&mut self, out: &mut Saver<W>) -> io::Result<()> {
        self.refresh();
        if !self.moved.is_empty() || self.garbage > 0 {
            self.compact();
        }
        self.names.save(out)?;
        out.array(&self.parents)?;
        out.array(&self.sizes)?;
        out.array(&self.mtimes)?;
        out.array(&self.flags)?;
        let (ids, sizes): (Vec<u32>, Vec<u64>) = self.big_sizes.iter().unzip();
        out.array(&ids)?;
        out.array(&sizes)
    }

    /// Nạp chỉ mục do [`Index::save`] ghi. Dữ liệu mâu thuẫn trả về lỗi.
    pub fn load<R: Read>(from: &mut Loader<R>) -> io::Result<Self> {
        let names = Names::load(from)?;
        let parents: Vec<u32> = from.array()?;
        let sizes: Vec<u32> = from.array()?;
        let mtimes: Vec<u32> = from.array()?;
        let mut flags: Vec<u8> = from.array()?;
        let (big_ids, big): (Vec<u32>, Vec<u64>) = (from.array()?, from.array()?);
        let n = names.len();
        if [parents.len(), sizes.len(), mtimes.len(), flags.len()] != [n; 4] || big_ids.len() != big.len() {
            return Err(corrupt("các mảng lệch nhau"));
        }
        if parents.iter().any(|p| *p != NO_PARENT && *p as usize >= n) {
            return Err(corrupt("thư mục cha sai"));
        }
        let big_sizes: HashMap<_, _> = big_ids.into_iter().zip(big).collect();
        if sizes.iter().enumerate().any(|(i, s)| *s == BIG && !big_sizes.contains_key(&(i as u32))) {
            return Err(corrupt("thiếu dung lượng"));
        }
        // Mã thư mục đã xóa cũng dùng lại được nếu không còn mục nào trỏ tới.
        let mut used = vec![false; n];
        let mut live = 0;
        for (f, p) in flags.iter_mut().zip(&parents) {
            *f &= DIR | DELETED | NOISY;
            if *f & DELETED == 0 {
                live += 1;
                if *p != NO_PARENT {
                    used[*p as usize] = true;
                }
            }
        }
        for (i, f) in flags.iter_mut().enumerate().filter(|(_, f)| **f & DELETED == 0) {
            *f |= kind_flag(*f, names.fold(i));
        }
        let free = (0..n as u32).rev().filter(|i| flags[*i as usize] & DELETED != 0 && !used[*i as usize]).collect();
        Ok(Self { names, parents, sizes, big_sizes, mtimes, flags, free, live, ..Self::default() })
    }

    /// Số byte RAM các mảng đang giữ.
    pub fn heap_bytes(&self) -> usize {
        let moved: usize = self.moved.values().map(|m| m.fold.len() + m.original.len() + 48).sum();
        self.names.heap_bytes()
            + moved
            + 4 * (self.parents.capacity() + self.sizes.capacity() + self.mtimes.capacity() + self.free.capacity())
            + self.flags.capacity()
            + self.big_sizes.capacity() * 17
    }

    /// Số vị trí đã cấp, kể cả mục đã xóa. Mọi mã đều nhỏ hơn số này.
    pub(crate) fn capacity(&self) -> usize {
        self.flags.len()
    }

    pub(crate) fn names(&self) -> &Names {
        &self.names
    }

    /// Mục còn tồn tại và tên nằm trong vùng chính.
    pub(crate) fn in_main(&self, id: EntryId) -> bool {
        self.flags[id as usize] & (DELETED | MOVED) == 0
    }

    /// File (không phải thư mục) có đuôi thuộc loại `kind`.
    pub(crate) fn is_kind(&self, id: EntryId, kind: Kind) -> bool {
        self.flags[id as usize] & KIND == kind.code() << KIND_SHIFT
    }

    pub(crate) fn moved_in(&self, ids: std::ops::Range<EntryId>) -> impl Iterator<Item = (EntryId, &[u8])> {
        self.moved.range(ids).map(|(id, m)| (*id, &*m.fold))
    }

    /// Tên đã bỏ dấu.
    pub(crate) fn fold(&self, id: EntryId) -> &[u8] {
        if self.flags[id as usize] & MOVED != 0 { &self.moved[&id].fold } else { self.names.fold(id as usize) }
    }

    /// Tên gốc có thể có dấu hay không.
    pub(crate) fn has_marks(&self, id: EntryId) -> bool {
        if self.flags[id as usize] & MOVED != 0 {
            !self.moved[&id].original.is_ascii()
        } else {
            self.names.has_marks(id as usize)
        }
    }

    /// Thư mục cha. Gốc ổ đĩa trả về chính nó.
    pub fn parent(&self, id: EntryId) -> Option<EntryId> {
        Some(self.parents[id as usize]).filter(|p| *p != NO_PARENT)
    }

    pub(crate) fn is_root(&self, id: EntryId) -> bool {
        self.parents[id as usize] == id
    }

    /// Mục nằm trong thư mục hệ thống hoặc thư mục tạm.
    pub(crate) fn is_noisy(&self, id: EntryId) -> bool {
        self.parent(id).is_some_and(|p| p != id && self.flags[p as usize] & NOISY != 0)
    }

    /// Tính một trạng thái cho mọi thư mục, từ gốc xuống. `state` nhận mã thư mục và trạng thái
    /// của thư mục cha (0 nếu là gốc, mất cha hoặc bị vòng lặp).
    pub(crate) fn propagate(&self, mut state: impl FnMut(EntryId, u8) -> u8) -> Vec<u8> {
        let is_live_dir = |id: EntryId| self.flags[id as usize] & (DIR | DELETED) == DIR;
        let mut states = vec![UNKNOWN; self.capacity()];
        let mut chain = Vec::new();
        for id in 0..self.capacity() as u32 {
            if !is_live_dir(id) || states[id as usize] != UNKNOWN {
                continue;
            }
            let mut at = id;
            let mut above = loop {
                states[at as usize] = VISITING;
                chain.push(at);
                match self.parent(at) {
                    Some(p) if p != at && is_live_dir(p) => match states[p as usize] {
                        UNKNOWN => at = p,
                        VISITING => break 0,
                        known => break known,
                    },
                    _ => break 0,
                }
            };
            while let Some(d) = chain.pop() {
                above = state(d, above);
                states[d as usize] = above;
            }
        }
        states
    }

    fn has_noisy_name(&self, id: EntryId) -> bool {
        match self.fold(id) {
            b"winsxs" | b"node_modules" | b"$recycle.bin" | b"temp" | b"tmp" => !self.is_root(id),
            b"windows" => self.parent(id).is_some_and(|p| p != id && self.is_root(p)),
            _ => false,
        }
    }

    /// Cập nhật cờ của một thư mục; nếu cờ đổi thì các thư mục con cũng phải tính lại.
    fn update_noise(&mut self, id: EntryId) {
        if !self.is_dir(id) {
            return;
        }
        let noisy = self.has_noisy_name(id) || self.is_noisy(id);
        if noisy != (self.flags[id as usize] & NOISY != 0) {
            self.flags[id as usize] ^= NOISY;
            self.noise_stale = true;
        }
    }

    /// Hoàn tất các phép tính bị hoãn. Phải gọi trước khi tìm.
    pub(crate) fn refresh(&mut self) {
        if !std::mem::take(&mut self.noise_stale) {
            return;
        }
        let states = self.propagate(|id, above| u8::from(above == 1 || self.has_noisy_name(id)));
        for (flags, state) in self.flags.iter_mut().zip(states) {
            *flags = *flags & !NOISY | if state == 1 { NOISY } else { 0 };
        }
    }

    fn check_name(&self, name: &[u8]) -> Result<(), IndexError> {
        if name.len() > usize::from(u16::MAX) {
            Err(IndexError::NameTooLong)
        } else if !self.names.has_room(name.len()) {
            Err(IndexError::Full)
        } else {
            Ok(())
        }
    }

    fn put_moved(&mut self, id: EntryId, name: &[u8]) {
        let mut fold = Vec::new();
        fold_wtf8(name, &mut fold);
        let flags = &mut self.flags[id as usize];
        *flags = *flags & !KIND | MOVED | kind_flag(*flags, &fold);
        self.moved.insert(id, MovedName { fold: fold.into(), original: name.into() });
    }

    /// Gộp tên nằm ngoài và bỏ chỗ phí khi đã tích nhiều. Mã của các mục không đổi.
    fn maybe_compact(&mut self) {
        let wasteful = self.garbage > (1 << 20) && self.garbage > self.names.heap_bytes() / 4;
        if self.moved.len() <= MAX_MOVED && !wasteful {
            return;
        }
        self.compact();
    }

    fn compact(&mut self) {
        let mut names = Names::with_capacity_of(&self.names);
        let mut at = 0;
        for i in 0..self.names.len() {
            if self.in_main(i as u32) {
                at = names.push_copy(&self.names, i, at);
            } else {
                names.push(self.moved.get(&(i as u32)).map_or(&[], |m| &m.original));
                at = self.names.skip(i, at);
            }
        }
        names.shrink();
        self.names = names;
        self.moved.clear();
        self.garbage = 0;
        for f in &mut self.flags {
            *f &= !MOVED;
        }
    }
}
