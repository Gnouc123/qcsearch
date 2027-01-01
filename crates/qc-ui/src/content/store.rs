//! Chữ của tài liệu đã đọc, để lần tìm sau khỏi mở lại từng file.
//!
//! Hai file chỉ được ghi thêm vào cuối: một file chữ gốc, và một file chữ đã bỏ dấu kèm mọi thông tin khác.
//! Tìm thì chỉ đọc file bỏ dấu; có khớp mới cần tới chữ gốc. Trong bộ nhớ chỉ có vị trí của từng mục.
//! Mọi chữ đều được so mã kiểm tra lúc đọc: hỏng chỗ nào thì coi như chưa nhớ file đó.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::fs::File;
use std::hash::BuildHasher;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use memchr::memmem::Finder;

use super::needle::Text;
use super::texts::{Stamp, open};

/// Chữ dài hơn mức này không được nhớ.
pub const MAX_TEXT: usize = 4 << 20;
/// Tổng dung lượng hai file.
const MAX_TOTAL: u64 = 300 << 20;
/// Viết lại kho khi phần bỏ đi chiếm hơn một phần chừng này.
const WASTE: u64 = 5;
/// Ghi ra đĩa mỗi khi có chừng này. Ghi từng mục thì Windows bắt luồng nền chờ vài mili giây mỗi lần.
const BATCH: usize = 1 << 20;
const HEADER: &[u8; 16] = b"QCsearch kho 1\r\n";
/// Phần đầu của mỗi mục: mã kiểm tra của phần đầu và đường dẫn, rồi các trường của [`Head`].
const FIXED: usize = 8 + 8 + 8 + 1 + 4 + 8 + 4 + 8 + 4 + 8 + 4;
const MAX_PATH: usize = 128 << 10;

/// Việc đọc file đã kết thúc thế nào. Chỉ gồm những kết quả mà đọc lại cũng sẽ như vậy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Fine,
    /// File hỏng, không phải chữ, hoặc PDF không có chữ nào. Vẫn có thể đã đọc được một phần.
    Damaged,
    /// Giải nén ra quá lớn.
    TooBig,
}

impl End {
    /// `None` nếu lỗi có thể chỉ là nhất thời, như file đang bị khóa.
    pub fn of(read: &io::Result<()>) -> Option<Self> {
        match read.as_ref().map_err(io::Error::kind) {
            Ok(()) => Some(Self::Fine),
            Err(io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof) => Some(Self::Damaged),
            Err(io::ErrorKind::FileTooLarge) => Some(Self::TooBig),
            Err(_) => None,
        }
    }

    pub fn result(self) -> io::Result<()> {
        match self {
            Self::Fine => Ok(()),
            Self::Damaged => Err(io::ErrorKind::InvalidData.into()),
            Self::TooBig => Err(io::ErrorKind::FileTooLarge.into()),
        }
    }
}

/// Một file đã đọc hết.
pub struct Document {
    pub end: End,
    /// Số chữ cái và chữ số; chỉ đếm với PDF.
    pub letters: u32,
    pub text: Text,
}

/// Điều kho biết về một file.
pub struct Saved {
    pub end: End,
    pub letters: u32,
    /// Chữ gốc, chỉ khi bản bỏ dấu của nó có chữ cần tìm.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Head {
    stamp: Stamp,
    end: End,
    letters: u32,
    text_at: u64,
    text_len: u32,
    text_sum: u64,
    folded_len: u32,
    folded_sum: u64,
}

impl Head {
    fn encode(&self, path: &[u8]) -> Vec<u8> {
        let mut out = vec![0; 8];
        out.extend(self.stamp.size.to_le_bytes());
        out.extend(self.stamp.time.to_le_bytes());
        out.push(self.end as u8);
        out.extend(self.letters.to_le_bytes());
        out.extend(self.text_at.to_le_bytes());
        out.extend(self.text_len.to_le_bytes());
        out.extend(self.text_sum.to_le_bytes());
        out.extend(self.folded_len.to_le_bytes());
        out.extend(self.folded_sum.to_le_bytes());
        out.extend((path.len() as u32).to_le_bytes());
        out.extend(path);
        let sum = checksum(&out[8..]);
        out[..8].copy_from_slice(&sum.to_le_bytes());
        out
    }

