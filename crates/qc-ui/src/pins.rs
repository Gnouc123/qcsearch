//! Các mục ghim ở menu Start, chia theo nhóm. File chữ, mỗi dòng một mục, các cột cách nhau bằng tab.

use std::io;
use std::path::{Path, PathBuf};

use crate::format::split_path;
use crate::history::{Item, line, unescape};

const VERSION: &[u8] = b"phien-ban\t1";
/// Dòng cuối. Thiếu nó là file bị cắt giữa chừng.
const END: &[u8] = b"het";
/// Nhóm được tạo khi ghim mục đầu tiên mà chưa đặt tên nhóm.
pub const FIRST_GROUP: &str = "Đã ghim";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub item: Item,
    pub name: String,
    /// Các cột của bản mới hơn, giữ nguyên khi ghi lại.
    rest: Vec<Vec<u8>>,
}

impl Pin {
    pub fn new(item: Item) -> Self {
        let name = item.app.clone().unwrap_or_else(|| {
            let name = String::from_utf8_lossy(split_path(&item.path).0).into_owned();
            // Shortcut có đuôi .lnk mà Windows cũng không hiện.
            name.strip_suffix(".lnk").map(str::to_owned).unwrap_or(name)
        });
        Self { item, name, rest: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub pins: Vec<Pin>,
    /// Các dòng không hiểu được, giữ nguyên khi ghi lại.
    unknown: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pins {
    pub groups: Vec<Group>,
    unknown: Vec<Vec<u8>>,
}

impl Pins {
    /// Số mục của từng nhóm.
    pub fn sizes(&self) -> Vec<usize> {
        self.groups.iter().map(|g| g.pins.len()).collect()
    }

    /// Mọi mục, theo thứ tự trên lưới.
    pub fn all(&self) -> impl Iterator<Item = &Pin> {
        self.groups.iter().flat_map(|g| &g.pins)
    }

    pub fn len(&self) -> usize {
        self.all().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn position(&self, path: &[u8]) -> Option<usize> {
        self.all().position(|p| p.item.path == path)
    }

    /// Nhóm và chỗ trong nhóm của mục thứ `i`.
    pub fn find(&self, mut i: usize) -> Option<(usize, usize)> {
        for (g, group) in self.groups.iter().enumerate() {
            if i < group.pins.len() {
                return Some((g, i));
            }
            i -= group.pins.len();
        }
        None
    }

    /// Thêm nhóm, hoặc trả về nhóm đã có tên này.
    pub fn group(&mut self, name: &str) -> usize {
        let name = name.trim();
        self.groups.iter().position(|g| g.name == name).unwrap_or_else(|| {
            self.groups.push(Group { name: name.to_owned(), ..Group::default() });
            self.groups.len() - 1
        })
    }

    /// Ghim vào cuối nhóm. Mục đã ghim ở nơi khác thì được chuyển sang.
    pub fn add(&mut self, group: usize, item: Item) {
        let old = self.position(&item.path).and_then(|i| self.remove(i));
        if let Some(g) = self.groups.get_mut(group) {
            g.pins.push(old.unwrap_or_else(|| Pin::new(item)));
        }
    }

    pub fn remove(&mut self, i: usize) -> Option<Pin> {
        let (g, at) = self.find(i)?;
        Some(self.groups[g].pins.remove(at))
    }

    /// Đổi chỗ với mục bên cạnh trong cùng nhóm. Trả về chỗ mới trên lưới.
    pub fn shift(&mut self, i: usize, forward: bool) -> usize {
        let Some((g, at)) = self.find(i) else { return i };
        let to = if forward { at + 1 } else { at.wrapping_sub(1) };
        if to >= self.groups[g].pins.len() {
            return i;
        }
        self.groups[g].pins.swap(at, to);
        i + to - at
    }

    /// Đưa mục thứ `i` đến trước mục thứ `at` của `group`. Trả về chỗ mới trên lưới.
    pub fn move_to(&mut self, i: usize, group: usize, at: usize) -> usize {
        let Some((from, old)) = self.find(i).filter(|_| group < self.groups.len()) else { return i };
        // Nhấc mục ra thì các mục sau nó trong cùng nhóm lùi lại một chỗ.
        let at = if from == group && old < at { at - 1 } else { at };
        let pin = self.groups[from].pins.remove(old);
        let at = at.min(self.groups[group].pins.len());
        self.groups[group].pins.insert(at, pin);
        self.groups[..group].iter().map(|g| g.pins.len()).sum::<usize>() + at
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = VERSION.to_vec();
        out.push(b'\n');
        let raw = |out: &mut Vec<u8>, lines: &[Vec<u8>]| {
            for l in lines {
                out.extend(l);
                out.push(b'\n');
            }
        };
        raw(&mut out, &self.unknown);
        for g in &self.groups {
            line(&mut out, &[b"nhom", g.name.as_bytes()]);
            for Pin { item, name, rest } in &g.pins {
                let kind: &[u8] = match (&item.app, item.is_dir) {
                    (Some(_), _) => b"app",
                    (None, true) => b"thu-muc",
                    (None, false) => b"file",
                };
                let mut fields = vec![kind, &item.path, name.as_bytes()];
                fields.extend(rest.iter().map(Vec::as_slice));
                line(&mut out, &fields);
            }
            raw(&mut out, &g.unknown);
        }
        out.extend(END);
        out.push(b'\n');
        out
    }

    /// `None` nếu không phải file ghim, của bản mới hơn, hoặc bị cắt.
    pub fn parse(data: &[u8]) -> Option<Self> {
        // Notepad ghi lại thì mỗi dòng có thêm \r.
        let mut lines = data.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l));
        if lines.next()? != VERSION {
            return None;
        }
        let mut out = Self::default();
        for l in lines {
            if l == END {
                return Some(out);
            }
            if l.is_empty() {
                continue;
            }
            let fields: Vec<Vec<u8>> = l.split(|b| *b == b'\t').map(unescape).collect();
            let text = |f: &Vec<u8>| String::from_utf8(f.clone()).ok();
            match fields.as_slice() {
                [kind, name] if kind == b"nhom" && text(name).is_some() => {
                    out.groups.push(Group { name: text(name)?, ..Group::default() });
                    continue;
                }
                [kind, path, name, rest @ ..] if [&b"app"[..], b"file", b"thu-muc"].contains(&kind.as_slice()) => {
                    if let Some(name) = text(name) {
                        let app = (kind == b"app").then(|| name.clone());
                        let item = Item { path: path.clone(), app, is_dir: kind == b"thu-muc" };
                        if out.groups.is_empty() {
                            out.group(FIRST_GROUP);
                        }
                        let pins = &mut out.groups.last_mut()?.pins;
                        pins.push(Pin { item, name, rest: rest.to_vec() });
                        continue;
                    }
                }
                _ => {}
            }
            match out.groups.last_mut() {
                Some(g) => g.unknown.push(l.to_vec()),
                None => out.unknown.push(l.to_vec()),
            }
        }
        None
    }
}

fn backup(path: &Path) -> PathBuf {
    path.with_extension("bak")
}

/// Nơi cất file hỏng, để còn sửa tay được.
fn broken(path: &Path) -> PathBuf {
    path.with_file_name("ghim-hong.txt")
}

/// Cất file hiện tại đi, kể cả khi bây giờ đã đọc được.
pub fn set_aside(path: &Path) -> io::Result<()> {
    match std::fs::rename(path, broken(path)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Mọi file bảng ghim có thể đã tạo ra.
pub fn files(path: &Path) -> [PathBuf; 3] {
    [path.to_owned(), backup(path), broken(path)]
}

/// Bảng ghim và lời báo nếu có chuyện.
pub fn load(path: &Path) -> (Pins, Option<&'static str>) {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Pins::default(), None),
        // Đọc không được thì để trống; lúc ghi sẽ cất file này đi chứ không đè.
        Err(_) => Vec::new(),
    };
    if let Some(pins) = Pins::parse(&data) {
        return (pins, None);
    }
    match std::fs::read(backup(path)).ok().and_then(|d| Pins::parse(&d)) {
        Some(pins) => (pins, Some("File bảng ghim bị hỏng nên đang dùng bản lưu trước đó.")),
        None => (Pins::default(), Some("File bảng ghim bị hỏng nên chưa hiện được các mục đã ghim.")),
    }
}

/// Như [`write`], thử lại vài lần: phần mềm diệt virus hay sao lưu có thể đang mở file trong chốc lát.
pub fn write_patiently(path: &Path, data: &[u8]) -> io::Result<()> {
    for wait in [20, 100, 400] {
        if write(path, data).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
    }
    write(path, data)
}

/// Giữ bản trước ở `ghim.bak`, và không bao giờ ghi đè một file hỏng.
pub fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    if path.exists() {
        if std::fs::read(path).ok().and_then(|d| Pins::parse(&d)).is_some() {
            std::fs::copy(path, backup(path))?;
        } else {
            std::fs::rename(path, broken(path))?;
        }
    }
    crate::history::write(path, data)
}
