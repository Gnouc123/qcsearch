//! Chấm điểm kết quả (SPEC mục 6.4).

use crate::text::{accent_form, tone_form};

/// Khớp đúng dấu đã gõ quan trọng hơn mọi tiêu chí khác.
pub(crate) const ACCENT: i32 = 8000;
const TIER: i32 = 1000;
/// Đủ để khớp hoàn toàn trong thư mục hệ thống vẫn đứng sau khớp đầu từ ở thư mục thường.
const NOISE: i32 = 2500;
const MAX_USAGE: f64 = 1500.0;

/// Điểm cộng cho mục hay mở và mới mở, từ 0 đến 1500.
pub fn usage_boost(opens: u32, seconds_since_last: u64) -> u16 {
    let opens = f64::from(opens);
    let days = seconds_since_last as f64 / 86_400.0;
    let recency = 0.25 + 0.75 / (1.0 + days / 14.0);
    (MAX_USAGE * opens / (opens + 3.0) * recency) as u16
}

fn is_separator(b: u8) -> bool {
    matches!(b, b' ' | b'_' | b'-' | b'.')
}

/// Đầu từ: đầu tên, hoặc ngay sau một ký tự ASCII không phải chữ, số.
fn at_word_start(name: &[u8], pos: usize) -> bool {
    pos == 0 || (name[pos - 1].is_ascii() && !name[pos - 1].is_ascii_alphanumeric())
}

/// Tên, có hoặc không tính đuôi file, có đúng bằng các từ đã gõ không.
/// Dấu cách và các dấu nối được coi như nhau.
fn equals_phrase(name: &[u8], phrase: &[u8]) -> bool {
    let Some((head, tail)) = name.split_at_checked(phrase.len()) else { return false };
    let whole = match tail {
        [] => true,
        [b'.', ext @ ..] => !head.is_empty() && !ext.contains(&b'.'),
        _ => false,
    };
    whole && head.iter().zip(phrase).all(|(a, b)| a == b || (is_separator(*a) && is_separator(*b)))
}

/// Phần chữ của một phương án truy vấn, chuẩn bị sẵn để chấm điểm.
pub(crate) struct Phrase<'q> {
    pub terms: Vec<memchr::memmem::Finder<'q>>,
    pub joined: Vec<u8>,
}

impl Phrase<'_> {
    /// Để đạt `floor`, tên không có điểm cộng phải bắt đầu bằng chữ đã gõ.
    pub fn needs_prefix(&self, floor: i32) -> bool {
        TIER < floor
    }

    /// `false` thì tên bắt đầu bằng `first` chắc chắn không bắt đầu bằng từ nào đã gõ.
    pub fn may_start_with(&self, first: u8) -> bool {
        let same = |b: &u8| *b == first || (is_separator(*b) && is_separator(first));
        self.terms.iter().any(|t| t.needle().first().is_some_and(same))
    }

    /// Điểm chưa tính dấu, hoặc `None` nếu chắc chắn thấp hơn `floor`.
    /// `name` là tên đã bỏ dấu và chứa mọi từ.
    pub fn score(&self, name: &[u8], boost: u16, floor: Option<i32>, noisy: impl FnOnce() -> bool) -> Option<i32> {
        let extra = i32::from(boost) - name.len().min(255) as i32;
        let hopeless = |tier: i32| floor.is_some_and(|f| tier * TIER + extra < f);
        // Chỉ xem một hai byte và độ dài; `equals_phrase` không thể đúng khi `whole` sai.
        let whole = name.len() == self.joined.len() || name.get(self.joined.len()) == Some(&b'.');
        let first = self.terms.iter().any(|t| name.first() == t.needle().first());
        if !whole && hopeless(1 + i32::from(first)) {
            return None;
        }
        // Thử phần rẻ trước: phần lớn mục khớp bị loại ngay tại đây khi truy vấn chỉ có 1-2 ký tự.
        let tier = if equals_phrase(name, &self.joined) {
            3
        } else {
            let prefix = self.terms.iter().any(|t| starts_with(name, t.needle()));
            let best = if prefix { 2 } else { 1 };
            if hopeless(best) {
                return None;
            }
            if self.terms.iter().all(|t| starts_some_word(name, t)) { best } else { 0 }
        };
        if hopeless(tier) {
            return None;
        }
        Some(tier * TIER + extra - if noisy() { NOISE } else { 0 })
    }
}

/// Như `name.starts_with(term)`, nhưng xem byte đầu trước: phần lớn tên bị loại ngay tại đó.
fn starts_with(name: &[u8], term: &[u8]) -> bool {
    name.first() == term.first() && name.starts_with(term)
}

fn starts_some_word(name: &[u8], term: &memchr::memmem::Finder) -> bool {
    if starts_with(name, term.needle()) {
        return true;
    }
    let mut from = 0;
    // Tìm chồng lấn: từ có thể bắt đầu ngay bên trong một chỗ khớp trước đó.
    while let Some(at) = term.find(&name[from..]) {
        if at_word_start(name, from + at) {
            return true;
        }
        from += at + 1;
    }
    false
}

/// Mọi từ có dấu trong truy vấn có xuất hiện đúng dấu trong tên gốc không.
pub(crate) fn accents_match(original: &[u8], accents: &[&crate::query::Accent]) -> bool {
    let original = String::from_utf8_lossy(original);
    let exact = accent_form(&original);
    let mut tone = None;
    accents
        .iter()
        .all(|a| exact.contains(&a.exact) || tone.get_or_insert_with(|| tone_form(&original)).contains(&a.tone))
}
