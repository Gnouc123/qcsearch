//! Biên dịch truy vấn thành các phép thử chạy nhanh trên chỉ mục.

use memchr::memmem::Finder;

use crate::index::{EntryId, Index};
use crate::names::{has_own_bit, keep, letters};
use crate::query::{Accent, Atom, Kind, PathFilter, Test, last_extension, pack};
use crate::rank::{ACCENT, Phrase, accents_match};

/// Tập thư mục, mỗi thư mục một bit.
pub(crate) struct DirSet(Vec<u64>);

impl DirSet {
    fn contains(&self, id: EntryId) -> bool {
        self.0.get(id as usize / 64).is_some_and(|w| w >> (id % 64) & 1 == 1)
    }
}

/// Các thư mục nằm trong (hoặc chính là) đường dẫn cần lọc.
pub(crate) fn dirs_in_path(ix: &Index, filter: &PathFilter) -> DirSet {
    let parts: Vec<&[u8]> = filter.parts.iter().map(|p| p.as_bytes()).collect();
    // Trạng thái: số phần đầu của đường dẫn đã khớp; `full` là đã nằm trong đường dẫn.
    let full = u8::try_from(parts.len()).ok().filter(|n| *n < crate::index::MAX_STATE);
    let mut set = DirSet(vec![0; ix.capacity().div_ceil(64)]);
    let Some(full) = full else { return set };
    let states = ix.propagate(|id, above| {
        if above == full {
            full
        } else if filter.absolute {
            let level_ok = ix.is_root(id) || above > 0;
            if level_ok && ix.fold(id) == parts[usize::from(above)] { above + 1 } else { 0 }
        } else if ends_chain(ix, id, &parts) {
            full
        } else {
            0
        }
    });
    for (id, state) in states.iter().enumerate() {
        if *state == full {
            set.0[id / 64] |= 1 << (id % 64);
        }
    }
    set
}

/// Đường dẫn của thư mục `id` có chứa `a\b\c` với phần cuối nằm ở chính `id` không.
fn ends_chain(ix: &Index, id: EntryId, parts: &[&[u8]]) -> bool {
    let last = parts.len() - 1;
    let mut at = id;
    for (i, part) in parts.iter().enumerate().rev() {
        let name = ix.fold(at);
        let ok = match (i == 0, i == last) {
            (true, true) => memchr::memmem::find(name, part).is_some(),
            (true, false) => name.ends_with(part),
            (false, true) => name.starts_with(part),
            (false, false) => name == *part,
        };
        if !ok {
            return false;
        }
        if i > 0 {
            match ix.parent(at) {
                Some(p) if p != at => at = p,
                _ => return false,
            }
        }
    }
    true
}

enum Check<'q> {
    Text(Box<Finder<'q>>),
    /// Chữ chỉ có một ký tự có bit riêng: xem bit thay vì đọc tên.
    Letter(u8),
    Wildcard(&'q [u8]),
    /// Mẫu dạng `*chữ*`: chỉ cần có chữ đó trong tên.
    Contains(&'q [u8]),
    Ext(Extensions<'q>),
    Folder,
    Kind(Kind),
    Size {
        min: u64,
        max: u64,
    },
    Date {
        from: i64,
        to: i64,
    },
    Path(&'q DirSet),
}

impl Check<'_> {
    /// Giữ lại các mục mà điều kiện cho kết quả khác `negated`. Chỉ đọc tên khi cần.
    fn filter<'i>(&self, ix: &Index, negated: bool, ids: &'i mut [EntryId]) -> &'i mut [EntryId] {
        match self {
            Check::Text(f) => keep(ids, |id| f.find(ix.fold(id)).is_some() != negated),
            Check::Letter(b) => {
                let bit = letters(&[*b]);
                let has = |id| {
                    if ix.in_main(id) { ix.names().letters(id as usize) & bit != 0 } else { ix.fold(id).contains(b) }
                };
                keep(ids, |id| has(id) != negated)
            }
            Check::Wildcard(p) => keep(ids, |id| wildcard(p, ix.fold(id)) != negated),
            Check::Contains(s) => keep(ids, |id| memchr::memmem::find(ix.fold(id), s).is_some() != negated),
            Check::Ext(list) => keep(ids, |id| (!ix.is_dir(id) && list.contains_extension_of(ix.fold(id))) != negated),
            Check::Folder => keep(ids, |id| ix.is_dir(id) != negated),
            Check::Kind(kind) => keep(ids, |id| ix.is_kind(id, *kind) != negated),
            Check::Size { min, max } => {
                keep(ids, |id| (!ix.is_dir(id) & (*min..=*max).contains(&ix.size(id))) != negated)
            }
            Check::Date { from, to } => keep(ids, |id| (*from..*to).contains(&i64::from(ix.mtime(id))) != negated),
            Check::Path(dirs) => keep(ids, |id| ix.parent(id).is_some_and(|p| p != id && dirs.contains(p)) != negated),
        }
    }
}

/// Danh sách đuôi file. Đuôi ngắn được gói vào một số `u64` để so rất nhanh.
struct Extensions<'q> {
    short: Vec<u64>,
    /// Lọc nhanh: bit `bucket(x)` bật khi `short` có thể chứa `x`.
    buckets: u64,
    long: Vec<&'q [u8]>,
}

