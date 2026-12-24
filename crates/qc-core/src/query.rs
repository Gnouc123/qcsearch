//! Phân tích chữ người dùng gõ thành truy vấn (SPEC mục 9 và 6.4).

use std::sync::OnceLock;

use crate::names::equal_bytes;
use crate::text::{accent_form, fold, tone_form};

const DAY: i64 = 86_400;

/// Giờ hiện tại, do bên gọi cung cấp để `qc-core` không phụ thuộc hệ điều hành.
#[derive(Debug, Clone, Copy)]
pub struct Clock {
    /// Giây tính từ 1/1/1970 UTC.
    pub now: i64,
    /// Chênh lệch giờ địa phương so với UTC, tính bằng giây. Việt Nam là 25200.
    pub utc_offset: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Files(Query),
    /// `g ...`
    Web(String),
    /// `td ...`
    Dictionary(String),
}

/// Khớp khi có ít nhất một phương án khớp; trong mỗi phương án mọi điều kiện phải đúng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub alternatives: Vec<Vec<Atom>>,
    /// Chữ cần tìm trong nội dung file (`nd:`).
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Atom {
    pub negated: bool,
    pub test: Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    Text(TextTerm),
    /// Mẫu có `*` hoặc `?`, đã bỏ dấu; phải khớp cả tên file.
    Wildcard(String),
    Kind(Kind),
    Ext(Vec<String>),
    /// Tính cả hai đầu.
    Size {
        min: u64,
        max: u64,
    },
    /// Giây UTC, tính `from`, không tính `to`.
    Date {
        from: i64,
        to: i64,
    },
    Path(PathFilter),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextTerm {
    pub fold: String,
    /// Chỉ có khi người dùng gõ dấu.
    pub accent: Option<Accent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accent {
    pub exact: String,
    /// Xem [`tone_form`].
    pub tone: String,
}

impl Accent {
    /// Chữ đã gõ có xuất hiện đúng dấu trong `name` không, không kể kiểu đặt dấu thanh (`hoá`, `hóa`).
    pub fn is_in(&self, name: &str) -> bool {
        accent_form(name).contains(&self.exact) || tone_form(name).contains(&self.tone)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathFilter {
    /// Bắt đầu bằng tên ổ đĩa, ví dụ `D:\Kho`.
    pub absolute: bool,
    pub parts: Vec<String>,
}

/// Gói tối đa 8 byte. Tên file không chứa byte 0 nên hai chuỗi khác nhau không trùng nhau.
pub(crate) fn pack(ext: &[u8]) -> u64 {
    ext.iter().fold(0, |n, b| n << 8 | u64::from(*b))
}

/// Vị trí dấu chấm cuối cùng và phần sau nó, dạng [`pack`]. Đuôi dài hơn 8 byte coi như không có dấu chấm.
pub(crate) fn last_extension(name: &[u8]) -> (Option<usize>, u64) {
    match name.last_chunk::<8>() {
        // Phần lớn tên: tìm dấu chấm trong 8 byte cuối bằng một phép tính.
        Some(tail) => {
            let word = u64::from_be_bytes(*tail);
            match equal_bytes(word, b'.') {
                0 => (name.len().checked_sub(9).filter(|i| name[*i] == b'.'), word),
                dots => {
                    let len = dots.trailing_zeros() as usize / 8;
                    (Some(name.len() - 1 - len), word & ((1 << (8 * len)) - 1))
                }
            }
        }
        None => {
            let dot = name.iter().rposition(|b| *b == b'.');
            (dot, dot.map_or(0, |d| pack(&name[d + 1..])))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
    Audio,
    Document,
    Folder,
}

impl Kind {
    /// Số từ 1 đến 15; 0 dành cho file không thuộc loại nào.
    pub(crate) fn code(self) -> u8 {
        self as u8 + 1
    }

    /// [`Self::code`] của file mang tên này (đã bỏ dấu, chữ thường), 0 nếu không thuộc loại nào.
    pub(crate) fn code_of(name: &[u8]) -> u8 {
        const SLOTS: usize = 256;
        let slot = |ext: u64| (ext.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize;
        /// Bảng băm: đuôi file gói thành số, và loại của nó. Trùng chỗ thì nằm ở chỗ trống kế tiếp.
        static KNOWN: OnceLock<[(u64, u8); 256]> = OnceLock::new();
        let known = KNOWN.get_or_init(|| {
            let mut table = [(0, 0); SLOTS];
            for kind in [Kind::Image, Kind::Video, Kind::Audio, Kind::Document] {
                for ext in kind.extensions().iter().map(|e| pack(e.as_bytes())) {
                    let mut at = slot(ext);
                    while table[at].1 != 0 {
                        at = (at + 1) % SLOTS;
                    }
                    table[at] = (ext, kind.code());
                }
            }
            table
        });
        let (Some(1..), ext) = last_extension(name) else { return 0 };
        let mut at = slot(ext);
        while known[at].1 != 0 && known[at].0 != ext {
            at = (at + 1) % SLOTS;
        }
        known[at].1
    }

    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            Kind::Image => &[
                "jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "avif", "tif", "tiff", "svg", "ico", "raw",
                "cr2", "cr3", "nef", "arw", "dng", "psd",
            ],
            Kind::Video => {
                &["mp4", "mkv", "avi", "mov", "wmv", "webm", "flv", "m4v", "mpg", "mpeg", "3gp", "ts", "m2ts", "vob"]
            }
            Kind::Audio => &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma", "aiff", "mid", "amr"],
            Kind::Document => &[
                "pdf", "doc", "docx", "docm", "dot", "dotx", "xls", "xlsx", "xlsm", "xlsb", "csv", "ppt", "pptx",
                "pptm", "pps", "ppsx", "odt", "ods", "odp", "rtf", "txt", "md", "epub",
            ],
            Kind::Folder => &[],
        }
    }
}

/// Loại file đọc được chữ bên trong.
pub const CONTENT_EXTENSIONS: &[&str] = &[
    "docx", "docm", "xlsx", "xlsm", "pptx", "pptm", "pdf", "txt", "md", "csv", "tsv", "log", "json", "xml", "html",
    "htm", "ini", "cfg", "conf", "yml", "yaml", "toml", "css", "js", "jsx", "ts", "tsx", "py", "rs", "c", "h", "cpp",
    "hpp", "cs", "java", "kt", "go", "php", "rb", "swift", "sh", "bat", "cmd", "ps1", "sql", "vb", "vbs", "srt",
];

/// Ảnh có thể nhận dạng chữ bên trong. Giao diện tự bỏ ra khi người dùng tắt việc này.
pub const PICTURE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "heic"];

impl PathFilter {
    /// `None` nếu đường dẫn trống.
    pub fn new(path: &str) -> Option<Self> {
        let parts: Vec<String> =
            fold(path).split(['\\', '/']).filter(|p| !p.trim().is_empty()).map(str::to_owned).collect();
        let first = parts.first()?;
        Some(Self { absolute: first.len() == 2 && first.ends_with(':'), parts })
    }
}

/// Truy vấn lấy các file cần đọc để tìm chữ bên trong. Vế nào không có `path:` thì chỉ tìm trong `folders`.
pub fn content_candidates(query: &Query, folders: &[PathFilter]) -> Query {
    let atom = |test| Atom { negated: false, test };
    let everything = [Vec::new()];
    let sides = if query.alternatives.is_empty() { &everything[..] } else { &query.alternatives };
    let mut alternatives = Vec::new();
    for side in sides {
        let mut side = side.clone();
        let readable = CONTENT_EXTENSIONS.iter().chain(PICTURE_EXTENSIONS);
        side.push(atom(Test::Ext(readable.map(|e| (*e).to_owned()).collect())));
        if folders.is_empty() || side.iter().any(|a| !a.negated && matches!(a.test, Test::Path(_))) {
            alternatives.push(side);
            continue;
        }
        for folder in folders {
            let mut one = side.clone();
            one.push(atom(Test::Path(folder.clone())));
            alternatives.push(one);
        }
    }
    Query { alternatives, content: None }
}

/// Đổi câu tìm theo tên thành câu tìm trong nội dung, giữ nguyên các bộ lọc.
/// `None` nếu không có chữ để tìm hoặc câu quá phức tạp để đổi.
pub fn as_content_search(input: &str) -> Option<String> {
    match parse(input, &Clock { now: 0, utc_offset: 0 }) {
        Ok(Input::Files(q)) if q.content.is_none() => {}
        _ => return None,
    }
    let (mut words, mut filters) = (Vec::new(), String::new());
    for token in tokenize(input) {
        let Token::Word(w) = token else { return None };
        if w.filter.is_some() {
            filters.push(' ');
            filters += &w.raw;
        } else if w.negated || (!w.quoted && w.text.contains(['*', '?'])) {
            return None;
        } else {
            words.push(w.text);
        }
    }
    let text = words.join(" ");
    let text = text.trim();
    (fold(text).chars().count() >= MIN_CONTENT).then(|| format!("nd:\"{text}\"{filters}"))
}

/// Thêm `filter` (ví dụ `loai:anh`) vào đầu mỗi phương án của câu tìm.
pub fn narrowed(input: &str, filter: &str) -> String {
    let one = |side: &str| if side.is_empty() { String::new() } else { format!("{filter} {side}") };
    let sides: Vec<String> = sides(input, |_| true).iter().map(|s| one(s)).collect();
    if sides.iter().all(String::is_empty) { filter.to_owned() } else { sides.join(" | ") }
}

/// Thay bộ lọc cùng loại với `filter` trong câu tìm. Giá trị trống (`ext:`) nghĩa là chỉ bỏ bộ lọc cũ.
pub fn with_filter(input: &str, filter: &str) -> String {
    let (name, value) = filter.split_once(':').unwrap_or((filter, ""));
    let kept = sides(input, |w| w.filter.as_deref().is_none_or(|f| family(f) != family(name)));
    if value.is_empty() {
        return kept.join(" | ");
    }
    kept.iter().map(|side| format!("{side} {filter}").trim_start().to_owned()).collect::<Vec<_>>().join(" | ")
}

/// Thay các chữ trong câu tìm, dùng cho gợi ý khi gõ sai. Mỗi cặp: chữ đã bỏ dấu, chữ mới.
/// `None` nếu có chữ không thay được, ví dụ vì nằm trong ngoặc kép.
pub fn with_words(input: &str, new: &[(String, String)]) -> Option<String> {
    let mut used = vec![false; new.len()];
    let mut out = Vec::new();
    for token in tokenize(input) {
        let Token::Word(w) = token else {
            out.push("|".to_owned());
            continue;
        };
        let plain = !w.negated && !w.quoted && w.filter.is_none();
        let found = new.iter().position(|(old, _)| plain && fold(&w.text) == *old);
        out.push(found.map_or(w.raw, |i| {
            used[i] = true;
            new[i].1.clone()
        }));
    }
    used.iter().all(|u| *u).then(|| out.join(" "))
}

/// Hai tên của cùng một bộ lọc.
fn family(filter: &str) -> &str {
    match filter {
        "type" => "loai",
        "date" => "ngay",
        "content" => "nd",
        other => other,
    }
}

/// Các phương án của câu tìm, đúng như đã gõ, chỉ giữ những chữ `keep` đồng ý.
fn sides(input: &str, keep: impl Fn(&Word) -> bool) -> Vec<String> {
    let mut sides = vec![String::new()];
    for token in tokenize(input) {
        match token {
            Token::Or => sides.push(String::new()),
            Token::Word(mut w) if keep(&w) => {
                // Ngoặc kép chưa đóng sẽ nuốt mất phần được thêm vào sau.
                if w.raw.matches('"').count() % 2 == 1 {
                    w.raw.push('"');
                }
                if let Some(side) = sides.last_mut() {
                    if !side.is_empty() {
                        side.push(' ');
                    }
                    *side += &w.raw;
                }
            }
            Token::Word(_) => {}
        }
    }
    sides
}

/// Tìm nội dung cần ít nhất chừng này ký tự.
pub const MIN_CONTENT: usize = 2;

/// Lỗi cú pháp, viết để hiện thẳng cho người dùng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError(String);

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SyntaxError {}

pub fn parse(input: &str, clock: &Clock) -> Result<Input, SyntaxError> {
    let input: String = input.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect();
    let input = input.trim_start();
    if let Some(rest) = input.strip_prefix("g ") {
        return Ok(Input::Web(rest.trim().to_owned()));
    }
    if let Some(rest) = input.strip_prefix("td ") {
        return Ok(Input::Dictionary(rest.trim().to_owned()));
    }
    let mut query = Query { alternatives: Vec::new(), content: None };
    let mut current = Vec::new();
    let mut tokens = tokenize(input).into_iter().peekable();
    while let Some(mut token) = tokens.next() {
        if let Token::Word(w) = &mut token
            && !w.quoted
            && matches!(w.filter.as_deref(), Some("nd" | "content"))
        {
            join_content(w, &mut tokens);
        }
        match token {
            Token::Or => query.alternatives.push(std::mem::take(&mut current)),
            Token::Word(w) => match atom(&w, clock)? {
                Parsed::Atom(a) => current.push(a),
                Parsed::Nothing => {}
                Parsed::Content(text) => {
                    if query.content.replace(text).is_some() {
                        return Err(SyntaxError("Chỉ dùng được một nd: trong mỗi lần tìm".into()));
                    }
                }
            },
        }
    }
    query.alternatives.push(current);
    query.alternatives.retain(|a| !a.is_empty());
    Ok(Input::Files(query))
}

/// Gộp các chữ không có ngoặc kép đứng ngay sau `nd:` thành một cụm; `nd: "cụm"` cũng được.
fn join_content(w: &mut Word, tokens: &mut std::iter::Peekable<std::vec::IntoIter<Token>>) {
    while let Some(Token::Word(next)) = tokens.next_if(
        |t| matches!(t, Token::Word(n) if !n.negated && n.filter.is_none() && (!n.quoted || w.text.is_empty())),
    ) {
        if !w.text.is_empty() {
            w.text.push(' ');
        }
        w.text += &next.text;
        if next.quoted {
            return;
        }
    }
}

enum Token {
    Or,
    Word(Word),
}

#[derive(Default)]
struct Word {
    negated: bool,
    /// Tên bộ lọc đã bỏ dấu, ví dụ `ext`.
    filter: Option<String>,
    text: String,
    quoted: bool,
    /// Đúng như đã gõ.
    raw: String,
}

const FILTERS: &[&str] = &["loai", "type", "ext", "size", "ngay", "date", "path", "nd", "content"];

fn tokenize(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
            continue;
        }
        if c == '|' {
            chars.next();
            out.push(Token::Or);
            continue;
        }
        let mut word = Word { negated: chars.next_if_eq(&'!').is_some(), ..Word::default() };
        if word.negated {
            word.raw.push('!');
        }
        let mut in_quotes = false;
        while let Some(&c) = chars.peek() {
            if !in_quotes && (c.is_whitespace() || c == '|') {
                break;
            }
            chars.next();
            word.raw.push(c);
            match c {
                '"' => {
                    in_quotes = !in_quotes;
                    word.quoted = true;
                }
                ':' if word.filter.is_none() && !word.quoted && FILTERS.contains(&fold(&word.text).as_str()) => {
                    word.filter = Some(fold(&std::mem::take(&mut word.text)));
                }
                _ => word.text.push(c),
            }
        }
        out.push(Token::Word(word));
    }
    out
}

enum Parsed {
    Atom(Atom),
    Content(String),
    Nothing,
}

fn atom(w: &Word, clock: &Clock) -> Result<Parsed, SyntaxError> {
    let text = w.text.as_str();
    let value = fold(text);
    let Some(filter) = w.filter.as_deref() else {
        if value.is_empty() {
            return Ok(Parsed::Nothing);
        }
        let test = if !w.quoted && value.contains(['*', '?']) {
            Test::Wildcard(value)
        } else {
            let exact = accent_form(text);
            let accent = (exact != value).then(|| Accent { tone: tone_form(text), exact });
            Test::Text(TextTerm { fold: value, accent })
        };
        return Ok(Parsed::Atom(Atom { negated: w.negated, test }));
    };
    if value.trim().is_empty() {
        let example = match filter {
            "loai" | "type" => "anh, video, nhac, tailieu, thumuc",
            "ext" => "pdf;docx",
            "size" => ">100mb",
            "ngay" | "date" => "homnay, 7ngay, >=01/12/2026",
            "path" => "\"D:\\Kho\"",
            _ => "\"chữ cần tìm\"",
        };
        return Err(SyntaxError(format!("Gõ tiếp sau {filter}: (ví dụ {filter}:{example})")));
    }
    let bad = |hint: &str| SyntaxError(format!("Không hiểu {filter}:{text}. {hint}"));
    let test = match filter {
        "loai" | "type" => Test::Kind(kind(&value).ok_or_else(|| bad("Dùng: anh, video, nhac, tailieu, thumuc"))?),
        "ext" => {
            let exts: Vec<String> = value
                .split([';', ','])
                .map(|e| e.trim().trim_start_matches("*.").trim_start_matches('.').to_owned())
                .filter(|e| !e.is_empty())
                .collect();
            if exts.is_empty() {
                return Err(bad("Ví dụ: ext:pdf;docx"));
            }
            Test::Ext(exts)
        }
        "size" => {
            let (min, max) = size(&value).ok_or_else(|| bad("Ví dụ: size:>100mb hoặc size:1mb..5mb"))?;
            Test::Size { min, max }
        }
        "ngay" | "date" => {
            let (from, to) =
                date(&value, clock).ok_or_else(|| bad("Ví dụ: ngay:homnay, ngay:7ngay, ngay:>=01/12/2026"))?;
            Test::Date { from, to }
        }
        "path" => Test::Path(PathFilter::new(text).ok_or_else(|| bad("Ví dụ: path:\"D:\\Kho\""))?),
        _ if w.negated => return Err(SyntaxError("nd: không dùng được với dấu !".into())),
        _ => return Ok(Parsed::Content(text.to_owned())),
    };
    Ok(Parsed::Atom(Atom { negated: w.negated, test }))
}

fn kind(value: &str) -> Option<Kind> {
    Some(match value {
        "anh" | "hinh" | "image" => Kind::Image,
        "video" | "phim" => Kind::Video,
        "nhac" | "audio" => Kind::Audio,
        "tailieu" | "document" | "doc" => Kind::Document,
        "thumuc" | "folder" => Kind::Folder,
        _ => return None,
    })
}

/// Khoảng dung lượng, tính cả hai đầu.
fn size(value: &str) -> Option<(u64, u64)> {
    if let Some((a, b)) = value.split_once("..") {
        let min = if a.is_empty() { 0 } else { amount(a)?.0 };
        let max = if b.is_empty() { u64::MAX } else { amount(b)?.0 };
        return (min <= max && !(a.is_empty() && b.is_empty())).then_some((min, max));
    }
    if let Some(v) = value.strip_prefix(">=") {
        return Some((amount(v)?.0, u64::MAX));
    }
    if let Some(v) = value.strip_prefix("<=") {
        return Some((0, amount(v)?.0));
    }
    if let Some(v) = value.strip_prefix('>') {
        return Some((amount(v)?.0.checked_add(1)?, u64::MAX));
    }
    if let Some(v) = value.strip_prefix('<') {
        return Some((0, amount(v)?.0.checked_sub(1)?));
    }
    // `size:2mb` là "khoảng 2 MB": mọi dung lượng làm tròn thành số đã gõ.
    let (bytes, step) = amount(value)?;
    let half = step / 2;
    Some((bytes.saturating_sub(half), bytes.saturating_add(half.saturating_sub(1))))
}

/// Số byte và bước nhỏ nhất của chữ số cuối đã gõ.
fn amount(s: &str) -> Option<(u64, u64)> {
    let split = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (number, unit) = s.split_at(split);
    let unit: u64 = match unit {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    if !number.starts_with(|c: char| c.is_ascii_digit())
        || !number.chars().all(|c| c.is_ascii_digit() || ".,".contains(c))
    {
        return None;
    }
    let number = number.replace(',', ".");
    let decimals = number.split_once('.').map_or(0, |(_, d)| d.len());
    let value: f64 = number.parse().ok()?;
    let step = unit as f64 / 10f64.powi(i32::try_from(decimals).ok()?);
    Some(((value * unit as f64) as u64, step as u64))
}

/// Khoảng thời gian `[từ, đến)` theo giây UTC.
fn date(value: &str, clock: &Clock) -> Option<(i64, i64)> {
    let offset = i64::from(clock.utc_offset);
    let today = (clock.now + offset).div_euclid(DAY) * DAY - offset;
    match value {
        "homnay" | "today" => return Some((today, today + DAY)),
        "homqua" | "yesterday" => return Some((today - DAY, today)),
        _ => {}
    }
    if let Some(n) = value.strip_suffix("ngay") {
        let n: u32 = n.parse().ok()?;
        return Some((clock.now - i64::from(n) * DAY, i64::MAX));
    }
    let day = |s: &str| Some(calendar_day(s)? * DAY - offset);
    if let Some((a, b)) = value.split_once("..") {
        let (from, to) = (day(a)?, day(b)? + DAY);
        return (from < to).then_some((from, to));
    }
    if let Some(v) = value.strip_prefix(">=") {
        return Some((day(v)?, i64::MAX));
    }
    if let Some(v) = value.strip_prefix("<=") {
        return Some((i64::MIN, day(v)? + DAY));
    }
    if let Some(v) = value.strip_prefix('>') {
        return Some((day(v)? + DAY, i64::MAX));
    }
    if let Some(v) = value.strip_prefix('<') {
        return Some((i64::MIN, day(v)?));
    }
    let d = day(value)?;
    Some((d, d + DAY))
}

/// Đổi `ngày/tháng/năm` thành số ngày tính từ 1/1/1970.
fn calendar_day(s: &str) -> Option<i64> {
    let mut parts = s.split('/');
    let d: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let y: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1900..=9999).contains(&y) {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days_in_month = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=days_in_month[m as usize - 1]).contains(&d) {
        return None;
    }
    let before_month: i64 = days_in_month[..m as usize - 1].iter().sum();
    let past = y - 1;
    let before_year = past * 365 + past / 4 - past / 100 + past / 400;
    // 719_162 là số ngày từ 1/1/1 đến 1/1/1970.
    Some(before_year + before_month + d - 1 - 719_162)
}
