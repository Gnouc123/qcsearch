//! Bản tối ưu phải cho đúng kết quả của một bản quét đơn giản, viết độc lập,
//! trên dữ liệu ngẫu nhiên. Kèm thử chữ rác không gây crash.

use qc_core::engine::*;
use qc_core::index::*;
use qc_core::query::*;
use qc_core::store::{Loader, Saver};
use unicode_normalization::UnicodeNormalization;

const CLOCK: Clock = Clock { now: 1_797_994_800, utc_offset: 7 * 3600 };

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick<'a, T: ?Sized>(&mut self, v: &[&'a T]) -> &'a T {
        v[self.below(v.len())]
    }
}

#[derive(Clone)]
struct Entry {
    id: EntryId,
    name: String,
    /// Vị trí thư mục cha trong danh sách; gốc trỏ về chính nó.
    parent: usize,
    is_dir: bool,
    size: u64,
    mtime: u32,
    alive: bool,
}

fn plain(s: &str) -> String {
    s.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase().replace('đ', "d")
}

fn tone_last(s: &str) -> String {
    let (mut out, mut tones) = (String::new(), String::new());
    for c in s.to_lowercase().nfd() {
        if "\u{300}\u{301}\u{303}\u{309}\u{323}".contains(c) {
            tones.push(c);
        } else {
            if !(c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&c)) {
                out += &std::mem::take(&mut tones);
            }
            out.push(c);
        }
    }
    out + &tones
}

fn glob(p: &[char], s: &[char]) -> bool {
    match (p.first(), s.first()) {
        (None, None) => true,
        (Some('*'), _) => glob(&p[1..], s) || (!s.is_empty() && glob(p, &s[1..])),
        (Some('?'), Some(_)) => glob(&p[1..], &s[1..]),
        (Some(a), Some(b)) if a == b => glob(&p[1..], &s[1..]),
        _ => false,
    }
}

struct Naive<'a>(&'a [Entry]);