impl<'q> Extensions<'q> {
    fn new(list: impl Iterator<Item = &'q str>) -> Self {
        let mut out = Self { short: Vec::new(), buckets: 0, long: Vec::new() };
        for ext in list.map(str::as_bytes) {
            if ext.len() <= 8 { out.short.push(pack(ext)) } else { out.long.push(ext) }
        }
        out.buckets = out.short.iter().fold(0, |m, e| m | 1 << bucket(*e));
        out
    }

    fn contains_extension_of(&self, name: &[u8]) -> bool {
        let (dot, ext) = last_extension(name);
        match dot {
            Some(0) => false,
            Some(_) => self.buckets >> bucket(ext) & 1 == 1 && self.short.contains(&ext),
            None if self.long.is_empty() => false,
            None => memchr::memrchr(b'.', name).is_some_and(|dot| dot > 0 && self.long.contains(&&name[dot + 1..])),
        }
    }
}

fn bucket(packed: u64) -> u32 {
    (packed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 58) as u32
}

/// So mẫu `*`, `?` với cả tên. `?` ứng với một ký tự, không phải một byte.
fn wildcard(pattern: &[u8], name: &[u8]) -> bool {
    let char_len = |i: usize| 1 + name[i + 1..].iter().take_while(|b| **b & 0xC0 == 0x80).count();
    let (mut p, mut n) = (0, 0);
    let mut retry = None;
    while n < name.len() {
        match pattern.get(p) {
            Some(b'*') => {
                retry = Some((p + 1, n));
                p += 1;
                continue;
            }
            Some(b'?') => {
                p += 1;
                n += char_len(n);
                continue;
            }
            Some(c) if *c == name[n] => {
                p += 1;
                n += 1;
                continue;
            }
            _ => {}
        }
        // Không khớp: cho dấu `*` gần nhất nuốt thêm một ký tự.
        let Some((after_star, from)) = retry else { return false };
        let from = from + char_len(from);
        retry = Some((after_star, from));
        p = after_star;
        n = from;
    }
    pattern[p..].iter().all(|c| *c == b'*')
}

/// Một phương án của truy vấn (các điều kiện nối bằng AND), đã biên dịch.
pub(crate) struct Plan<'q> {
    /// Chuỗi dài nhất chắc chắn có trong tên, dùng để quét cả vùng tên một mạch.
    pub driver: Option<Finder<'q>>,
    /// Các ký tự mà tên phải có, xem [`letters`].
    pub letters: u32,
    /// Điều kiện còn phải thử khi đã khớp `driver`.
    rest: Vec<(bool, Check<'q>)>,
    /// Điều kiện mà `driver` đã bảo đảm; chỉ thử khi không quét bằng `driver`.
    driven: Option<Check<'q>>,
    phrase: Option<Phrase<'q>>,
    accents: Vec<&'q Accent>,
}

