//! Chữ cần tìm và việc tìm nó trong dòng chữ đọc dần từ file.

use std::ops::{ControlFlow, Range};

use qc_core::query::{Accent, MIN_CONTENT};
use qc_core::text::{accent_form, fold, tone_form};
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Tích đủ chừng này byte mới tìm một lần.
const CHUNK: usize = 256 << 10;
/// Phần cuối bộ đệm để dành cho lần sau: đủ chứa chữ dài nhất ô nhập cho phép và đoạn chữ xung quanh.
const TAIL: usize = 8 << 10;
/// Phần đã tìm nhưng còn giữ, để đoạn trích có chữ đứng trước.
const CONTEXT: usize = 512;
const BEFORE: usize = 30;
const AFTER: usize = 110;

pub struct Needle {
    fold: String,
    accent: Option<Accent>,
}

impl Needle {
    /// `None` nếu quá ngắn.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let plain = fold(&text);
        let exact = accent_form(&text);
        let accent = (exact != plain).then(|| Accent { tone: tone_form(&text), exact });
        (plain.chars().count() >= MIN_CONTENT).then_some(Self { fold: plain, accent })
    }

    /// `text` đã khớp khi bỏ dấu; người dùng có gõ dấu thì dấu cũng phải đúng.
    fn accents_match(&self, text: &str) -> bool {
        let Some(a) = &self.accent else { return true };
        if accent_form(text).contains(&a.exact) {
            return true;
        }
        let toned = tone_form(text);
        // Còn dấu thanh ngay sau thì đó là từ khác: "lô" không phải "lỗ".
        toned.match_indices(&a.tone).any(|(i, m)| !toned[i + m.len()..].starts_with(is_mark))
    }
}

fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Đoạn chữ quanh chỗ khớp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// Phần khớp trong `text`, tính theo byte.
    pub hit: Range<usize>,
}

pub struct Seeker<'n> {
    needle: &'n Needle,
    /// Chữ gốc; mọi khoảng trắng liền nhau đã gộp thành một dấu cách.
    buf: String,
    /// Chỗ khớp bắt đầu trước vị trí này đã xét rồi.
    fresh: usize,
    /// Đã bỏ bớt phần đầu của bộ đệm.
    cut: bool,
    found: Option<Snippet>,
}

impl<'n> Seeker<'n> {
    pub fn new(needle: &'n Needle) -> Self {
        Self { needle, buf: String::new(), fresh: 0, cut: false, found: None }
    }

    /// `Break` khi đã thấy.
    pub fn feed(&mut self, text: &str) -> ControlFlow<()> {
        // Chia nhỏ để bộ đệm không phình theo cỡ của `text`.
        let mut rest = text;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(rest.floor_char_boundary(CHUNK));
            self.push(now);
            if self.buf.len() >= CHUNK + TAIL {
                self.search(false);
                if self.found.is_some() {
                    return ControlFlow::Break(());
                }
            }
            rest = later;
        }
        ControlFlow::Continue(())
    }

    pub fn finish(mut self) -> Option<Snippet> {
        if self.found.is_none() {
            self.search(true);
        }
        self.found
    }

    fn push(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_whitespace() {
                if !self.buf.ends_with(' ') {
                    self.buf.push(' ');
                }
            } else if !matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{feff}') {
                self.buf.push(c);
            }
        }
    }

    fn search(&mut self, last: bool) {
        if !is_nfc(&self.buf) {
            // Phần đã xét được giữ ở dạng NFC nên `fresh` vẫn đúng.
            self.buf = self.buf.nfc().collect();
        }
        let end = if last { self.buf.len() } else { self.buf.floor_char_boundary(self.buf.len() - TAIL) };
        self.found = self.find(end);
        if self.found.is_none() && !last {
            let keep = self.buf.floor_char_boundary(end.saturating_sub(CONTEXT));
            self.buf.drain(..keep);
            self.fresh = end - keep;
            self.cut |= keep > 0;
        }
    }

    /// Chỗ khớp đầu tiên bắt đầu trong `fresh..end`.
    fn find(&self, end: usize) -> Option<Snippet> {
        let folded = fold(&self.buf);
        let mut places = Places { rest: self.buf.char_indices(), at: 0, folded: 0 };
        let mut from = 0;
        while let Some(i) = folded[from..].find(&self.needle.fold) {
            let at = from + i;
            let start = places.original(at);
            if start >= end {
                return None;
            }
            if start >= self.fresh {
                let stop = places.clone().original(at + self.needle.fold.len());
                if self.needle.accents_match(&self.buf[start..word_end(&self.buf, stop)]) {
                    return Some(self.snippet(start, stop));
                }
            }
            from = folded.ceil_char_boundary(at + 1);
        }
        None
    }

    fn snippet(&self, start: usize, stop: usize) -> Snippet {
        let head = &self.buf[..start];
        let mut from = head.char_indices().rev().nth(BEFORE).map_or(0, |(i, _)| i);
        if from > 0 || self.cut {
            // Bắt đầu ở đầu một từ, nếu có.
            from += head[from..].find(' ').map_or(0, |i| i + 1);
        }
        let to = self.buf[stop..].char_indices().nth(AFTER).map_or(self.buf.len(), |(i, _)| stop + i);
        let mut text = String::new();
        if from > 0 || self.cut {
            text.push('…');
        } else {
            from = self.buf.len() - self.buf.trim_start().len();
        }
        let from = from.min(start);
        let hit = text.len() + start - from..text.len() + stop - from;
        text += self.buf[from..to].trim_end();
        if to < self.buf.len() {
            text.push('…');
        }
        Snippet { text, hit }
    }
}

/// Cuối của từ chứa `at`, vì dấu thanh có thể nằm ở nguyên âm phía sau.
fn word_end(s: &str, at: usize) -> usize {
    s[at..].find(|c: char| !c.is_alphanumeric()).map_or(s.len(), |i| at + i)
}

/// Đổi vị trí trong bản bỏ dấu về vị trí trong bản gốc. Chỉ đi tới.
#[derive(Clone)]
struct Places<'a> {
    rest: std::str::CharIndices<'a>,
    /// Vị trí trong bản gốc và bản bỏ dấu.
    at: usize,
    folded: usize,
}

impl Places<'_> {
    fn original(&mut self, folded: usize) -> usize {
        while self.folded < folded {
            let Some((i, c)) = self.rest.next() else { break };
            self.at = i + c.len_utf8();
            // Bộ đệm đã là NFC nên bỏ dấu từng chữ cho kết quả như bỏ dấu cả đoạn.
            self.folded += if c.is_ascii() { 1 } else { fold(c.encode_utf8(&mut [0; 4])).len() };
        }
        self.at
    }
}