impl Naive<'_> {
    fn ancestors(&self, i: usize) -> Vec<usize> {
        let mut v = vec![];
        let mut at = i;
        while self.0[at].parent != at {
            at = self.0[at].parent;
            v.push(at);
        }
        v
    }

    fn noisy(&self, i: usize) -> bool {
        self.ancestors(i).iter().any(|&a| {
            let n = plain(&self.0[a].name);
            let top = self.ancestors(a).len() == 1;
            ["winsxs", "node_modules", "$recycle.bin", "temp", "tmp"].contains(&n.as_str()) || (n == "windows" && top)
        })
    }

    fn holds(&self, i: usize, test: &Test) -> bool {
        let e = &self.0[i];
        let name = plain(&e.name);
        let ext_in =
            |list: &[&str]| !e.is_dir && name.rfind('.').is_some_and(|d| d > 0 && list.contains(&&name[d + 1..]));
        match test {
            Test::Text(t) => name.contains(&t.fold),
            Test::Wildcard(p) => glob(&p.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>()),
            Test::Ext(list) => ext_in(&list.iter().map(String::as_str).collect::<Vec<_>>()),
            Test::Kind(Kind::Folder) => e.is_dir,
            Test::Kind(Kind::Image) => ext_in(&["jpg", "jpeg", "png"]),
            Test::Kind(Kind::Video) => ext_in(&["m2ts"]),
            Test::Kind(Kind::Audio) => ext_in(&["mp3"]),
            Test::Kind(Kind::Document) => ext_in(&["pdf", "docx", "txt"]),
            Test::Size { min, max } => !e.is_dir && (*min..=*max).contains(&e.size),
            Test::Date { from, to } => (*from..*to).contains(&i64::from(e.mtime)),
            Test::Path(p) => {
                let mut dirs = self.ancestors(i);
                dirs.reverse();
                let folder: String = dirs.iter().map(|&d| plain(&self.0[d].name) + "\\").collect();
                let want = p.parts.join("\\");
                if p.absolute { folder.starts_with(&(want + "\\")) } else { folder.contains(&want) }
            }
        }
    }

    fn score(&self, i: usize, alt: &[Atom]) -> i32 {
        let e = &self.0[i];
        let name = plain(&e.name);
        let terms: Vec<&TextTerm> = alt
            .iter()
            .filter(|a| !a.negated)
            .filter_map(|a| if let Test::Text(t) = &a.test { Some(t) } else { None })
            .collect();
        if terms.is_empty() {
            return 0;
        }
        let spaced = |s: &str| s.replace(['_', '-', '.'], " ");
        let joined = spaced(&terms.iter().map(|t| t.fold.as_str()).collect::<Vec<_>>().join(" "));
        let stem = match name.rfind('.') {
            Some(d) if d > 0 => &name[..d],
            _ => &name,
        };
        let word_start = |t: &TextTerm| {
            name.match_indices(|_: char| true).any(|(p, _)| {
                name[p..].starts_with(&t.fold)
                    && (p == 0
                        || (name.as_bytes()[p - 1].is_ascii() && !name.as_bytes()[p - 1].is_ascii_alphanumeric()))
            })
        };
        let tier = if spaced(&name) == joined || spaced(stem) == joined {
            3
        } else if !terms.iter().all(|t| word_start(t)) {
            0
        } else if terms.iter().any(|t| name.starts_with(&t.fold)) {
            2
        } else {
            1
        };
        let lower: String = e.name.to_lowercase().nfc().collect();
        let marked: Vec<&Accent> = terms.iter().filter_map(|t| t.accent.as_ref()).collect();
        let accent = !marked.is_empty()
            && marked.iter().all(|a| lower.contains(&a.exact) || tone_last(&e.name).contains(&a.tone));
        tier * 1000 + i32::from(accent) * 8000 - i32::from(self.noisy(i)) * 2500 - name.len().min(255) as i32
    }

    fn search(&self, q: &Query, limit: usize) -> (Vec<(EntryId, i32)>, usize) {
        let mut all: Vec<(i32, u32, EntryId)> = (0..self.0.len())
            .filter(|&i| self.0[i].alive)
            .filter_map(|i| {
                q.alternatives
                    .iter()
                    .filter(|alt| alt.iter().all(|a| self.holds(i, &a.test) != a.negated))
                    .map(|alt| self.score(i, alt))
                    .max()
                    .map(|s| (s, self.0[i].mtime, self.0[i].id))
            })
            .collect();
        all.sort_by(|a, b| (b.0, b.1, a.2).cmp(&(a.0, a.1, b.2)));
        let total = all.len();
        (all.into_iter().take(limit).map(|(s, _, id)| (id, s)).collect(), total)
    }
}

const WORDS: &[&str] = &[
    "Hóa", "HOÁ", "hoa", "Hòa", "đơn", "Đơn", "don", "báo", "bao", "cáo", "Quý", "IMG", "2026", "12", "1", "a",
    "readme", "Ảnh", "日本", "ß", "ơ",
];
const DIRS: &[&str] = &["Windows", "node_modules", "Temp", "Kho", "Kho Hàng", "Dự án", "2026", "src", "WinSxS"];
const SEPS: &[&str] = &[" ", "_", "-", ".", "", "  "];
const EXTS: &[&str] = &[".pdf", ".PDF", ".docx", ".jpg", ".txt", ".png", "", ".tar.gz"];

fn random_name(r: &mut Rng) -> String {
    let mut s = String::new();
    for i in 0..1 + r.below(4) {
        if i > 0 {
            s += r.pick(SEPS);
        }
        s += r.pick(WORDS);
    }
    s += r.pick(EXTS);
    if r.below(4) == 0 { s.nfd().collect() } else { s }
}

fn random_query(r: &mut Rng) -> String {
    let filters = [
        "ext:pdf",
        "ext:pdf;jpg",
        "loai:anh",
        "loai:thumuc",
        "loai:tailieu",
        "size:>500",
        "size:<100",
        "ngay:<1/1/2020",
        "path:kho",
        "path:C:\\Kho",
        "path:kho\\2026",
        "path:\"D:\\Dự án\"",
        "*.pdf",
        "hoa*",
        "*1*",
        "?o*",
        "\"hoa don\"",
        "\"hóa đơn\"",
    ];
    let mut out = String::new();
    for i in 0..1 + r.below(3) {
        if i > 0 {
            out += if r.below(6) == 0 { " | " } else { " " };
        }
        if r.below(7) == 0 {
            out += "!";
        }
        if r.below(3) == 0 {
            out += r.pick(&filters);
        } else {
            let w: Vec<char> = r.pick(WORDS).chars().collect();
            out.extend(&w[..1 + r.below(w.len())]);
        }
    }
    out
}

