//! Lịch sử: các câu đã tìm và các mục đã mở. Chỉ lưu trên máy này.

use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;

use qc_core::rank::usage_boost;

pub const MAX_QUERIES: usize = 200;
pub const MAX_OPENED: usize = 500;
/// Dòng đầu của file, để nhận ra file lạ hoặc khác phiên bản.
const HEADER: &[u8] = b"QCsearch history 1";

/// Một thứ mở được.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// WTF-8.
    pub path: Vec<u8>,
    /// Tên hiển thị nếu là ứng dụng.
    pub app: Option<String>,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Opened {
    item: Item,
    count: u32,
    /// Giây tính từ 1/1/1970 UTC.
    last: u64,
}

/// Một dòng khi xem lại lịch sử.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Past {
    Query(String),
    /// Kèm lúc mở gần nhất.
    Opened(Item, u64),
}

/// Mới nhất đứng trước trong cả hai danh sách.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    queries: VecDeque<(String, u64)>,
    opened: VecDeque<Opened>,
}

impl History {
    /// Ghi lại việc mở `item` sau khi gõ `query` (rỗng nếu không gõ gì).
    pub fn add(&mut self, query: &str, item: Item, now: u64) {
        let query = query.trim();
        if !query.is_empty() {
            self.queries.retain(|(q, _)| q != query);
            self.queries.push_front((query.to_owned(), now));
            self.queries.truncate(MAX_QUERIES);
        }
        let old = self.opened.iter().position(|o| o.item.path == item.path).and_then(|i| self.opened.remove(i));
        let count = old.map_or(0, |o| o.count).saturating_add(1);
        self.opened.push_front(Opened { item, count, last: now });
        self.opened.truncate(MAX_OPENED);
    }

    pub fn remove(&mut self, past: &Past) {
        match past {
            Past::Query(query) => self.queries.retain(|(q, _)| q != query),
            Past::Opened(item, _) => self.opened.retain(|o| o.item.path != item.path),
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn is_empty(&self) -> bool {
        self.queries.is_empty() && self.opened.is_empty()
    }

    /// Mọi mục, mới nhất trước.
    pub fn recent(&self) -> Vec<Past> {
        let opened = self.opened.iter().map(|o| (o.last, Past::Opened(o.item.clone(), o.last)));
        let queries = self.queries.iter().map(|(q, time)| (*time, Past::Query(q.clone())));
        let mut all: Vec<_> = opened.chain(queries).collect();
        // Sắp xếp ổn định: cùng lúc thì mục đã mở đứng trên câu đã gõ.
        all.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
        all.into_iter().map(|(_, past)| past).collect()
    }

    /// Tối đa `most` mục mở gần nhất, mới nhất trước.
    pub fn opened(&self, apps_only: bool, most: usize) -> Vec<Past> {
        let wanted = self.opened.iter().filter(|o| !apps_only || o.item.app.is_some());
        wanted.take(most).map(|o| Past::Opened(o.item.clone(), o.last)).collect()
    }

    /// Điểm cộng khi xếp hạng, 0 nếu chưa từng mở.
    pub fn boost(&self, path: &[u8], now: u64) -> u16 {
        self.opened.iter().find(|o| o.item.path == path).map_or(0, |o| o.boost(now))
    }

    /// Các file hay mở kèm điểm cộng, để dịch vụ xếp hạng. Điểm cao trước.
    pub fn usage(&self, now: u64) -> Vec<(Vec<u8>, u16)> {
        let files = self.opened.iter().filter(|o| o.item.app.is_none());
        let mut list: Vec<_> = files.map(|o| (o.item.path.clone(), o.boost(now))).collect();
        list.sort_by_key(|(_, boost)| std::cmp::Reverse(*boost));
        list
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = HEADER.to_vec();
        out.push(b'\n');
        for (query, time) in &self.queries {
            line(&mut out, &[b"q", time.to_string().as_bytes(), query.as_bytes()]);
        }
        for Opened { item, count, last } in &self.opened {
            let (last, count) = (last.to_string(), count.to_string());
            let kind = match (&item.app, item.is_dir) {
                (Some(_), _) => "app",
                (None, true) => "dir",
                (None, false) => "file",
            };
            let name = item.app.as_deref().unwrap_or_default();
            let fields = [b"o", last.as_bytes(), count.as_bytes(), kind.as_bytes(), &item.path, name.as_bytes()];
            line(&mut out, &fields);
        }
        out
    }

    /// Dòng nào hỏng thì bỏ dòng đó; không phải file lịch sử thì trả về lịch sử trống.
    pub fn parse(data: &[u8]) -> Self {
        let mut out = Self::default();
        let mut lines = data.split(|b| *b == b'\n');
        if lines.next() != Some(HEADER) {
            return out;
        }
        for line in lines {
            let fields: Vec<Vec<u8>> = line.split(|b| *b == b'\t').map(unescape).collect();
            match fields.as_slice() {
                [kind, time, query] if kind == b"q" => {
                    if let (Some(time), Ok(query)) = (number(time), String::from_utf8(query.clone())) {
                        out.queries.push_back((query, time));
                    }
                }
                [kind, last, count, what, path, name] if kind == b"o" => {
                    let app = String::from_utf8(name.clone()).ok().filter(|_| what == b"app");
                    let item = Item { path: path.clone(), app, is_dir: what == b"dir" };
                    if let (Some(last), Some(count)) = (number(last), number(count)) {
                        out.opened.push_back(Opened { item, count, last });
                    }
                }
                _ => {}
            }
        }
        out.queries.truncate(MAX_QUERIES);
        out.opened.truncate(MAX_OPENED);
        out
    }
}

impl Opened {
    fn boost(&self, now: u64) -> u16 {
        usage_boost(self.count, now.saturating_sub(self.last))
    }
}

fn number<T: std::str::FromStr>(text: &[u8]) -> Option<T> {
    std::str::from_utf8(text).ok()?.parse().ok()
}

pub(crate) fn line(out: &mut Vec<u8>, fields: &[&[u8]]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(b'\t');
        }
        for b in *field {
            match b {
                b'\\' => out.extend(b"\\\\"),
                b'\t' => out.extend(b"\\t"),
                b'\n' => out.extend(b"\\n"),
                b => out.push(*b),
            }
        }
    }
    out.push(b'\n');
}