impl<'q> Plan<'q> {
    /// `paths` là các tập thư mục ứng với từng bộ lọc `path:` theo thứ tự xuất hiện.
    pub fn new(alt: &'q [Atom], paths: &mut impl Iterator<Item = &'q DirSet>) -> Self {
        let mut best: Option<(usize, &'q [u8])> = None;
        let mut checks = Vec::with_capacity(alt.len());
        let mut terms = Vec::new();
        let mut accents = Vec::new();
        for (i, atom) in alt.iter().enumerate() {
            let mut sure: &'q [u8] = &[];
            let check = match &atom.test {
                Test::Text(t) => {
                    let needle = t.fold.as_bytes();
                    if !atom.negated {
                        sure = needle;
                        terms.push(needle);
                        accents.extend(&t.accent);
                    }
                    match needle {
                        [b] if has_own_bit(*b) => Check::Letter(*b),
                        _ => Check::Text(Box::new(Finder::new(needle))),
                    }
                }
                Test::Wildcard(p) => {
                    if !atom.negated {
                        sure = p.split(['*', '?']).max_by_key(|s| s.len()).unwrap_or_default().as_bytes();
                    }
                    match p.strip_prefix('*').and_then(|p| p.strip_suffix('*')) {
                        Some(inner) if !inner.contains(['*', '?']) => Check::Contains(inner.as_bytes()),
                        _ => Check::Wildcard(p.as_bytes()),
                    }
                }
                Test::Kind(Kind::Folder) => Check::Folder,
                Test::Kind(k) => Check::Kind(*k),
                Test::Ext(list) => {
                    if let ([one], false) = (list.as_slice(), atom.negated) {
                        sure = one.as_bytes();
                    }
                    Check::Ext(Extensions::new(list.iter().map(String::as_str)))
                }
                Test::Size { min, max } => Check::Size { min: *min, max: *max },
                Test::Date { from, to } => Check::Date { from: *from, to: *to },
                Test::Path(_) => match paths.next() {
                    Some(dirs) => Check::Path(dirs),
                    None => unreachable!("mỗi bộ lọc path: phải có một tập thư mục"),
                },
            };
            if sure.len() > best.map_or(0, |(_, s)| s.len()) {
                best = Some((i, sure));
            }
            checks.push((atom.negated, check));
        }
        // Chỉ điều kiện chữ được `driver` bảo đảm trọn vẹn.
        let driven = match best {
            Some((i, _)) if matches!(checks[i].1, Check::Text(_) | Check::Letter(_) | Check::Contains(_)) => {
                Some(checks.remove(i).1)
            }
            _ => None,
        };
        // Phép thử rẻ chạy trước.
        checks.sort_by_key(|(_, c)| match c {
            Check::Folder | Check::Kind(_) | Check::Letter(_) | Check::Size { .. } | Check::Date { .. } => 0,
            Check::Path(_) => 1,
            Check::Ext(_) => 2,
            Check::Text(_) | Check::Contains(_) => 3,
            Check::Wildcard(_) => 4,
        });
        let letters = terms.iter().fold(0, |bits, t| bits | letters(t));
        let phrase = (!terms.is_empty())
            .then(|| Phrase { joined: terms.join(&b' '), terms: terms.into_iter().map(Finder::new).collect() });
        Plan { driver: best.map(|(_, s)| Finder::new(s)), letters, rest: checks, driven, phrase, accents }
    }

    /// Giữ lại các mục thỏa mọi điều kiện. `by_driver` khi chúng vừa được tìm thấy nhờ `driver`.
    pub fn filter<'i>(&self, ix: &Index, mut ids: &'i mut [EntryId], by_driver: bool) -> &'i mut [EntryId] {
        if let Some(c) = self.driven.as_ref().filter(|_| !by_driver) {
            ids = c.filter(ix, false, ids);
        }
        for (negated, c) in &self.rest {
            ids = c.filter(ix, *negated, ids);
        }
        ids
    }

    /// Bỏ các mục mà chỉ xem byte đầu của tên đã biết chắc điểm thấp hơn `floor`, để khỏi phải đọc cả tên.
    /// Chỉ đúng với các mục không có điểm cộng.
    pub fn promising<'i>(&self, ix: &Index, floor: Option<i32>, ids: &'i mut [EntryId]) -> &'i mut [EntryId] {
        let (Some(phrase), Some(floor)) = (&self.phrase, floor) else { return ids };
        let accent = if self.accents.is_empty() { 0 } else { ACCENT };
        if !phrase.needs_prefix(floor - accent) {
            return ids;
        }
        keep(ids, |id| ix.names().first(id as usize).is_none_or(|b| phrase.may_start_with(b)))
    }

    /// Điểm của mục đã khớp, hoặc `None` nếu chắc chắn thấp hơn `floor`.
    /// So dấu tốn thời gian nên chỉ làm khi kết quả đó có thể lọt vào danh sách.
    pub fn score(&self, ix: &Index, id: EntryId, boost: u16, floor: Option<i32>) -> Option<i32> {
        let Some(phrase) = &self.phrase else { return Some(0).filter(|s| floor.is_none_or(|f| *s >= f)) };
        let may_have_accents = !self.accents.is_empty() && ix.has_marks(id);
        let accent = if may_have_accents { ACCENT } else { 0 };
        let base = phrase.score(ix.fold(id), boost, floor.map(|f| f - accent), || ix.is_noisy(id))?;
        if may_have_accents && accents_match(&ix.name(id), &self.accents) {
            return Some(base + ACCENT);
        }
        Some(base)
    }
}