fn build(r: &mut Rng, count: usize) -> (Index, Vec<Entry>) {
    let mut ix = Index::new();
    let mut all = vec![];
    for (i, root) in ["C:", "D:"].iter().enumerate() {
        let id = ix.add_root(root).unwrap();
        all.push(Entry { id, name: root.to_string(), parent: i, is_dir: true, size: 0, mtime: 0, alive: true });
    }
    let mut dirs = vec![0, 1];
    for _ in 0..count {
        let is_dir = r.below(6) == 0;
        let parent = dirs[r.below(dirs.len())];
        let e = Entry {
            id: 0,
            name: if is_dir && r.below(3) > 0 { r.pick(DIRS).to_owned() } else { random_name(r) },
            parent,
            is_dir,
            size: r.below(1000) as u64,
            mtime: 1_500_000_000 + 1_000_000 * r.below(250) as u32,
            alive: true,
        };
        if is_dir {
            dirs.push(all.len());
        }
        all.push(e);
        add(&mut ix, &mut all, i32::MAX as usize);
    }
    ix.finish();
    (ix, all)
}

/// Đưa mục cuối của danh sách (hoặc mục `at`) vào chỉ mục.
fn add(ix: &mut Index, all: &mut [Entry], at: usize) {
    let at = at.min(all.len() - 1);
    let e = all[at].clone();
    let parent = Some(all[e.parent].id);
    all[at].id =
        ix.add(NewEntry { parent, name: e.name.as_bytes(), is_dir: e.is_dir, size: e.size, mtime: e.mtime }).unwrap();
}

fn mutate(r: &mut Rng, ix: &mut Index, all: &mut Vec<Entry>) {
    for _ in 0..200 {
        let i = 2 + r.below(all.len() - 2);
        if !all[i].alive {
            continue;
        }
        match r.below(4) {
            0 if !all[i].is_dir => {
                ix.remove(all[i].id);
                all[i].alive = false;
            }
            1 => {
                all[i].name = if all[i].is_dir { r.pick(DIRS).to_owned() } else { random_name(r) };
                ix.rename(all[i].id, all[i].name.as_bytes()).unwrap();
            }
            2 => {
                // Chỉ chuyển vào thư mục đứng trước để không tạo vòng lặp.
                let p = r.below(i);
                if all[p].is_dir && all[p].alive {
                    all[i].parent = p;
                    ix.set_parent(all[i].id, all[p].id);
                }
            }
            _ => {
                let new = Entry { name: random_name(r), is_dir: false, parent: r.below(2), ..all[i].clone() };
                all.push(new);
                add(ix, all, usize::MAX);
            }
        }
    }
}

fn check(e: &mut LocalEngine, all: &[Entry], text: &str, limit: usize) {
    let Ok(Input::Files(q)) = parse(text, &CLOCK) else { panic!("{text}") };
    let got = e.search(&Request::new(&q, limit)).unwrap();
    let hits: Vec<_> = got.hits.iter().map(|h| (h.id, h.score)).collect();
    let (want, total) = Naive(all).search(&q, limit);
    assert_eq!(got.total, total, "tổng số của {text:?}");
    assert_eq!(hits, want, "kết quả của {text:?}");
}

#[test]
fn optimized_search_equals_the_naive_scan() {
    for seed in 1..=6 {
        let mut r = Rng(0x9E37_79B9 * seed);
        let (ix, mut all) = build(&mut r, 1500);
        // Khối nhỏ và nhiều luồng để thử cả chỗ nối giữa các phần.
        let mut e = LocalEngine::with_threads(ix, 1 + seed as usize % 4);
        for round in 0..3 {
            for _ in 0..120 {
                let q = random_query(&mut r);
                let limit = 1 + r.below(60);
                check(&mut e, &all, &q, limit);
            }
            if round < 2 {
                mutate(&mut r, e.index_mut(), &mut all);
            }
        }
    }
}

