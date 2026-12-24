//! Tìm chữ gần giống khi câu tìm không có kết quả vì gõ sai.
//!
//! Quét mọi tên một lượt. Tên nào chứa đủ các chữ đã gõ, kể cả chữ chỉ gần giống, thì cho ra một cách sửa.
//! Vì vậy cách sửa nào cũng chắc chắn có kết quả.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use memchr::memmem::Finder;

use crate::engine::Ticket;
use crate::index::{EntryId, Index};
use crate::matcher::Plan;
use crate::names::letters;
use crate::query::TextTerm;
use crate::text::{accent_form, fold};

const BLOCK: usize = 8192;
/// Chữ dài hơn mức này không được sửa.
const MAX_WORD: usize = 32;
/// Số cách sửa nhiều nhất được nêu ra.
const MOST: usize = 3;

/// Mỗi lần thêm, bớt, đổi một chữ cái, hoặc đổi chỗ hai chữ cạnh nhau.
const EDIT: u32 = 4;
/// Người ta hiếm khi gõ sai chữ cái đầu.
const FIRST: u32 = 2;
/// Chữ đã gõ chỉ giống phần đầu của một chữ dài hơn.
const UNFINISHED: u32 = 1;
/// Cách sửa tốn hơn cách tốt nhất từ mức này thì không nêu.
const WORSE: u32 = EDIT;

/// Một cách sửa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Near {
    /// Các cặp: chữ đã gõ (bỏ dấu), chữ thay vào.
    pub words: Vec<(String, String)>,
    /// Càng nhỏ càng giống chữ đã gõ.
    cost: u32,
    /// Có bao nhiêu mục khớp, mục trong thư mục hệ thống được tính nhẹ hơn.
    weight: u64,
}

/// Gộp các cách sửa giống nhau (từ nhiều ổ) và giữ lại vài cách tốt nhất.
pub fn best(all: Vec<Near>) -> Vec<Near> {
    let mut out: Vec<Near> = Vec::new();
    for n in all {
        let same = |m: &&mut Near| {
            m.words.len() == n.words.len()
                && m.words.iter().zip(&n.words).all(|(a, b)| a.0 == b.0 && fold(&a.1) == fold(&b.1))
        };
        match out.iter_mut().find(same) {
            Some(m) => m.weight += n.weight,
            None => out.push(n),
        }
    }
    out.sort_by(|a, b| (a.cost, b.weight, &a.words).cmp(&(b.cost, a.weight, &b.words)));
    let limit = out.first().map_or(0, |n| n.cost + WORSE);
    out.retain(|n| n.cost < limit);
    out.truncate(MOST);
    out
}

struct Word<'q> {
    text: &'q [u8],
    finder: Finder<'q>,
    letters: u32,
    /// Số lỗi gõ được bỏ qua; 0 nghĩa là phải có đúng chữ này.
    most: usize,
}

/// Chữ thay cho một từ đã gõ; `None` nếu từ đó có sẵn trong tên. Chữ có dấu cách khi đã gõ dính hai từ.
type Fix = Option<Vec<u8>>;

struct Tally {
    cost: u32,
    weight: u64,
    /// Một mục khớp, để lấy lại dấu của chữ.
    sample: EntryId,
}

type Found = HashMap<Vec<Fix>, Tally>;

pub(crate) struct Search<'a> {
    index: &'a Index,
    words: Vec<Word<'a>>,
    filters: Plan<'a>,
    /// Người dùng có gõ dấu không. Có thì gợi ý cũng có dấu.
    accents: bool,
    next: AtomicUsize,
    cheapest: AtomicU32,
}

impl<'a> Search<'a> {
    /// `None` nếu không có chữ nào sửa được.
    pub fn new(index: &'a Index, terms: impl Iterator<Item = &'a TextTerm>, filters: Plan<'a>) -> Option<Self> {
        let mut accents = false;
        let words: Vec<Word> = terms
            .map(|t| {
                accents |= t.accent.is_some();
                let text = t.fold.as_bytes();
                // Số thường là ngày tháng hay mã số: sửa thành số khác là sai ý.
                let most = match text.len() {
                    _ if !text.iter().all(u8::is_ascii_lowercase) => 0,
                    3..=5 => 1,
                    6..=MAX_WORD => 2,
                    _ => 0,
                };
                Word { text, finder: Finder::new(text), letters: letters(text), most }
            })
            .collect();
        let (next, cheapest) = (AtomicUsize::new(0), AtomicU32::new(u32::MAX));
        words.iter().any(|w| w.most > 0).then_some(Self { index, words, filters, accents, next, cheapest })
    }

