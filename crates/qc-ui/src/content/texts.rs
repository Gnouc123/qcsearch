//! Chữ đã nhận dạng từ ảnh và PDF quét, giữ trong một file để mỗi ảnh chỉ phải nhận dạng một lần.
//!
//! File chỉ được ghi thêm vào cuối. Trong bộ nhớ chỉ có vị trí của từng mục; chữ nằm trên đĩa.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Để nhận ra file lạ hoặc khác phiên bản. Đổi bộ nhận dạng thì tăng số này để mọi ảnh được đọc lại.
const HEADER: &[u8; 16] = b"QCsearch chu 1\r\n";
/// Độ dài và mã kiểm tra đứng trước mỗi mục.
const HEAD: usize = 8;
/// Dung lượng file, giờ sửa, có hỏng không, độ dài đường dẫn.
const FIXED: usize = 8 + 8 + 1 + 4;
const MAX_ENTRY: usize = 64 << 20;

/// Một file ở một thời điểm. File đổi thì chữ đã nhận dạng không còn đúng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    /// Nano giây từ 1/1/1970, hoặc 0 nếu không rõ.
    pub time: u64,
}

impl Stamp {
    pub fn of(m: &std::fs::Metadata) -> Self {
        let time = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Self { size: m.len(), time: time.map_or(0, |t| t.as_nanos() as u64) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// Trống nếu ảnh không có chữ.
    Text(String),
    /// Đã thử và không đọc được; thử lại cũng vậy.
    Bad,
}

#[derive(Clone, Copy)]
struct Place {
    at: u64,
    len: u32,
    stamp: Stamp,
}

struct Inner {
    /// `None` khi chưa mở, hoặc không mở được.
    file: Option<File>,
    tried: bool,
    end: u64,
    /// Theo mã băm của đường dẫn. Trùng mã thì mục sau thay mục trước, và đường dẫn luôn được so lại khi đọc.
    places: HashMap<u64, Place>,
}

pub struct Texts {
    path: PathBuf,
    hasher: RandomState,
    inner: Mutex<Inner>,
}

struct Entry<'a> {
    path: &'a [u8],
    stamp: Stamp,
    known: Known,
}

impl Entry<'_> {
    fn encode(&self) -> Vec<u8> {
        let (bad, text) = match &self.known {
            Known::Text(t) => (0, t.as_str()),
            Known::Bad => (1, ""),
        };
        let mut body = Vec::with_capacity(HEAD + FIXED + self.path.len() + text.len());
        body.extend([0; HEAD]);
        body.extend(self.stamp.size.to_le_bytes());
        body.extend(self.stamp.time.to_le_bytes());
        body.push(bad);
        body.extend((self.path.len() as u32).to_le_bytes());
        body.extend(self.path);
        body.extend(text.as_bytes());
        let (len, sum) = ((body.len() - HEAD) as u32, checksum(&body[HEAD..]));
        body[..4].copy_from_slice(&len.to_le_bytes());
        body[4..HEAD].copy_from_slice(&sum.to_le_bytes());
        body
    }

    fn decode(body: &[u8]) -> Option<Entry<'_>> {
        let number = |at: usize| Some(u64::from_le_bytes(body.get(at..at + 8)?.try_into().ok()?));
        let stamp = Stamp { size: number(0)?, time: number(8)? };
        let bad = *body.get(16)? != 0;
        let path_len = u32::from_le_bytes(body.get(17..FIXED)?.try_into().ok()?) as usize;
        let (path, text) = body[FIXED..].split_at_checked(path_len)?;
        let known = if bad { Known::Bad } else { Known::Text(std::str::from_utf8(text).ok()?.to_owned()) };
        Some(Entry { path, stamp, known })
    }
}

/// FNV-1a, để phát hiện mục ghi dở khi mất điện.
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

impl Texts {
    /// Chưa đụng tới file cho đến lần dùng đầu tiên.
    pub fn new(path: PathBuf) -> Self {
        let inner = Inner { file: None, tried: false, end: 0, places: HashMap::new() };
        Self { path, hasher: RandomState::new(), inner: Mutex::new(inner) }
    }

    fn key(&self, path: &[u8]) -> u64 {
        self.hasher.hash_one(path)
    }

    fn opened(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.tried {
            inner.tried = true;
            // Không mở được (đầy ổ đĩa, QCsearch khác đang giữ) thì mọi thứ vẫn chạy, chỉ là không nhớ được.
            if let Ok((file, end, places)) = self.load() {
                (inner.file, inner.end, inner.places) = (Some(file), end, places);
            }
        }
        inner
    }

