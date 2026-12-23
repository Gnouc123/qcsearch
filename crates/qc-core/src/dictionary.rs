//! Từ điển Anh-Việt và Việt-Anh ngoại tuyến (SPEC mục 10.5).
//!
//! File nhị phân gồm: chữ ký, số mục (u32), vị trí của từng mục (u32, thừa một để biết chỗ kết thúc), rồi các mục
//! xếp theo khóa. Mỗi mục: một byte chiều tra, khóa (chữ đã bỏ dấu), số 0, rồi nguyên văn trong file nguồn.
//! File chỉ được đọc đúng chỗ cần, nên ánh xạ vào bộ nhớ thì gần như không tốn RAM.

use crate::text::{fold, tone_form};

const MAGIC: &[u8; 8] = b"QCTD0001";
const HEADER: usize = MAGIC.len() + 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Vietnamese,
}

/// Từ tìm được giống chữ đã gõ đến đâu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fit {
    Exact,
    /// Chỉ khác dấu.
    Accents,
    /// Dài hơn, bắt đầu bằng chữ đã gõ.
    Longer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub fit: Fit,
    /// Tiếng của từ cần tra; nghĩa ở tiếng kia.
    pub from: Language,
    pub word: String,
    /// Phiên âm, có thể trống.
    pub sound: String,
    pub senses: Vec<Sense>,
}

/// Một nghĩa. Phần nào không có thì trống.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sense {
    /// Từ loại, bằng tiếng Việt.
    pub kind: String,
    /// Thành ngữ mang nghĩa này.
    pub phrase: String,
    pub meaning: String,
    pub example: String,
    /// Từ gốc cần xem, ví dụ `went` thì xem `go`.
    pub see: String,
}