    /// `None` nếu bị hủy giữa chừng.
    pub fn run(&self, threads: usize, ticket: Option<&Ticket>) -> Option<Vec<Near>> {
        let mut all = std::thread::scope(|scope| {
            let others: Vec<_> = (1..threads).map(|_| scope.spawn(|| self.work(ticket))).collect();
            let mut all = self.work(ticket);
            for t in others {
                for (fixes, new) in t.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)) {
                    self.add(&mut all, fixes, new);
                }
            }
            all
        });
        if ticket.is_some_and(Ticket::is_cancelled) {
            return None;
        }
        let limit = self.cheapest.load(Ordering::Relaxed).saturating_add(WORSE);
        all.retain(|_, t| t.cost < limit);
        let near = |(fixes, t): (Vec<Fix>, Tally)| {
            let words = self.words.iter().zip(fixes).filter_map(|(w, fix)| {
                let old = String::from_utf8_lossy(w.text).into_owned();
                Some((old, self.spelled(&fix?, t.sample)))
            });
            Near { words: words.collect(), cost: t.cost, weight: t.weight }
        };
        // Chỉ những cách tốt nhất mới cần dựng lại chữ có dấu.
        let mut list: Vec<_> = all.into_iter().collect();
        list.sort_by(|(a, x), (b, y)| (x.cost, y.weight, a).cmp(&(y.cost, x.weight, b)));
        list.truncate(MOST);
        Some(list.into_iter().map(near).collect())
    }

    fn add(&self, all: &mut Found, fixes: Vec<Fix>, new: Tally) {
        all.entry(fixes)
            .and_modify(|t| {
                t.weight += new.weight;
                let better = |id| (self.index.has_marks(id), std::cmp::Reverse(id));
                t.sample = std::cmp::max_by_key(t.sample, new.sample, |id| better(*id));
            })
            .or_insert(new);
    }

    fn work(&self, ticket: Option<&Ticket>) -> Found {
        let mut found = Found::new();
        let names = self.index.names();
        loop {
            let start = self.next.fetch_add(1, Ordering::Relaxed) * BLOCK;
            if start >= self.index.capacity() || ticket.is_some_and(Ticket::is_cancelled) {
                return found;
            }
            let range = start as u32..(start + BLOCK).min(self.index.capacity()) as u32;
            for id in range.clone() {
                let have = names.letters(id as usize);
                if self.may_fit(have) && self.index.in_main(id) {
                    self.visit(id, names.fold(id as usize), have, &mut found);
                }
            }
            for (id, name) in self.index.moved_in(range) {
                let have = letters(name);
                if self.may_fit(have) {
                    self.visit(id, name, have, &mut found);
                }
            }
        }
    }

    /// Mỗi lỗi gõ chỉ làm mất nhiều nhất một chữ cái, nên phần lớn tên bị loại ngay tại đây.
    fn may_fit(&self, have: u32) -> bool {
        self.words.iter().all(|w| (w.letters & !have).count_ones() as usize <= w.most)
    }

    fn visit(&self, id: EntryId, name: &[u8], have: u32, found: &mut Found) {
        let limit = self.cheapest.load(Ordering::Relaxed).saturating_add(WORSE);
        let mut cost = 0;
        let mut fixes: Vec<Option<Match>> = Vec::with_capacity(self.words.len());
        for w in &self.words {
            if w.letters & !have == 0 && w.finder.find(name).is_some() {
                fixes.push(None);
                continue;
            }
            let Some(m) = nearest(w, name) else { return };
            cost += m.cost;
            if cost >= limit {
                return;
            }
            fixes.push(Some(m));
        }
        if cost == 0 || self.filters.filter(self.index, &mut [id], false).is_empty() {
            return;
        }
        self.cheapest.fetch_min(cost, Ordering::Relaxed);
        let weight = if self.index.is_noisy(id) { 1 } else { 16 };
        let fixes = fixes.into_iter().map(|m| m.map(|m| m.text(name))).collect();
        self.add(found, fixes, Tally { cost, weight, sample: id });
    }

    /// Chữ thay vào, có dấu như trong tên của `sample` nếu người dùng gõ có dấu.
    fn spelled(&self, fix: &[u8], sample: EntryId) -> String {
        let plain = String::from_utf8_lossy(fix).into_owned();
        if !self.accents {
            return plain;
        }
        let name = accent_form(&String::from_utf8_lossy(&self.index.name(sample)));
        let is_letter = |c: char| fold(c.encode_utf8(&mut [0; 4])).bytes().all(|b| b.is_ascii_lowercase());
        let words: Vec<&str> = name.split(|c| !is_letter(c)).collect();
        let accented = |part: &str| words.iter().find(|w| fold(w) == part).map_or(part.to_owned(), |w| (*w).to_owned());
        plain.split(' ').map(accented).collect::<Vec<_>>().join(" ")
    }
}