#[test]
fn many_blocks_and_threads_equal_the_naive_scan() {
    let mut r = Rng(77);
    let (ix, all) = build(&mut r, 60_000);
    let mut e = LocalEngine::with_threads(ix, 3);
    for q in ["a", "hoa don", "hóa đơn", "ext:pdf", "!a", "hoa | bao !1", "path:C:\\Kho bao", "日本 2026"] {
        check(&mut e, &all, q, 50);
    }
}

#[test]
fn typing_letter_by_letter_equals_a_fresh_search() {
    let mut r = Rng(5);
    let (ix, all) = build(&mut r, 3000);
    let mut e = LocalEngine::with_threads(ix, 2);
    for text in ["hóa đơn 2026 ext:pdf", "bao cao !a", "hoa | bao", "\"hoa don\" a", "path:kho hoa*", "readme 1 2"] {
        let chars: Vec<char> = text.chars().collect();
        for n in (1..=chars.len()).chain((1..chars.len()).rev()) {
            let s: String = chars[..n].iter().collect();
            if matches!(parse(&s, &CLOCK), Ok(Input::Files(_))) {
                check(&mut e, &all, &s, 50);
            }
        }
    }
}

#[test]
fn random_garbage_never_panics() {
    let mut r = Rng(99);
    let (ix, _) = build(&mut r, 300);
    let mut e = LocalEngine::with_threads(ix, 1);
    let alphabet: Vec<char> =
        "ab đơ\u{301}\"!|*?:;.,<>=/\\0129 kmgbndayextsizengaypathloai\0\n\u{FFFF}😀日".chars().collect();
    for _ in 0..20_000 {
        let s: String = (0..r.below(24)).map(|_| alphabet[r.below(alphabet.len())]).collect();
        if let Ok(Input::Files(q)) = parse(&s, &CLOCK) {
            e.search(&Request::new(&q, 50)).unwrap();
        }
    }
}

/// Đuôi file được đọc 8 byte một lần nên thử mọi độ dài quanh mốc đó.
#[test]
fn extensions_of_every_length_equal_the_naive_scan() {
    let mut ix = Index::new();
    let root = ix.add_root("C:").unwrap();
    let mut all = vec![Entry { id: root, name: "C:".into(), parent: 0, is_dir: true, size: 0, mtime: 0, alive: true }];
    let exts: Vec<String> = (0..12).map(|n| "abcdefghijkl"[..n].to_owned()).collect();
    for stem in ["", "x", "tên dài hơn", "a.b", ".."] {
        for ext in &exts {
            for name in [format!("{stem}.{ext}"), format!("{stem}{ext}"), format!("{stem}/{ext}")] {
                if !name.is_empty() {
                    all.push(Entry { name, is_dir: false, ..all[0].clone() });
                    add(&mut ix, &mut all, usize::MAX);
                }
            }
        }
    }
    let mut e = LocalEngine::with_threads(ix, 1);
    for ext in &exts[1..] {
        for query in [format!("ext:{ext}"), format!("ext:{ext};zz"), format!("!ext:{ext}")] {
            check(&mut e, &all, &query, 50);
        }
    }
}

/// Một ký tự được tìm bằng bảng riêng, không phải trong vùng tên.
#[test]
fn every_single_character_equals_the_naive_scan() {
    let mut r = Rng(11);
    let (ix, mut all) = build(&mut r, 1500);
    let mut e = LocalEngine::with_threads(ix, 1);
    for _ in 0..2 {
        for c in ('0'..='9').chain('a'..='z').chain("._- đơảß日".chars().filter(|c| *c != ' ')) {
            for query in [format!("{c}"), format!("{c} a"), format!("*{c}*"), format!("{c} !1")] {
                // `g a` là tìm trên web.
                if matches!(parse(&query, &CLOCK), Ok(Input::Files(_))) {
                    check(&mut e, &all, &query, 50);
                }
            }
        }
        mutate(&mut r, e.index_mut(), &mut all);
    }
}