    fn load(&self) -> io::Result<(File, u64, HashMap<u64, Place>)> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut file = open(&self.path)?;
        let mut places = HashMap::new();
        let end = each(&mut file, |at, len, entry| {
            places.insert(self.key(entry.path), Place { at, len, stamp: entry.stamp });
        })?;
        // Phần sau `end` là mục ghi dở hoặc file lạ.
        file.set_len(end)?;
        if end == 0 {
            file.seek(SeekFrom::Start(0))?;
            file.write_all(HEADER)?;
        }
        Ok((file, end.max(HEADER.len() as u64), places))
    }

    /// `None` nếu file này chưa được nhận dạng, hoặc đã đổi từ lúc đó.
    pub fn get(&self, path: &[u8], stamp: Stamp) -> Option<Known> {
        let mut inner = self.opened();
        let place = *inner.places.get(&self.key(path)).filter(|p| p.stamp == stamp)?;
        let file = inner.file.as_mut()?;
        let mut body = vec![0; place.len as usize];
        file.seek(SeekFrom::Start(place.at)).ok()?;
        file.read_exact(&mut body).ok()?;
        Entry::decode(&body).filter(|e| e.path == path).map(|e| e.known)
    }

    pub fn has(&self, path: &[u8], stamp: Stamp) -> bool {
        self.opened().places.get(&self.key(path)).is_some_and(|p| p.stamp == stamp)
    }

    pub fn put(&self, path: &[u8], stamp: Stamp, known: Known) {
        let entry = Entry { path, stamp, known }.encode();
        let mut inner = self.opened();
        let at = inner.end;
        let Some(file) = &mut inner.file else { return };
        if file.seek(SeekFrom::Start(at)).and_then(|_| file.write_all(&entry)).is_err() {
            return;
        }
        inner.end += entry.len() as u64;
        let place = Place { at: at + HEAD as u64, len: (entry.len() - HEAD) as u32, stamp };
        inner.places.insert(self.key(path), place);
    }

    /// Viết lại file, bỏ các mục đã bị thay và các mục mà `keep` từ chối. Chữ của file đã xóa không nên còn lại.
    pub fn tidy(&self, keep: impl Fn(&[u8]) -> bool) -> io::Result<()> {
        let mut inner = self.opened();
        let Inner { file: Some(file), places, .. } = &mut *inner else { return Ok(()) };
        let new = self.path.with_extension("tmp");
        let mut out = io::BufWriter::new(File::create(&new)?);
        out.write_all(HEADER)?;
        let (mut dropped, mut failed) = (false, None);
        each(file, |at, _, entry| {
            if places.get(&self.key(entry.path)).is_none_or(|p| p.at != at) || !keep(entry.path) {
                dropped = true;
            } else if failed.is_none() {
                failed = out.write_all(&entry.encode()).err();
            }
        })?;
        let written = failed.map_or_else(|| out.flush(), Err);
        drop(out);
        if written.is_err() || !dropped {
            _ = std::fs::remove_file(&new);
            return written;
        }
        // File phải đóng thì mới thay được; lần dùng sau tự mở lại.
        *inner = Inner { file: None, tried: false, end: 0, places: HashMap::new() };
        std::fs::rename(&new, &self.path)
    }

    /// Quên hết, xóa file, và không ghi nhớ gì nữa cho đến khi gọi [`Self::resume`].
    pub fn forget(&self) -> io::Result<()> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *inner = Inner { file: None, tried: true, end: 0, places: HashMap::new() };
        match std::fs::remove_file(&self.path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Ghi nhớ trở lại.
    pub fn resume(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.file.is_none() {
            inner.tried = false;
        }
    }
}

pub(super) fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    // Hai QCsearch cùng ghi một file thì sẽ đè lên nhau.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    options.open(path)
}

/// Đi qua mọi mục còn nguyên, trả về chỗ kết thúc của mục cuối cùng; 0 nếu không phải file của QCsearch.
fn each(file: &mut File, mut f: impl FnMut(u64, u32, Entry)) -> io::Result<u64> {
    file.seek(SeekFrom::Start(0))?;
    let mut from = BufReader::with_capacity(256 << 10, file);
    let mut header = [0; HEADER.len()];
    if from.read_exact(&mut header).is_err() || header != *HEADER {
        return Ok(0);
    }
    let mut end = HEADER.len() as u64;
    let mut body = Vec::new();
    loop {
        let mut head = [0; HEAD];
        if from.read_exact(&mut head).is_err() {
            return Ok(end);
        }
        let (len, sum) = head.split_at(4);
        let number = |b: &[u8]| b.iter().rev().fold(0u32, |n, b| n << 8 | u32::from(*b));
        let len = number(len);
        if !(FIXED..=MAX_ENTRY).contains(&(len as usize)) {
            return Ok(end);
        }
        body.resize(len as usize, 0);
        if from.read_exact(&mut body).is_err() || checksum(&body) != number(sum) {
            return Ok(end);
        }
        let Some(entry) = Entry::decode(&body) else { return Ok(end) };
        f(end + HEAD as u64, len, entry);
        end += (HEAD + body.len()) as u64;
    }
}