pub(crate) fn unescape(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut bytes = field.iter();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'\\' => match bytes.next() {
                Some(b't') => b'\t',
                Some(b'n') => b'\n',
                _ => b'\\',
            },
            b => *b,
        });
    }
    out
}

/// Không có file, không đọc được hoặc file hỏng thì bắt đầu lại từ đầu.
pub fn load(path: &Path) -> History {
    std::fs::read(path).map_or_else(|_| History::default(), |data| History::parse(&data))
}

/// Ghi file ở luồng nền. Hủy đối tượng này thì chờ ghi xong.
pub struct Saver {
    sender: Option<mpsc::Sender<Vec<u8>>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn new(path: PathBuf) -> Self {
        // Không ghi được (đầy ổ đĩa...) thì lịch sử vẫn dùng được đến khi thoát.
        Self::with(path, |path, data| _ = write(path, data))
    }

    /// Như [`Self::new`], ghi bằng `write`.
    pub fn with(path: PathBuf, write: impl Fn(&Path, &[u8]) + Send + 'static) -> Self {
        let (sender, wanted) = mpsc::channel::<Vec<u8>>();
        let thread = std::thread::spawn(move || {
            while let Ok(first) = wanted.recv() {
                let newest = wanted.try_iter().last().unwrap_or(first);
                write(&path, &newest);
            }
        });
        Self { sender: Some(sender), thread: Some(thread) }
    }

    pub fn save(&self, data: Vec<u8>) {
        if let Some(s) = &self.sender {
            _ = s.send(data);
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(t) = self.thread.take() {
            _ = t.join();
        }
    }
}

/// Ghi ra file tạm rồi đổi tên, để mất điện giữa chừng không làm hỏng bản cũ.
pub(crate) fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("tmp");
    std::fs::write(&new, data)?;
    std::fs::rename(new, path)
}