    /// `bytes` gồm phần đầu và đường dẫn.
    fn decode(bytes: &[u8]) -> Option<Self> {
        let long = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
        let short = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        if long(0)? != checksum(bytes.get(8..)?) {
            return None;
        }
        let end = [End::Fine, End::Damaged, End::TooBig].into_iter().find(|e| *e as u8 == bytes[24])?;
        Some(Self {
            stamp: Stamp { size: long(8)?, time: long(16)? },
            end,
            letters: short(25)?,
            text_at: long(29)?,
            text_len: short(37)?,
            text_sum: long(41)?,
            folded_len: short(49)?,
            folded_sum: long(53)?,
        })
    }
}

fn path_len(fixed: &[u8]) -> usize {
    fixed[FIXED - 4..FIXED].iter().rev().fold(0, |n, b| n << 8 | usize::from(*b))
}

/// Chạy trên toàn bộ kho ở mỗi lượt tìm nên phải nhanh. Mỗi bước là một phép biến đổi hai chiều, nên đổi một chỗ
/// bất kỳ trong 8 byte liền nhau thì kết quả chắc chắn khác.
fn checksum(bytes: &[u8]) -> u64 {
    let mix = |h: u64, n: u64| {
        let h = (h ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^ h >> 32
    };
    let (words, rest) = bytes.as_chunks::<8>();
    let h = words.iter().fold(mix(1, bytes.len() as u64), |h, w| mix(h, u64::from_le_bytes(*w)));
    let mut last = [0; 8];
    last[..rest.len()].copy_from_slice(rest);
    mix(h, u64::from_le_bytes(last))
}

#[derive(Clone, Copy)]
struct Place {
    at: u64,
    /// Cả mục: phần đầu, đường dẫn và chữ bỏ dấu.
    len: u32,
    stamp: Stamp,
}

struct Files {
    text: File,
    folded: File,
}

#[derive(Default)]
struct Inner {
    /// `None` khi chưa mở, hoặc không mở được.
    files: Option<Arc<Files>>,
    tried: bool,
    /// Phần của file chữ bỏ dấu thuộc về các mục đã bị thay.
    dead: u64,
    /// Cuối hai file, tính cả phần chưa ghi ra đĩa.
    text_end: u64,
    folded_end: u64,
    /// Phần cuối của hai file, chưa ghi ra đĩa.
    text_tail: Vec<u8>,
    folded_tail: Vec<u8>,
    /// Theo mã băm của đường dẫn; đường dẫn luôn được so lại khi đọc.
    places: HashMap<u64, Place>,
}

impl Inner {
    /// Ghi phần còn chờ. Không ghi được thì thôi nhớ cho đến lần chạy sau.
    fn flush(&mut self) {
        let Some(files) = &self.files else { return };
        let (text, folded) = (&self.text_tail, &self.folded_tail);
        if folded.is_empty() {
            return;
        }
        let (text_at, at) = (self.text_end - text.len() as u64, self.folded_end - folded.len() as u64);
        // Chữ gốc trước, để mục nào đã ghi xong thì chữ của nó cũng đã có.
        let written =
            unhurried(|| write_at(&files.text, text, text_at).and_then(|()| write_at(&files.folded, folded, at)));
        if written.is_err() {
            *self = Self { tried: true, ..Self::default() };
        }
        // Giữ lại vùng nhớ cho lần sau, để lần tìm đầu đỡ phải xin mới mỗi 1 MB.
        self.text_tail.clear();
        self.folded_tail.clear();
    }

    fn insert(&mut self, key: u64, place: Place) {
        self.dead += self.places.insert(key, place).map_or(0, |old| u64::from(old.len));
    }
}

pub struct Store {
    text: PathBuf,
    folded: PathBuf,
    hasher: RandomState,
    inner: Mutex<Inner>,
}

impl Store {
    /// Chưa đụng tới file cho đến lần dùng đầu tiên. File chữ bỏ dấu nằm cạnh `text`.
    pub fn new(text: PathBuf) -> Self {
        let folded = text.with_extension("idx");
        Self { text, folded, hasher: RandomState::new(), inner: Mutex::default() }
    }

    fn opened(&self) -> MutexGuard<'_, Inner> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.tried {
            // Không mở được (QCsearch khác đang giữ, đầy ổ đĩa) thì mọi file được đọc theo cách thường.
            *inner = self.load().unwrap_or_default();
            inner.tried = true;
        }
        inner
    }

    fn load(&self) -> io::Result<Inner> {
        if let Some(folder) = self.text.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let files = Files { text: open(&self.text)?, folded: open(&self.folded)? };
        let mut inner = Inner { folded_end: HEADER.len() as u64, ..Inner::default() };
        let size = files.folded.metadata()?.len();
        // Chữ bị bỏ qua nên bộ đệm nhỏ là đủ.
        let mut from = BufReader::with_capacity(4 << 10, &files.folded);
        let mut header = [0; HEADER.len()];
        if from.read_exact(&mut header).is_ok() && header == *HEADER {
            let mut bytes = Vec::new();
            while let Some(head) = next(&mut from, &mut bytes) {
                let len = (bytes.len() + head.folded_len as usize) as u32;
                let at = inner.folded_end;
                if at + u64::from(len) > size {
                    break;
                }
                from.seek_relative(i64::from(head.folded_len))?;
                inner.insert(self.hasher.hash_one(&bytes[FIXED..]), Place { at, len, stamp: head.stamp });
                inner.folded_end += u64::from(len);
                inner.text_end = inner.text_end.max(head.text_at.saturating_add(head.text_len.into()).min(MAX_TOTAL));
            }
        } else {
            files.folded.set_len(0)?;
            write_at(&files.folded, HEADER, 0)?;
        }
        // Phần sau đó là mục ghi dở, hoặc không còn đọc được.
        files.folded.set_len(inner.folded_end)?;
        if files.text.metadata()?.len() > inner.text_end {
            files.text.set_len(inner.text_end)?;
        }
        inner.files = Some(Arc::new(files));
        Ok(inner)
    }

    /// `None` nếu chưa nhớ file này, hoặc file đã đổi từ lúc đó. `buf` để dùng lại bộ nhớ giữa các lần gọi.
    pub fn look(&self, path: &[u8], stamp: Stamp, needle: &Finder, buf: &mut Vec<u8>) -> Option<Saved> {
        let (place, files) = {
            let mut inner = self.opened();
            let place = *inner.places.get(&self.hasher.hash_one(path)).filter(|p| p.stamp == stamp)?;
            if place.at + u64::from(place.len) > inner.folded_end - inner.folded_tail.len() as u64 {
                inner.flush();
            }
            (place, Arc::clone(inner.files.as_ref()?))
        };
        buf.resize(place.len as usize, 0);
        read_at(&files.folded, buf, place.at).ok()?;
        let (head, folded) = buf.split_at_checked(FIXED + path.len())?;
        if path_len(head) != path.len() || head[FIXED..] != *path {
            return None;
        }
        let head = Head::decode(head).filter(|h| h.stamp == stamp && checksum(folded) == h.folded_sum)?;
        let mut text = None;
        if needle.find(folded).is_some() {
            let mut bytes = vec![0; head.text_len as usize];
            read_at(&files.text, &mut bytes, head.text_at).ok()?;
            if checksum(&bytes) != head.text_sum {
                return None;
            }
            text = Some(String::from_utf8(bytes).ok()?);
        }
        Some(Saved { end: head.end, letters: head.letters, text })
    }

    pub fn has(&self, path: &[u8], stamp: Stamp) -> bool {
        self.opened().places.get(&self.hasher.hash_one(path)).is_some_and(|p| p.stamp == stamp)
    }

    /// Kết quả đọc và số chữ của một PDF đã nhớ.
    pub fn letters(&self, path: &[u8], stamp: Stamp) -> Option<(End, u32)> {
        // Chữ trong kho không bao giờ có ký tự này.
        self.look(path, stamp, &Finder::new("\0"), &mut Vec::new()).map(|s| (s.end, s.letters))
    }

    /// Bỏ các mục mà `keep` từ chối, và các mục đã bị thay nếu chúng chiếm nhiều chỗ. `go` trả về `false` thì thôi,
    /// kho giữ như cũ.
    pub fn tidy(&self, keep: impl Fn(&[u8]) -> bool, mut go: impl FnMut() -> bool) -> io::Result<()> {
        let mut inner = self.opened();
        inner.flush();
        let Some(files) = inner.files.clone() else { return Ok(()) };
        let mut places: Vec<Place> = inner.places.values().copied().collect();
        places.sort_unstable_by_key(|p| p.at);
        let (all, mut entry) = (places.len(), Vec::new());
        let mut kept = Vec::with_capacity(all);
        for place in places {
            if !go() {
                return Ok(());
            }
            entry.resize(FIXED, 0);
            read_at(&files.folded, &mut entry, place.at)?;
            let path = path_len(&entry).min(MAX_PATH);
            entry.resize(FIXED + path, 0);
            read_at(&files.folded, &mut entry[FIXED..], place.at + FIXED as u64)?;
            if Head::decode(&entry).is_some() && keep(&entry[FIXED..]) {
                kept.push((place, FIXED + path));
            }
        }
        if kept.len() == all && inner.dead <= inner.folded_end / WASTE {
            return Ok(());
        }
        let new = self.temporary();
        let written = copy(&files, &kept, &new, &mut go);
        drop(files);
        if !matches!(written, Ok(true)) {
            new.iter().for_each(|p| _ = std::fs::remove_file(p));
            return written.map(|_| ());
        }
        // File phải đóng thì mới thay được; lần dùng sau tự mở lại. Mất điện giữa hai lần đổi tên thì mã kiểm tra
        // không khớp nữa, và các file được đọc lại.
        *inner = Inner::default();
        let [text, folded] = &new;
        let done = patiently(|| std::fs::rename(text, &self.text));
        let done = done.and_then(|()| patiently(|| std::fs::rename(folded, &self.folded)));
        if done.is_err() {
            new.iter().for_each(|p| _ = std::fs::remove_file(p));
        }
        done
    }

    fn temporary(&self) -> [PathBuf; 2] {
        [self.text.with_extension("dat.tmp"), self.text.with_extension("idx.tmp")]
    }

    /// Nhớ trở lại sau [`Self::forget`].
    pub fn resume(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.files.is_none() {
            inner.tried = false;
        }
    }

    /// Quên hết, xóa mọi file, và không nhớ gì nữa cho đến khi gọi [`Self::resume`].
    pub fn forget(&self) -> io::Result<()> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        *inner = Inner { tried: true, ..Inner::default() };
        self.temporary().iter().for_each(|p| _ = std::fs::remove_file(p));
        // File này không xóa được thì file kia vẫn phải xóa.
        let done = remove(&self.text);
        done.and(remove(&self.folded))
    }

    /// Chữ quá dài hoặc kho đã đầy thì không nhớ.
    pub fn put(&self, path: &[u8], stamp: Stamp, document: &Document) {
        let (text, folded) = (document.text.plain.as_bytes(), document.text.folded.as_bytes());
        if text.len() > MAX_TEXT || path.len() > MAX_PATH {
            return;
        }
        let (text_sum, folded_sum) = (checksum(text), checksum(folded));
        let mut inner = self.opened();
        if inner.files.is_none() {
            return;
        }
        let head = Head {
            stamp,
            end: document.end,
            letters: document.letters,
            text_at: inner.text_end,
            text_len: text.len() as u32,
            text_sum,
            folded_len: folded.len() as u32,
            folded_sum,
        };
        let start = head.encode(path);
        let (text_len, len) = (text.len() as u64, (start.len() + folded.len()) as u64);
        if inner.text_end + text_len + inner.folded_end + len > MAX_TOTAL {
            return;
        }
        let at = inner.folded_end;
        inner.text_tail.extend(text);
        inner.folded_tail.extend(start);
        inner.folded_tail.extend(folded);
        inner.text_end += text_len;
        inner.folded_end += len;
        inner.insert(self.hasher.hash_one(path), Place { at, len: len as u32, stamp });
        if inner.text_tail.len() + inner.folded_tail.len() >= BATCH {
            inner.flush();
        }
    }

    /// Ghi ngay phần còn chờ ra đĩa và trả lại bộ nhớ.
    pub fn flush(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.flush();
        (inner.text_tail, inner.folded_tail) = Default::default();
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Chạy `f` ở mức ưu tiên thường. Ở chế độ nền, Windows hoãn mỗi lần ghi vài mili giây dù ổ đĩa đang rảnh: đo với kho
/// 180 MB, ghi hết 10 giây thay cho chưa tới 0,1 giây.
fn unhurried<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _normal = super::pdf::Normal::start();
    f()
}