struct Match {
    cost: u32,
    first: Range<usize>,
    /// Có khi chữ đã gõ là hai từ dính liền.
    second: Option<Range<usize>>,
}

impl Match {
    fn text(self, name: &[u8]) -> Vec<u8> {
        let mut out = name[self.first].to_vec();
        if let Some(r) = self.second {
            out.push(b' ');
            out.extend_from_slice(&name[r]);
        }
        out
    }
}

/// Từ giống `w` nhất trong tên.
fn nearest(w: &Word, name: &[u8]) -> Option<Match> {
    if w.most == 0 {
        return None;
    }
    let mut best: Option<Match> = None;
    let mut before: Option<Range<usize>> = None;
    let mut at = 0;
    while at < name.len() {
        if !name[at].is_ascii_lowercase() {
            at += 1;
            continue;
        }
        let len = name[at..].iter().take_while(|b| b.is_ascii_lowercase()).count();
        let here = at..at + len;
        at = here.end;
        let joined = before.as_ref().is_some_and(|b| {
            b.len() + len == w.text.len()
                && name[b.clone()] == w.text[..b.len()]
                && w.text.ends_with(&name[here.clone()])
        });
        let limit = best.as_ref().map_or(u32::MAX, |m| m.cost);
        if joined && EDIT < limit {
            best = Some(Match { cost: EDIT, first: before.take()?, second: Some(here.clone()) });
        } else if let Some(cost) = cost(w, &name[here.clone()]).filter(|c| *c < limit) {
            best = Some(Match { cost, first: here.clone(), second: None });
        }
        before = Some(here);
    }
    best
}

fn cost(w: &Word, word: &[u8]) -> Option<u32> {
    // Chữ quá ngắn thì "gần giống" không nói lên điều gì.
    if word.len() < 2 || word.len() + w.most < w.text.len() {
        return None;
    }
    if (w.letters & !letters(word)).count_ones() as usize > w.most {
        return None;
    }
    // Chữ đang gõ dở chỉ xét khi đã đủ dài để không khớp bừa.
    let unfinished = w.text.len() >= 5 && word.len() <= MAX_WORD;
    if word.len() > w.text.len() + w.most && !unfinished {
        return None;
    }
    let first = if word[0] == w.text[0] { 0 } else { FIRST };
    let (whole, start) = distance(w.text, word, w.most);
    let whole = whole.map(|d| d as u32 * EDIT + first);
    let start = start.filter(|_| unfinished).map(|d| d as u32 * EDIT + first + UNFINISHED);
    whole.into_iter().chain(start).min()
}

/// Số lỗi gõ giữa `a` với cả `b`, và giữa `a` với phần đầu giống nhất của `b`. `None` nếu quá `most`.
fn distance(a: &[u8], b: &[u8], most: usize) -> (Option<usize>, Option<usize>) {
    let whole = b.len() <= a.len() + most;
    let b = &b[..b.len().min(a.len() + most)];
    let mut rows = [[0u8; MAX_WORD + 3]; 3];
    for (j, d) in rows[0][..=b.len()].iter_mut().enumerate() {
        *d = j as u8;
    }
    for i in 1..=a.len() {
        let (now, last, older) = (i % 3, (i + 2) % 3, (i + 1) % 3);
        rows[now][0] = i as u8;
        let mut least = i as u8;
        for j in 1..=b.len() {
            let change = u8::from(a[i - 1] != b[j - 1]);
            let mut d = (rows[last][j - 1] + change).min(rows[last][j] + 1).min(rows[now][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(rows[older][j - 2] + 1);
            }
            rows[now][j] = d;
            least = least.min(d);
        }
        if usize::from(least) > most {
            return (None, None);
        }
    }
    let row = &rows[a.len() % 3][..=b.len()];
    let fine = |d: u8| Some(usize::from(d)).filter(|d| *d <= most);
    (fine(row[b.len()]).filter(|_| whole), row.iter().copied().min().and_then(fine))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_mistakes_are_counted() {
        let whole = |a: &str, b: &str| distance(a.as_bytes(), b.as_bytes(), 2).0;
        assert_eq!(whole("dno", "don"), Some(1), "đổi chỗ hai chữ cạnh nhau");
        assert_eq!(whole("recieve", "receive"), Some(1));
        assert_eq!(whole("invoce", "invoice"), Some(1));
        assert_eq!(whole("invooice", "invoice"), Some(1));
        assert_eq!(whole("invoise", "invoice"), Some(1));
        assert_eq!(whole("abc", "abc"), Some(0));
        assert_eq!(whole("abcdef", "abxyef"), Some(2));
        assert_eq!(whole("abcdef", "uvwxyz"), None);
        assert_eq!(distance(b"windwo", b"windowsupdate", 2), (None, Some(1)));
    }
}