fn key_of(word: &str) -> String {
    fold(word).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Tạo file nhị phân từ hai file chữ trong thư mục `tu-dien`.
pub fn build(english: &str, vietnamese: &str) -> Vec<u8> {
    let mut entries = Vec::new();
    for (side, text) in [(0u8, english), (1, vietnamese)] {
        for entry in text.strip_prefix('@').unwrap_or(text).split("\n@") {
            let word = entry.split(['\t', '\n']).next().unwrap_or_default();
            entries.push((key_of(word), side, entry.trim_end()));
        }
    }
    // Sắp xếp ổn định: các mục cùng từ giữ thứ tự trong file nguồn.
    entries.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let mut out = MAGIC.to_vec();
    out.extend((entries.len() as u32).to_le_bytes());
    let mut at = HEADER + (entries.len() + 1) * 4;
    for (key, _, entry) in &entries {
        out.extend((at as u32).to_le_bytes());
        at += 1 + key.len() + 1 + entry.len();
    }
    out.extend((at as u32).to_le_bytes());
    for (key, side, entry) in &entries {
        out.push(*side);
        out.extend(key.as_bytes());
        out.push(0);
        out.extend(entry.as_bytes());
    }
    out
}

pub struct Dictionary<T> {
    data: T,
    count: usize,
}

impl<T: AsRef<[u8]>> Dictionary<T> {
    /// `None` nếu không phải file từ điển của phiên bản này. File hỏng một phần thì chỉ mất các mục hỏng.
    pub fn new(data: T) -> Option<Self> {
        let bytes = data.as_ref();
        let count = u32::from_le_bytes(bytes.strip_prefix(MAGIC)?.first_chunk().copied()?) as usize;
        let table = count.checked_add(1)?.checked_mul(4)?.checked_add(HEADER)?;
        (table <= bytes.len()).then_some(Self { data, count })
    }

    /// Chiều tra, khóa và nguyên văn của mục thứ `i`.
    fn raw(&self, i: usize) -> Option<(u8, &[u8], &[u8])> {
        let bytes = self.data.as_ref();
        let position = |i: usize| {
            let at = HEADER + i * 4;
            Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
        };
        let entry = bytes.get(position(i)?..position(i + 1)?)?;
        let (side, rest) = entry.split_first()?;
        let end = memchr::memchr(0, rest)?;
        Some((*side, &rest[..end], &rest[end + 1..]))
    }

    /// Các mục trùng với `text`, đúng dấu đứng trước, rồi đến các từ dài hơn bắt đầu bằng `text`.
    pub fn find(&self, text: &str, limit: usize) -> Vec<Entry> {
        let key = key_of(text);
        if key.is_empty() {
            return Vec::new();
        }
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.raw(middle).is_some_and(|(_, k, _)| k < key.as_bytes()) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let typed = tone_form(text.trim()).split_whitespace().collect::<Vec<_>>().join(" ");
        let mut found = Vec::new();
        for (side, k, body) in (low..self.count).map_while(|i| self.raw(i)) {
            let same = k == key.as_bytes();
            if !same && (!k.starts_with(key.as_bytes()) || found.len() >= limit) {
                break;
            }
            let mut entry = read(side, body);
            if same {
                entry.fit = if tone_form(&entry.word) == typed { Fit::Exact } else { Fit::Accents };
            }
            found.push(entry);
        }
        // Sắp xếp ổn định: trong mỗi nhóm giữ thứ tự của file.
        found.sort_by_key(|e| e.fit);
        found.truncate(limit);
        found
    }
}

fn read(side: u8, body: &[u8]) -> Entry {
    let body = String::from_utf8_lossy(body);
    let (head, rest) = body.split_once('\n').unwrap_or((&body, ""));
    let (word, sound) = head.split_once('\t').unwrap_or((head, ""));
    let mut entry = Entry {
        fit: Fit::Longer,
        from: if side == 0 { Language::English } else { Language::Vietnamese },
        word: word.into(),
        sound: sound.into(),
        senses: Vec::new(),
    };
    let (mut kind, mut phrase) = (String::new(), String::new());
    for line in rest.lines() {
        let mut chars = line.chars();
        let mark = chars.next().unwrap_or(' ');
        let text = chars.as_str().trim();
        match mark {
            '*' => {
                if let Some(base) = text.strip_prefix("xem ") {
                    entry.senses.push(Sense { meaning: text.into(), see: base.trim().into(), ..Sense::default() });
                } else {
                    kind = in_vietnamese(text).into();
                }
                phrase.clear();
            }
            '!' => {
                text.clone_into(&mut phrase);
                kind.clear();
            }
            '-' => entry.senses.push(Sense {
                kind: kind.clone(),
                phrase: phrase.clone(),
                meaning: text.into(),
                ..Sense::default()
            }),
            '=' => {
                if let Some(s) = entry.senses.last_mut().filter(|s| s.example.is_empty()) {
                    s.example = match text.split_once('+') {
                        Some((a, b)) => format!("{}: {}", a.trim(), b.trim()),
                        None => text.into(),
                    };
                }
            }
            // Dòng không có dấu đầu dòng là phần tiếp theo của nghĩa trước.
            _ if mark.is_alphanumeric() || mark == '(' => {
                if let Some(s) = entry.senses.last_mut() {
                    s.meaning += " ";
                    s.meaning += line.trim();
                }
            }
            _ => {}
        }
    }
    entry.senses.retain(|s| !s.meaning.is_empty());
    entry
}

/// Phần Việt-Anh ghi từ loại bằng tiếng Anh.
fn in_vietnamese(kind: &str) -> &str {
    match kind.trim_end_matches('.') {
        "noun" | "n" => "danh từ",
        "verb" | "v" => "động từ",
        "adj" | "adjective" => "tính từ",
        "adv" | "adverb" => "phó từ",
        "pron" | "pronoun" => "đại từ",
        "conj" | "conjunction" => "liên từ",
        "prep" | "preposition" => "giới từ",
        "excl" | "interj" | "exclamation" => "thán từ",
        _ => kind,
    }
}