fn remove(path: &Path) -> io::Result<()> {
    patiently(|| match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    })
}

/// Thử lại vài lần, vì lượt tìm đang chạy có thể còn đang đọc dở một mục.
fn patiently(mut f: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for _ in 0..5 {
        if f().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

/// Chép các mục, kèm độ dài phần đầu của chúng, sang hai file mới. `false` nếu `go` bảo thôi.
fn copy(files: &Files, kept: &[(Place, usize)], to: &[PathBuf; 2], go: &mut dyn FnMut() -> bool) -> io::Result<bool> {
    let [mut text, mut folded] = [BufWriter::new(File::create(&to[0])?), BufWriter::new(File::create(&to[1])?)];
    folded.write_all(HEADER)?;
    let (mut entry, mut bytes, mut text_at) = (Vec::new(), Vec::new(), 0);
    for (place, head_len) in kept {
        if !go() {
            return Ok(false);
        }
        entry.resize(place.len as usize, 0);
        read_at(&files.folded, &mut entry, place.at)?;
        let (head, rest) = entry.split_at(*head_len);
        let Some(old) = Head::decode(head) else { continue };
        bytes.resize(old.text_len as usize, 0);
        // Mục đã hỏng thì bỏ luôn.
        if read_at(&files.text, &mut bytes, old.text_at).is_err() || checksum(&bytes) != old.text_sum {
            continue;
        }
        text.write_all(&bytes)?;
        folded.write_all(&Head { text_at, ..old }.encode(&head[FIXED..]))?;
        folded.write_all(rest)?;
        text_at += bytes.len() as u64;
    }
    text.flush()?;
    folded.flush()?;
    Ok(true)
}

/// Phần đầu và đường dẫn của mục kế tiếp, để trong `bytes`. `None` nếu hết hoặc hỏng.
fn next(from: &mut impl Read, bytes: &mut Vec<u8>) -> Option<Head> {
    bytes.resize(FIXED, 0);
    from.read_exact(bytes).ok()?;
    let path = path_len(bytes);
    if path > MAX_PATH {
        return None;
    }
    bytes.resize(FIXED + path, 0);
    from.read_exact(&mut bytes[FIXED..]).ok()?;
    Head::decode(bytes)
}

/// Hai luồng tìm cùng đọc một file, nên không dùng vị trí chung của nó.
fn read_at(file: &File, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(file, buf, at);
        #[cfg(unix)]
        let read = std::os::unix::fs::FileExt::read_at(file, buf, at);
        match read? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => (buf, at) = (&mut buf[n..], at + n as u64),
        }
    }
    Ok(())
}

fn write_at(file: &File, mut buf: &[u8], mut at: u64) -> io::Result<()> {
    while !buf.is_empty() {
        #[cfg(windows)]
        let wrote = std::os::windows::fs::FileExt::seek_write(file, buf, at);
        #[cfg(unix)]
        let wrote = std::os::unix::fs::FileExt::write_at(file, buf, at);
        match wrote? {
            0 => return Err(io::ErrorKind::WriteZero.into()),
            n => (buf, at) = (&buf[n..], at + n as u64),
        }
    }
    Ok(())
}
