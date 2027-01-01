//! Các biểu tượng của ứng dụng: cái nào nằm trên thanh, cái nào trong ngăn ẩn, theo thứ tự nào.

use crate::glyph::Glyph;
use crate::tray_message::{Change, Id, Message};

#[derive(Debug, Clone)]
pub struct Icon {
    pub id: Id,
    /// Tên để nhớ chỗ qua các lần mở máy.
    pub key: String,
    /// Tiến trình tạo ra nó.
    pub process: u32,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    /// Ứng dụng tự ẩn nó.
    pub hidden: bool,
    pub glyph: Option<Glyph>,
}

/// Chủ của một biểu tượng, hỏi Windows khi gặp lần đầu.
pub struct Owner {
    pub process: u32,
    /// Tên file chương trình.
    pub program: String,
}

/// Nhiều hơn thế là có chương trình tạo biểu tượng liên tục; không để nó làm thanh phình ra.
const MOST_ICONS: usize = 100;
const MOST_PLACES: usize = 300;

#[derive(Debug, Default)]
pub struct Shelf {
    icons: Vec<Icon>,
    /// Chỗ đã nhớ: tên và có nằm trên thanh không. Giữ cả ứng dụng đang không chạy.
    places: Vec<(String, bool)>,
}

/// Biểu tượng loa, mạng, pin của chính Windows; thanh đã tự có.
fn is_ours_already(guid: u128) -> bool {
    // {7820AE73-23E3-4229-82C1-E41CB67D5B9C}, ...74-, ...75-: byte đầu của GUID nằm ở hàng thấp nhất.
    const FIRST: u128 = 0x9C5B_7DB6_1CE4_C182_4229_23E3_7820_AE73;
    (FIRST..FIRST + 3).contains(&guid)
}

fn key_of(id: &Id, program: &str) -> String {
    if id.guid != 0 { format!("{program}|{:032x}", id.guid) } else { format!("{program}|{}", id.number) }
}

impl Shelf {
    /// Đọc chỗ đã nhớ. Dòng hỏng thì bỏ riêng dòng đó.
    pub fn load(text: &str) -> Self {
        let places = text.lines().filter_map(|line| {
            let (how, key) = line.split_once('\t')?;
            let shown = match how {
                "hien" => true,
                "an" => false,
                _ => return None,
            };
            (!key.is_empty()).then(|| (key.to_owned(), shown))
        });
        Self { icons: Vec::new(), places: places.take(MOST_PLACES).collect() }
    }

    pub fn save(&self) -> String {
        self.places.iter().map(|(key, shown)| format!("{}\t{key}\n", if *shown { "hien" } else { "an" })).collect()
    }

    /// Làm theo một gói. `owner` cho biết ai tạo cửa sổ này, `glyph` đổi mã hình thành hình.
    /// Trả về đúng nếu danh sách có đổi.
    pub fn apply(
        &mut self,
        message: Message,
        owner: impl FnOnce(u32) -> Option<Owner>,
        glyph: impl FnOnce(u32) -> Option<Glyph>,
    ) -> bool {
        match message {
            Message::Add(id, change) | Message::Modify(id, change) => self.upsert(id, change, owner, glyph),
            Message::Delete(id) => {
                let before = self.icons.len();
                self.icons.retain(|i| i.id != id);
                self.icons.len() != before
            }
            Message::Version(id, version) => {
                if let Some(i) = self.icons.iter_mut().find(|i| i.id == id) {
                    i.version = version;
                }
                false
            }
            Message::Focus(_) => false,
        }
    }

    fn upsert(
        &mut self,
        id: Id,
        change: Change,
        owner: impl FnOnce(u32) -> Option<Owner>,
        glyph: impl FnOnce(u32) -> Option<Glyph>,
    ) -> bool {
        if is_ours_already(id.guid) {
            return false;
        }
        let (at, new) = match self.icons.iter().position(|i| i.id == id) {
            Some(at) => (at, false),
            // Sửa một biểu tượng chưa từng thấy: nó có từ trước khi thanh chạy.
            None => {
                if self.icons.len() >= MOST_ICONS {
                    return false;
                }
                let Some(owner) = owner(id.window) else { return false };
                let key = key_of(&id, &owner.program);
                if self.places.iter().all(|(k, _)| *k != key) {
                    if self.places.len() >= MOST_PLACES {
                        let unused = self.places.iter().position(|(k, _)| self.icons.iter().all(|i| i.key != *k));
                        self.places.remove(unused.unwrap_or(0));
                    }
                    self.places.push((key.clone(), true));
                }
                self.icons.push(Icon {
                    id,
                    key,
                    process: owner.process,
                    callback: 0,
                    version: 0,
                    tip: String::new(),
                    hidden: false,
                    glyph: None,
                });
                (self.icons.len() - 1, true)
            }
        };
        let icon = &mut self.icons[at];
        // Ứng dụng khởi động lại có thể dùng lại GUID với cửa sổ khác.
        icon.id = id;
        let mut changed = new;
        if let Some(c) = change.callback {
            icon.callback = c;
        }
        if let Some(t) = change.tip {
            icon.tip = t;
        }
        if let Some(h) = change.hidden {
            changed |= icon.hidden != h;
            icon.hidden = h;
        }
        if let Some(handle) = change.icon {
            let new = if handle == 0 { None } else { glyph(handle) };
            changed |= icon.glyph != new;
            icon.glyph = new;
        }
        changed
    }

    /// Bỏ các biểu tượng mà cửa sổ của nó không còn. Trả về đúng nếu có bỏ.
    pub fn sweep(&mut self, exists: impl Fn(u32) -> bool) -> bool {
        let before = self.icons.len();
        self.icons.retain(|i| exists(i.id.window));
        self.icons.len() != before
    }

    /// Các biểu tượng nằm trên thanh (`true`) hoặc trong ngăn ẩn (`false`), theo thứ tự đã nhớ.
    pub fn list(&self, shown: bool) -> Vec<&Icon> {
        let places = self.places.iter().filter(|(_, s)| *s == shown);
        places.flat_map(|(key, _)| self.icons.iter().filter(move |i| i.key == *key && !i.hidden)).collect()
    }

    pub fn find(&self, id: &Id) -> Option<&Icon> {
        self.icons.iter().find(|i| i.id == *id)
    }

    /// Dời `id` tới trước biểu tượng thứ `to` trên thanh hoặc trong ngăn. Trả về đúng nếu có đổi.
    pub fn place(&mut self, id: &Id, shown: bool, to: usize) -> bool {
        let Some(key) = self.find(id).map(|i| i.key.clone()) else { return false };
        // Cùng một chương trình có thể có hai biểu tượng trùng tên; chúng đi chung.
        let after = self.list(shown).get(to).map(|i| i.key.clone());
        if after.as_ref() == Some(&key) {
            return false;
        }
        let before = self.places.clone();
        self.places.retain(|(k, _)| *k != key);
        let at = after.and_then(|a| self.places.iter().position(|(k, _)| *k == a));
        self.places.insert(at.unwrap_or(self.places.len()), (key, shown));
        self.places != before
    }
}
