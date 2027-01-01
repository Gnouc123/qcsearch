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
/// Trong chữ đọc từ ảnh, cứ chừng này chữ cái được sai một, nhưng không quá `MOST_ERRORS`.
const LETTERS_PER_ERROR: usize = 5;
const MOST_ERRORS: usize = 4;

/// Nối `text` vào `buf`, gộp mọi khoảng trắng liền nhau thành một dấu cách và bỏ các ký tự ẩn.
pub fn clean(text: &str, buf: &mut String) {
    for c in text.chars() {
        if c.is_whitespace() {
            if !buf.ends_with(' ') {
                buf.push(' ');
            }
        } else if !matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{feff}') {
            buf.push(c);
        }
    }
}

/// Đổi sang dạng NFC, nếu chưa phải.
fn compose(text: &mut String) {
    if !is_nfc(text) {
        *text = text.nfc().collect();
    }
}

/// Toàn bộ chữ của một file, ở dạng kho chữ cần: đã qua [`clean`], dạng NFC.
pub struct Text {
    pub plain: String,
    pub folded: String,
}

impl Text {
    /// `plain` đã qua [`clean`].
    pub fn new(mut plain: String) -> Self {
        compose(&mut plain);
        Self { folded: fold(&plain), plain }
    }
}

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

    /// Chữ cần tìm, đã bỏ dấu. File không có chữ này khi bỏ dấu thì chắc chắn không khớp.
    pub fn folded(&self) -> &str {
        &self.fold
    }

    /// Tìm trong chữ nhận dạng từ ảnh: không xét dấu, và cho phép sai vài chữ cái vì ảnh hay bị đọc nhầm
    /// ("người" thành "nguroi"). Chữ số thì phải đúng.
    pub fn look_in_picture(&self, text: &str) -> Option<Snippet> {
        let plain = Self { fold: self.fold.clone(), accent: None };
        let mut seeker = Seeker::new(&plain);
        _ = seeker.feed(text);
        if seeker.found.is_none() {
            seeker.search(true);
        }
        if seeker.found.is_some() {
            return seeker.found;
        }
        let letters: Vec<char> = self.fold.chars().collect();
        let errors = (letters.iter().filter(|c| c.is_alphabetic()).count() / LETTERS_PER_ERROR).min(MOST_ERRORS);
        // Đã bị cắt bớt thì phần đầu không còn; trang chữ dài cỡ đó không có trong thực tế.
        if errors == 0 || seeker.cut {
            return None;
        }
        // Mỗi chữ đã bỏ dấu, kèm chỗ bắt đầu và kết thúc của chữ gốc.
        let mut places = Vec::with_capacity(seeker.buf.len());
        for (i, c) in seeker.buf.char_indices() {
            places.extend(fold(c.encode_utf8(&mut [0; 4])).chars().map(|f| (f, i, i + c.len_utf8())));
        }
        let (from, to) = closest(&letters, &places.iter().map(|p| p.0).collect::<Vec<_>>(), errors)?;
        Some(seeker.snippet(places[from].1, places[to - 1].2))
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
    /// Phần đã bỏ khỏi bộ đệm, để trả lại toàn bộ chữ của file. `None` nếu không cần hoặc quá dài.
    past: Option<String>,
    room: usize,
    /// Bản bỏ dấu của bộ đệm ở lần tìm cuối.
    folded: String,
}

impl<'n> Seeker<'n> {
    pub fn new(needle: &'n Needle) -> Self {
        Self {
            needle,
            buf: String::new(),
            fresh: 0,
            cut: false,
            found: None,
            past: None,
            room: 0,
            folded: String::new(),
        }
    }

    /// Giữ lại toàn bộ chữ cho [`Self::finish_with_text`], nếu không dài quá `room`.
    pub fn keep(mut self, room: usize) -> Self {
        (self.past, self.room) = (Some(String::new()), room);
        self
    }