/// Điểm cộng của mục hay mở phải tới đúng mục, kể cả mục vừa đổi tên (được xét sai thứ tự).
#[test]
fn boosts_reach_exactly_their_entries() {
    let mut r = Rng(21);
    let (ix, mut all) = build(&mut r, 1500);
    let mut e = LocalEngine::with_threads(ix, 1);
    mutate(&mut r, e.index_mut(), &mut all);
    let boosts: Vec<(EntryId, u16)> = e.index().ids().filter(|id| id % 7 == 3).map(|id| (id, 1 + id as u16)).collect();
    for text in ["a", "hoa", "1", "hoa | bao"] {
        let Ok(Input::Files(q)) = parse(text, &CLOCK) else { panic!("{text}") };
        let scores = |e: &mut LocalEngine, boosts: &[(EntryId, u16)]| {
            let mut hits = e.search(&Request { boosts, ..Request::new(&q, usize::MAX) }).unwrap().hits;
            hits.sort_by_key(|h| h.id);
            hits.into_iter().map(|h| (h.id, h.score)).collect::<Vec<_>>()
        };
        let mut want = scores(&mut e, &[]);
        for (id, score) in &mut want {
            *score += boosts.iter().find(|b| b.0 == *id).map_or(0, |b| i32::from(b.1));
        }
        assert_eq!(scores(&mut e, &boosts), want, "{text}");
    }
}

/// Tìm trong danh sách ngắn thì phần lớn mục bị loại sớm; mục có điểm cộng không được bị loại nhầm.
#[test]
fn a_short_list_is_the_top_of_the_full_list_with_boosts() {
    let mut r = Rng(31);
    let (ix, mut all) = build(&mut r, 5000);
    let mut e = LocalEngine::with_threads(ix, 1);
    mutate(&mut r, e.index_mut(), &mut all);
    let ids: Vec<EntryId> = e.index().ids().collect();
    for every in [3, 400, 2000] {
        let boosts: Vec<(EntryId, u16)> = ids.iter().step_by(every).map(|id| (*id, (id * 37 % 1500) as u16)).collect();
        for text in ["a", "o", "1", "ho", "hoa", "á", "-", "a n", "loai:anh a", "hoa | bao"] {
            let Ok(Input::Files(q)) = parse(text, &CLOCK) else { panic!("{text}") };
            let mut find = |limit| {
                e.index_mut();
                e.search(&Request { boosts: &boosts, ..Request::new(&q, limit) }).unwrap()
            };
            let (full, short) = (find(usize::MAX), find(20));
            assert_eq!(short.total, full.total, "{text}");
            assert_eq!(short.hits, full.hits[..20.min(full.hits.len())], "{text}, {every}");
        }
    }
}

/// Loại file được nhớ sẵn khi thêm, đổi tên và nạp lại.
#[test]
fn kinds_follow_the_name_after_renames_and_reloads() {
    let names = ["a.pdf", "a.jpeg", "a.PDF", ".pdf", "pdf", "a.pdf.exe", "a.m2ts", "a.mp3", "a.", "dài.docx", "x.xyz"];
    let mut ix = Index::new();
    let root = ix.add_root("C:").unwrap();
    let mut all = vec![Entry { id: root, name: "C:".into(), parent: 0, is_dir: true, size: 0, mtime: 0, alive: true }];
    for name in names {
        for is_dir in [false, true] {
            all.push(Entry { name: name.into(), is_dir, ..all[0].clone() });
            add(&mut ix, &mut all, usize::MAX);
        }
    }
    let queries = ["loai:tailieu", "loai:anh", "loai:video", "loai:nhac", "loai:thumuc", "!loai:tailieu", "loai:anh a"];
    let mut e = LocalEngine::with_threads(ix, 1);
    for q in queries {
        check(&mut e, &all, q, 50);
    }
    let count = all.len();
    for i in 1..count {
        all[i].name = names[(i * 5) % names.len()].into();
        e.index_mut().rename(all[i].id, all[i].name.as_bytes()).unwrap();
    }
    for q in queries {
        check(&mut e, &all, q, 50);
    }
    let mut out = Saver::new(Vec::new());
    e.index_mut().save(&mut out).unwrap();
    let data = out.finish().unwrap();
    let mut from = Loader::new(data.as_slice(), data.len() as u64);
    let mut e = LocalEngine::with_threads(Index::load(&mut from).unwrap(), 1);
    for q in queries {
        check(&mut e, &all, q, 50);
    }
}