    /// `Break` khi đã thấy.
    pub fn feed(&mut self, text: &str) -> ControlFlow<()> {
        // Chia nhỏ để bộ đệm không phình theo cỡ của `text`.
        let mut rest = text;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(rest.floor_char_boundary(CHUNK));
            clean(now, &mut self.buf);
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

    pub fn finish(self) -> Option<Snippet> {
        self.finish_with_text().0
    }

    /// Kèm toàn bộ chữ đã đưa vào, ở dạng kho chữ cần.
    pub fn finish_with_text(mut self) -> (Option<Snippet>, Option<Text>) {
        if self.found.is_none() {
            self.search(true);
        }
        let Some(mut text) = self.past.filter(|p| p.len() + self.buf.len() <= self.room) else {
            return (self.found, None);
        };
        // Hầu hết file nằm gọn trong bộ đệm.
        let text = if text.is_empty() {
            Text { plain: self.buf, folded: self.folded }
        } else {
            text += &self.buf;
            Text::new(text)
        };
        (self.found, Some(text))
    }

    fn search(&mut self, last: bool) {
        // Phần đã xét được giữ ở dạng NFC nên `fresh` vẫn đúng.
        compose(&mut self.buf);
        let end = if last { self.buf.len() } else { self.buf.floor_char_boundary(self.buf.len() - TAIL) };
        let folded = fold(&self.buf);
        self.found = self.find(&folded, end);
        self.folded = folded;
        if self.found.is_none() && !last {
            let keep = self.buf.floor_char_boundary(end.saturating_sub(CONTEXT));
            match &mut self.past {
                Some(past) if past.len() + keep <= self.room => past.push_str(&self.buf[..keep]),
                past => *past = None,
            }
            self.buf.drain(..keep);
            self.fresh = end - keep;
            self.cut |= keep > 0;
        }
    }

    /// Chỗ khớp đầu tiên bắt đầu trong `fresh..end`.
    fn find(&self, folded: &str, end: usize) -> Option<Snippet> {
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

/// Đoạn đầu tiên trong `text` giống `needle` với ít lỗi nhất, không quá `most` lỗi (thêm, bớt hoặc sai một chữ).
/// Mọi chữ số trong `needle` phải có đúng trong đoạn đó.
fn closest(needle: &[char], text: &[char], most: usize) -> Option<(usize, usize)> {
    const NEVER: usize = usize::MAX / 2;
    // Bỏ hoặc đổi một chữ số là không được.
    let cost = |c: char| if c.is_ascii_digit() { NEVER } else { 1 };
    // Ở hàng i: số lỗi ít nhất để i chữ đầu của `needle` khớp với đoạn kết thúc tại đây, và chỗ bắt đầu đoạn đó.
    let mut column: Vec<(usize, usize)> = vec![(0, 0)];
    for (i, c) in needle.iter().enumerate() {
        column.push(((column[i].0 + cost(*c)).min(NEVER), 0));
    }
    let mut best: Option<(usize, usize, usize)> = None;
    for (at, t) in text.iter().enumerate() {
        let mut corner = std::mem::replace(&mut column[0], (0, at + 1));
        for (i, c) in needle.iter().enumerate() {
            let change = if c == t { 0 } else { cost(*c).max(cost(*t)) };
            let swapped = (corner.0 + change, corner.1);
            let skipped = (column[i].0 + cost(*c), column[i].1);
            let extra = (column[i + 1].0 + cost(*t), column[i + 1].1);
            corner = column[i + 1];
            let (errors, start) = swapped.min(skipped).min(extra);
            column[i + 1] = (errors.min(NEVER), start);
        }
        let (errors, start) = column[needle.len()];
        if errors <= most && start <= at && best.is_none_or(|b| errors < b.0) {
            best = Some((errors, start, at + 1));
        }
    }
    best.map(|(_, start, end)| (start, end))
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
