//! Trạng thái của cửa sổ tìm, không phụ thuộc Windows.

use qc_core::calc::calculate;
use qc_core::dictionary::{Entry, Fit};
use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_core::query::{Atom, Clock, Input, MIN_CONTENT, Query, Test, as_content_search, parse};
use qc_core::text::{accent_form, fold};
use qc_core::units::convert;

use crate::apps::{self, App};
use crate::content::needle::{Needle, Snippet};
use crate::content::scan::{MAX_FOUND, Progress, Skipped};
use crate::format::count;
use crate::history::{History, Item, Past};
use crate::web::Engine;

/// Số dòng nhìn thấy cùng lúc.
pub const ROWS: usize = 8;
const LIMIT: u16 = 50;
const HINT: &str = "↑: lịch sử   Lọc: loai:anh  ext:pdf  size:>100mb  ngay:homnay  path:D:\\Kho  nd:chữ trong file   Từ điển: td   Web: g";
const START_SERVICE: &str = "Khởi động dịch vụ tìm file (Windows sẽ hỏi quyền)";

/// Việc cửa sổ phải làm sau một thao tác. Đường dẫn là WTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Open(Vec<u8>),
    /// Mở thư mục chứa và chọn sẵn mục này.
    Reveal(Vec<u8>),
    RunAsAdmin(Vec<u8>),
    StartService,
    /// Thay chữ trong ô nhập.
    Type(String),
    /// Chép vào bộ nhớ tạm.
    Copy(String),
    /// Mở địa chỉ này bằng trình duyệt mặc định.
    Browse(String),
}

/// Ký hiệu đứng trước một dòng không phải file hay ứng dụng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Search,
    Web,
    Calculator,
    Dictionary,
}

/// Dòng do QCsearch tự tạo: kết quả tính, nghĩa của từ, lời mời ở cuối danh sách.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub symbol: Symbol,
    pub main: String,
    /// Dòng nhỏ bên dưới, có thể trống.
    pub note: String,
    action: Action,
}

impl Card {
    fn offer(symbol: Symbol, main: String, action: Action) -> Self {
        Self { symbol, main, note: String::new(), action }
    }
}

/// Người dùng đang tìm ở đâu.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    /// File, ứng dụng, phép tính.
    Files,
    /// `g ...`
    Web(String),
    /// `td ...`
    Dictionary(String),
}

impl Mode {
    fn of(text: &str) -> Self {
        match parse(text, &Clock { now: 0, utc_offset: 0 }) {
            Ok(Input::Web(q)) => Self::Web(q),
            Ok(Input::Dictionary(word)) => Self::Dictionary(word),
            _ => Self::Files,
        }
    }
}

/// Cách mở một kết quả.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Open,
    /// Mở thư mục chứa.
    Folder,
    Admin,
}

/// Một dòng trong danh sách.
pub enum Line<'a> {
    App(&'a App),
    /// Kèm đoạn chữ khớp nếu là kết quả tìm trong nội dung.
    File(&'a FileHit, Option<&'a Snippet>),
    /// Lời mời: tìm trong nội dung, tìm trên web, hoặc khởi động dịch vụ.
    Offer(&'a Card),
    /// Phép tính hoặc nghĩa của từ.
    Card(&'a Card),
    /// Một mục trong lịch sử.
    Past(&'a Past),
}

/// Các file cần đọc cho một lượt tìm nội dung.
pub struct Job {
    pub id: u32,
    pub needle: Needle,
    pub files: Vec<FileHit>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    /// Người dùng có thể còn đang gõ.
    Typing,
    /// Chờ dịch vụ đưa danh sách file.
    Listing,
    Reading,
    Done,
    Stopped,
}

/// Lượt tìm trong nội dung (`nd:`).
struct Content {
    text: String,
    stage: Stage,
    /// Không có `path:` nên chỉ tìm ở các thư mục quen thuộc.
    usual: bool,
    files: Vec<FileHit>,
    /// Số file sẽ đọc, và tổng số file đáng lẽ phải đọc.
    total: usize,
    all: u64,
    updating: bool,
    /// Ứng với từng mục trong `hits`.
    snippets: Vec<Snippet>,
    checked: usize,
    skipped: Skipped,
}

impl Content {
    fn new(text: String, query: &Query) -> Self {
        let place = |a: &Atom| !a.negated && matches!(a.test, Test::Path(_));
        Self {
            text,
            stage: Stage::Typing,
            usual: query.alternatives.is_empty() || !query.alternatives.iter().all(|side| side.iter().any(place)),
            files: Vec::new(),
            total: 0,
            all: 0,
            updating: false,
            snippets: Vec::new(),
            checked: 0,
            skipped: Skipped::default(),
        }
    }

    fn footer(&self) -> String {
        let found = count(self.snippets.len() as u64);
        let total = count(self.total as u64);
        let mut out = match self.stage {
            Stage::Typing | Stage::Listing => return format!("Sắp tìm “{}” trong nội dung file...", self.text),
            Stage::Reading => {
                let checked = count(self.checked as u64);
                return format!("Đang đọc {checked}/{total} file, thấy {found}{}", self.skipped_note());
            }
            Stage::Stopped => return format!("Đã dừng, thấy {found}"),
            Stage::Done if self.total == 0 => {
                "Không có file nào đọc được chữ (txt, docx, xlsx, pptx, pdf...)".to_owned()
            }
            Stage::Done if self.snippets.len() >= MAX_FOUND => format!("Đã dừng ở {found} file đầu tiên có chữ này"),
            Stage::Done if self.snippets.is_empty() => format!("Không thấy trong {total} file"),
            Stage::Done => format!("Thấy {found} trong {total} file"),
        };
        if self.all > self.total as u64 {
            out += &format!(" (còn {} file chưa đọc vì quá nhiều)", count(self.all - self.total as u64));
        }
        if self.usual {
            out += " ở Desktop, Documents, Downloads";
        }
        out += &self.skipped_note();
        if self.updating {
            out += " (đang đọc ổ nên có thể thiếu)";
        }
        if !self.snippets.is_empty() {
            out += "   Enter: mở";
        } else if self.total > 0 && accent_form(&self.text) != fold(&self.text) {
            out += "   Thử gõ không dấu";
        } else if self.usual {
            out += "   Nơi khác: thêm path:D:\\Kho";
        }
        out
    }

    fn skipped_note(&self) -> String {
        let s = self.skipped;
        let reasons = [(s.big, "quá 50 MB"), (s.cloud, "chỉ có trên OneDrive"), (s.unreadable, "không đọc được")];
        let list: Vec<String> =
            reasons.iter().filter(|(n, _)| *n > 0).map(|(n, why)| format!("{} {why}", count(*n as u64))).collect();
        if list.is_empty() { String::new() } else { format!(" (bỏ qua: {})", list.join(", ")) }
    }
}

/// Dòng phải giữ nguyên lựa chọn sau khi làm mới danh sách.
enum Keep {
    File(Vec<u8>),
    /// Thứ tự trong các lời mời.
    Offer(usize),
}

pub struct View {
    utc_offset: i32,
    /// Nơi tìm nội dung khi không gõ `path:`.
    folders: Vec<String>,
    text: String,
    mode: Mode,
    /// Dấu thập phân của Windows, dùng khi sao chép số.
    decimal: char,
    engine: Engine,
    /// Hỏi gợi ý web cả khi không gõ `g `.
    suggests: bool,
    /// Số của lần gõ gần nhất. Khác `latest`, không đổi khi chỉ làm mới danh sách.
    typed: u32,
    /// Gợi ý cho chữ đang gõ.
    suggested: Vec<String>,
    /// Phép tính hoặc nghĩa của từ, đứng trên cùng.
    cards: Vec<Card>,
    /// Từ chờ tra.
    lookup: Option<String>,
    /// Số của truy vấn mới nhất. Câu trả lời mang số khác bị bỏ qua.
    latest: u32,
    waiting: bool,
    /// Đã bấm Enter khi chưa có kết quả.
    enter: Option<How>,
    keep: Option<Keep>,
    connected: bool,
    apps: Vec<App>,
    /// Vị trí trong `apps` của các ứng dụng khớp, đứng trên file.
    found_apps: Vec<usize>,
    hits: Vec<FileHit>,
    /// `None` khi chưa có câu trả lời nào cho chữ đang gõ.
    total: Option<u64>,
    updating: bool,
    drives: Vec<DriveStatus>,
    selected: usize,
    top: usize,
    notice: Option<String>,
    content: Option<Content>,
    /// Các lời mời ở cuối danh sách.
    offers: Vec<Card>,
    history: History,
    history_changed: bool,
    /// Có ghi thêm vào lịch sử không.
    remembers: bool,
    /// Giờ lúc cửa sổ hiện hoặc lúc mở mục gần nhất, đủ chính xác để tính mục nào mới mở.
    now: u64,
    /// Đang xem lại lịch sử, thay cho danh sách kết quả.
    past: Option<Vec<Past>>,
    /// Đã yêu cầu mở nhưng chưa biết có được không, kèm chữ đã gõ.
    opening: Vec<(Action, String, Item)>,
}

impl View {
    pub fn new(utc_offset: i32, folders: Vec<String>) -> Self {
        Self {
            utc_offset,
            folders,
            text: String::new(),
            mode: Mode::Files,
            decimal: ',',
            engine: Engine::Google,
            suggests: false,
            typed: 0,
            suggested: Vec::new(),
            cards: Vec::new(),
            lookup: None,
            latest: 0,
            waiting: false,
            enter: None,
            keep: None,
            connected: false,
            apps: Vec::new(),
            found_apps: Vec::new(),
            hits: Vec::new(),
            total: None,
            updating: false,
            drives: Vec::new(),
            selected: 0,
            top: 0,
            notice: None,
            content: None,
            offers: Vec::new(),
            history: History::default(),
            history_changed: false,
            remembers: true,
            now: 0,
            past: None,
            opening: Vec::new(),
        }
    }

    pub fn hits(&self) -> &[FileHit] {
        &self.hits
    }

    pub fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        let snippets = self.content.as_ref().map_or(&[][..], |c| &c.snippets);
        let files = self.hits.iter().enumerate().map(|(i, h)| Line::File(h, snippets.get(i)));
        let apps = self.found_apps.iter().map(|i| Line::App(&self.apps[*i]));
        let cards = self.cards.iter().map(Line::Card);
        let offers = self.offers.iter().map(Line::Offer);
        // Đang xem lịch sử thì ô nhập trống, nên các phần khác đều trống.
        self.past.iter().flatten().map(Line::Past).chain(cards).chain(apps).chain(files).chain(offers)
    }

    /// Số dòng trong danh sách.
    pub fn len(&self) -> usize {
        let past = self.past.as_ref().map_or(0, Vec::len);
        past + self.lead() + self.hits.len() + self.offers.len()
    }

    /// Số dòng đứng trên file. Chúng có ngay khi gõ, không chờ dịch vụ.
    fn lead(&self) -> usize {
        self.cards.len() + self.found_apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Dòng đầu tiên nhìn thấy.
    pub fn top(&self) -> usize {
        self.top
    }

    pub fn utc_offset(&self) -> i32 {
        self.utc_offset
    }

    /// Bỏ mọi kết quả đến từ dịch vụ. Phần đứng trên file vẫn giữ vì có ngay tại chỗ.
    fn clear(&mut self) {
        self.hits.clear();
        self.total = None;
        self.updating = false;
        self.waiting = false;
        self.content = None;
        self.offers.clear();
        (self.selected, self.top) = (0, 0);
    }

    fn find_apps(&mut self) {
        let boost = |a: &App| self.history.boost(&a.path, self.now);
        self.found_apps = apps::find(&self.apps, &self.text, boost);
    }

    /// Lời mời ở cuối danh sách, theo những gì đang biết.
    fn make_offers(&mut self) {
        self.offers.clear();
        if self.mode != Mode::Files || self.text.trim().is_empty() || self.content.is_some() {
            return;
        }
        if !self.connected {
            self.offers.push(Card::offer(Symbol::Search, START_SERVICE.into(), Action::StartService));
        }
        self.offers.extend(content_offer(&self.text).filter(|_| self.connected));
        if is_plain(&self.text) {
            self.offers.push(self.web_offer(self.text.trim()));
            self.offer_suggestions();
        }
    }

    fn offer_suggestions(&mut self) {
        for text in &self.suggested {
            let action = Action::Browse(self.engine.search_url(text));
            self.offers.push(Card::offer(Symbol::Search, text.clone(), action));
        }
    }

    fn web_offer(&self, text: &str) -> Card {
        Card::offer(Symbol::Web, format!("Tìm trên web: {text}"), Action::Browse(self.engine.search_url(text)))
    }

    /// Danh sách ứng dụng mới. Dòng đang chọn không đổi.
    pub fn set_apps(&mut self, apps: Vec<App>) {
        let (cards, before) = (self.cards.len(), self.found_apps.len());
        let chosen = self.selected.checked_sub(cards).and_then(|i| self.found_apps.get(i));
        let chosen = chosen.map(|i| self.apps[*i].path.clone());
        let below = !self.is_empty() && self.selected >= cards + before;
        self.apps = apps;
        self.find_apps();
        if let Some(path) = chosen {
            let same = self.found_apps.iter().position(|i| self.apps[*i].path == path);
            self.selected = cards + same.unwrap_or_default();
        } else if below {
            self.selected = self.selected - before + self.found_apps.len();
        }
        self.selected = self.selected.min(self.len().saturating_sub(1));
        self.follow_selection();
    }

    fn ask(&mut self) -> Option<Request> {
        if self.text.trim().is_empty() || !self.connected {
            return None;
        }
        self.waiting = true;
        let body = Ask::Search { limit: LIMIT, utc_offset: self.utc_offset, text: self.text.clone() };
        Some(Request { id: self.latest, body })
    }

    /// Bỏ mọi câu trả lời đang trên đường về.
    fn renumber(&mut self) {
        // Số 0 dành cho yêu cầu trạng thái.
        self.latest = self.latest.checked_add(1).unwrap_or(1);
    }

    /// Chữ trong ô nhập vừa đổi. Trả về truy vấn cần gửi.
    pub fn typed(&mut self, text: &str) -> Option<Request> {
        if text == self.text {
            return None;
        }
        text.clone_into(&mut self.text);
        self.notice = None;
        self.enter = None;
        self.keep = None;
        self.past = None;
        self.renumber();
        self.find_apps();
        (self.selected, self.top) = (0, 0);
        self.lookup = None;
        self.typed = self.latest;
        self.suggested.clear();
        let before = std::mem::replace(&mut self.mode, Mode::of(text));
        match self.mode.clone() {
            Mode::Files => self.cards = self.figures(),
            Mode::Web(q) => {
                self.cards.clear();
                // Gợi ý đang hiện được giữ đến khi có gợi ý mới, để danh sách không giật theo từng phím.
                let old = if matches!(before, Mode::Web(_)) && !q.is_empty() {
                    self.offers.split_off(1.min(self.offers.len()))
                } else {
                    Vec::new()
                };
                self.clear();
                if !q.is_empty() {
                    self.offers.push(self.web_offer(&q));
                    self.offers.extend(old);
                }
                return None;
            }
            Mode::Dictionary(word) => {
                self.clear();
                if word.is_empty() || !matches!(before, Mode::Dictionary(_)) {
                    self.cards.clear();
                }
                self.waiting = !word.is_empty();
                self.lookup = self.waiting.then_some(word);
                return None;
            }
        }
        if let Some(content) = content_of(text) {
            self.clear();
            match content {
                Ok(c) => self.content = Some(c),
                Err(why) => self.notice = Some(why),
            }
            return None;
        }
        if text.trim().is_empty() || !self.connected || self.content.is_some() {
            self.clear();
            self.make_offers();
        }
        self.ask()
    }

    // ----- Phép tính, từ điển, web -----

    pub fn set_decimal(&mut self, mark: char) {
        self.decimal = mark;
    }

    pub fn set_engine(&mut self, engine: Engine) {
        self.engine = engine;
    }

    fn figures(&self) -> Vec<Card> {
        let figure = convert(&self.text).or_else(|| calculate(&self.text));
        let card = |f: qc_core::number::Figure| {
            let copy = |n: String| Action::Copy(n.replace(',', &self.decimal.to_string()));
            Card { symbol: Symbol::Calculator, main: f.main, note: f.note, action: f.copy.map_or(Action::None, copy) }
        };
        figure.map(card).into_iter().collect()
    }

    /// Từ cần tra và số của lượt tra, trả về đúng một lần.
    pub fn take_lookup(&mut self) -> Option<(u32, String)> {
        Some((self.latest, self.lookup.take()?))
    }

    /// Các mục tìm được; `None` nếu không có file từ điển.
    pub fn words(&mut self, id: u32, found: Option<Vec<Entry>>) -> Action {
        if id != self.latest || !matches!(self.mode, Mode::Dictionary(_)) {
            return Action::None;
        }
        self.waiting = false;
        let Some(found) = found else {
            self.cards.clear();
            self.enter = None;
            self.notice = Some("Thiếu file từ điển (tu-dien.qcd). Hãy cài lại QCsearch.".into());
            return Action::None;
        };
        self.cards = cards_of(found);
        (self.selected, self.top) = (0, 0);
        self.enter.take().map_or(Action::None, |how| self.enter(how))
    }

    /// Hỏi gợi ý cho mọi chữ đang gõ, không chỉ sau `g `.
    pub fn suggest_always(&mut self, on: bool) {
        self.suggests = on;
    }

    /// Câu cần hỏi gợi ý sau khi người dùng ngừng gõ. Không bao giờ gửi đường dẫn hay câu có bộ lọc.
    pub fn wants_suggestions(&self) -> Option<(u32, Engine, String)> {
        let text = match &self.mode {
            Mode::Web(q) => q,
            Mode::Files if self.suggests && self.cards.is_empty() && is_plain(&self.text) => self.text.trim(),
            _ => return None,
        };
        let least = if self.mode == Mode::Files { 2 } else { 1 };
        let fine = text.chars().count() >= least && !text.contains('\\');
        fine.then(|| (self.typed, self.engine, text.to_owned()))
    }

    /// Gợi ý vừa đến, nằm dưới mọi dòng khác nên dòng đang chọn không đổi.
    pub fn suggestions(&mut self, id: u32, list: Vec<String>) {
        if id != self.typed {
            return;
        }
        let typed = accent_form(if let Mode::Web(q) = &self.mode { q } else { self.text.trim() });
        self.suggested = list.into_iter().filter(|t| accent_form(t) != typed).take(ROWS - 1).collect();
        if matches!(self.mode, Mode::Web(_)) {
            self.offers.truncate(1);
            self.offer_suggestions();
            self.step(0);
        } else if self.total.is_some() || !self.connected {
            // Chưa có kết quả file thì để dành, thêm vào cùng lúc với chúng.
            self.make_offers();
        }
    }

    /// Đường dẫn của file, thư mục đang chọn.
    pub fn path(&self) -> Option<String> {
        let path = match self.lines().nth(self.selected)? {
            Line::File(h, _) => &h.path,
            Line::Past(Past::Opened(item, _)) if item.app.is_none() => &item.path,
            _ => return None,
        };
        Some(String::from_utf8_lossy(path).into_owned())
    }

    /// Đã gõ câu tìm nội dung nhưng chưa bắt đầu. Đợi người dùng ngừng gõ rồi gọi [`Self::start_content`].
    pub fn is_typing_content(&self) -> bool {
        self.content.as_ref().is_some_and(|c| c.stage == Stage::Typing)
    }

    pub fn start_content(&mut self) -> Option<Request> {
        let content = self.content.as_mut().filter(|c| self.connected && c.stage == Stage::Typing)?;
        content.stage = Stage::Listing;
        self.waiting = true;
        let body = Ask::Content { utc_offset: self.utc_offset, text: self.text.clone(), folders: self.folders.clone() };
        Some(Request { id: self.latest, body })
    }

    /// Các file cần đọc, trả về đúng một lần khi danh sách đã đủ.
    pub fn take_job(&mut self) -> Option<Job> {
        let c = self.content.as_mut().filter(|c| c.stage == Stage::Reading && !c.files.is_empty())?;
        Some(Job { id: self.latest, needle: Needle::new(&c.text)?, files: std::mem::take(&mut c.files) })
    }

    /// Tin mới từ việc đọc file. Kết quả được thêm vào cuối nên dòng đang chọn không đổi.
    pub fn progress(&mut self, id: u32, p: Progress) {
        let Some(c) = self.content.as_mut().filter(|c| id == self.latest && c.stage == Stage::Reading) else { return };
        (c.checked, c.skipped) = (p.checked, p.skipped);
        for (hit, snippet) in p.found {
            self.hits.push(hit);
            c.snippets.push(snippet);
        }
        if p.done {
            c.stage = Stage::Done;
        }
    }

    /// Cửa sổ ẩn: thôi tìm trong nội dung (giữ những gì đã thấy) và thôi xem lịch sử.
    pub fn stop(&mut self) {
        self.leave_history();
        if let Some(c) = self.content.as_mut().filter(|c| c.stage != Stage::Done) {
            c.stage = Stage::Stopped;
            c.files = Vec::new();
            self.waiting = false;
        }
    }

    /// Hỏi lại chữ đang có, giữ mục đang chọn.
    pub fn refresh(&mut self) -> Option<Request> {
        if self.mode != Mode::Files || content_of(&self.text).is_some() {
            return None;
        }
        // Đang chọn phần trên file thì câu trả lời không làm đổi phần đó.
        self.keep = self.selected.checked_sub(self.lead()).and_then(|i| match self.hits.get(i) {
            Some(h) => Some(Keep::File(h.path.clone())),
            None => (!self.offers.is_empty()).then(|| Keep::Offer(i - self.hits.len())),
        });
        self.renumber();
        self.ask()
    }

    pub fn answer(&mut self, response: Response) -> Action {
        if let Answer::Status(drives) = response.body {
            self.drives = drives;
            return Action::None;
        }
        if response.id != self.latest || !self.waiting {
            return Action::None;
        }
        if let Answer::Candidates { total, more, updating, files } = response.body {
            if let Some(c) = &mut self.content {
                c.files.extend(files);
                if !more {
                    self.waiting = false;
                    (c.total, c.all, c.updating) = (c.files.len(), total, updating);
                    c.stage = if c.files.is_empty() { Stage::Done } else { Stage::Reading };
                }
            }
            return Action::None;
        }
        // Đã đi xuống phần file thì chọn file đầu tiên của câu trả lời mới, không quay lên trên.
        let first = self.selected.min(self.lead());
        self.clear();
        self.selected = first;
        let enter = self.enter.take();
        match response.body {
            Answer::Files { total, updating, hits } => {
                self.make_offers();
                self.selected = match self.keep.take() {
                    Some(Keep::File(path)) => {
                        self.lead() + hits.iter().position(|h| h.path == path).unwrap_or_default()
                    }
                    Some(Keep::Offer(i)) => self.lead() + hits.len() + i,
                    None => first,
                };
                (self.total, self.updating, self.hits) = (Some(total), updating, hits);
                self.selected = self.selected.min(self.len().saturating_sub(1));
                self.follow_selection();
            }
            Answer::BadQuery(why) => self.notice = Some(why),
            Answer::Candidates { .. } | Answer::Status(_) | Answer::Scope { .. } => {}
        }
        // Enter bấm trước khi có kết quả chỉ để mở file, không để nhận lời mời chưa ai nhìn thấy.
        let is_offer = self.selected >= self.lead() + self.hits.len();
        enter.filter(|_| !is_offer).map_or(Action::None, |how| self.enter(how))
    }

    /// Đã nối được dịch vụ. Trả về câu cần hỏi lại, nếu có.
    pub fn connected(&mut self) -> Option<Request> {
        self.connected = true;
        if self.mode != Mode::Files {
            return None;
        }
        self.offers.clear();
        self.selected = self.selected.min(self.len().saturating_sub(1));
        if let Some(Ok(c)) = content_of(&self.text) {
            self.renumber();
            self.clear();
            self.content = Some(c);
            return self.start_content();
        }
        self.refresh()
    }

    pub fn disconnected(&mut self) {
        self.connected = false;
        self.drives.clear();
        if self.mode != Mode::Files {
            return;
        }
        self.enter = None;
        self.clear();
        self.make_offers();
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Có ổ đang quét nên cần hỏi lại sau ít lâu.
    pub fn needs_refresh(&self) -> bool {
        let busy = |d: &DriveStatus| matches!(d.state, DriveState::Scanning | DriveState::Updating);
        self.updating && (self.drives.is_empty() || self.drives.iter().any(busy))
    }

    pub fn enter(&mut self, how: How) -> Action {
        if !self.connected && self.is_empty() && self.mode == Mode::Files {
            return Action::StartService;
        }
        // Tìm nội dung có thể lâu; không mở bất ngờ một file đến sau.
        let settled = self.mode == Mode::Files && self.selected < self.lead();
        if self.waiting && self.content.is_none() && !settled {
            self.enter = Some(how);
            return Action::None;
        }
        self.act_on(self.selected, how)
    }

    /// Bấm chuột vào dòng `row`: mở đúng thứ đang nhìn thấy, kể cả khi danh sách mới sắp tới.
    pub fn click(&mut self, row: usize, how: How) -> Action {
        if self.point(row) { self.act_on(self.selected, how) } else { Action::None }
    }

    fn act_on(&mut self, row: usize, how: How) -> Action {
        let item = match self.lines().nth(row) {
            Some(Line::App(a)) => Item { path: a.path.clone(), app: Some(a.name.clone()), is_dir: false },
            Some(Line::File(h, _)) => Item { path: h.path.clone(), app: None, is_dir: h.is_dir },
            Some(Line::Past(Past::Opened(item, _))) => item.clone(),
            Some(Line::Past(Past::Query(text))) => return Action::Type(text.clone()),
            Some(Line::Offer(c) | Line::Card(c)) => return c.action.clone(),
            None => return Action::None,
        };
        let path = item.path.clone();
        let action = match how {
            How::Open => Action::Open(path),
            How::Folder => Action::Reveal(path),
            How::Admin => Action::RunAsAdmin(path),
        };
        self.opening.push((action.clone(), self.text.clone(), item));
        action
    }

    /// Việc `action` đã làm xong. Mở được thì ghi vào lịch sử.
    pub fn done(&mut self, action: &Action, ok: bool, now: u64) {
        let Some(i) = self.opening.iter().position(|(a, ..)| a == action) else { return };
        let (_, text, item) = self.opening.remove(i);
        self.now = now;
        if ok && self.remembers {
            self.history.add(&text, item, now);
            self.history_changed = true;
        }
    }

    // ----- Lịch sử -----

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn set_history(&mut self, history: History) {
        self.history = history;
    }

    /// Bật hoặc tắt việc ghi thêm. Những gì đã ghi vẫn còn cho đến khi xóa.
    pub fn keep_history(&mut self, on: bool) {
        self.remembers = on;
    }

    /// Nội dung file lịch sử cần ghi, nếu có thay đổi từ lần gọi trước.
    pub fn take_changed_history(&mut self) -> Option<Vec<u8>> {
        std::mem::take(&mut self.history_changed).then(|| self.history.encode())
    }

    /// Báo cho dịch vụ biết file nào hay mở, mỗi lần cửa sổ hiện. Không có câu trả lời.
    pub fn usage(&mut self, now: u64) -> Request {
        self.now = now;
        Request { id: 0, body: Ask::Usage(self.history.usage(now)) }
    }

    /// Phím ↑ khi ô nhập trống: xem lại lịch sử. `false` nếu phím này chỉ để di chuyển.
    pub fn recall(&mut self) -> bool {
        if !self.text.trim().is_empty() || self.past.is_some() {
            return false;
        }
        if self.history.is_empty() {
            let why = if self.remembers { "Chưa có lịch sử." } else { "Lịch sử đang tắt." };
            self.notice = Some(why.into());
        } else {
            self.notice = None;
            self.past = Some(self.history.recent());
        }
        (self.selected, self.top) = (0, 0);
        true
    }

    /// `false` nếu không đang xem lịch sử.
    pub fn leave_history(&mut self) -> bool {
        let was = self.past.take().is_some();
        if was {
            (self.selected, self.top) = (0, 0);
        }
        was
    }

    /// Xóa mục lịch sử đang chọn. `false` nếu không đang xem lịch sử.
    pub fn delete(&mut self) -> bool {
        let Some(past) = &mut self.past else { return false };
        if self.selected < past.len() {
            self.history.remove(&past.remove(self.selected));
            self.history_changed = true;
        }
        if past.is_empty() {
            self.past = None;
        }
        self.step(0);
        true
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_changed = true;
        self.leave_history();
    }

    fn follow_selection(&mut self) {
        self.top = self.top.clamp((self.selected + 1).saturating_sub(ROWS), self.selected);
    }

    pub fn step(&mut self, by: isize) {
        self.selected = self.selected.saturating_add_signed(by).min(self.len().saturating_sub(1));
        self.follow_selection();
    }

    pub fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.len().saturating_sub(ROWS));
        self.selected = self.selected.clamp(self.top, self.top + ROWS - 1).min(self.len().saturating_sub(1));
    }

    /// Chuột ở dòng thứ `row` trên màn hình. `false` nếu ở đó không có kết quả.
    pub fn point(&mut self, row: usize) -> bool {
        let inside = row < ROWS && self.top + row < self.len();
        if inside {
            self.selected = self.top + row;
        }
        inside
    }

    /// Hiện một thông báo cho đến khi gõ tiếp.
    pub fn notice(&mut self, text: String) {
        self.notice = Some(text);
    }

    /// Quên trạng thái ổ đã biết, để lần tới hỏi lại.
    pub fn forget_drives(&mut self) {
        self.drives.clear();
    }

    /// Dòng chữ nhỏ dưới cùng.
    pub fn footer(&self) -> String {
        if let Some(n) = &self.notice {
            return n.clone();
        }
        if self.past.is_some() {
            let off = if self.remembers { "" } else { "   (đang tắt ghi thêm)" };
            return format!("Lịch sử   Enter: mở hoặc tìm lại   Delete: xóa mục này   Esc: thoát{off}");
        }
        match &self.mode {
            Mode::Files => {}
            Mode::Web(q) if q.is_empty() => return "Gõ điều cần tìm trên web".into(),
            Mode::Web(_) => return format!("Enter: mở bằng trình duyệt   Gợi ý lấy từ {}", self.engine.name()),
            Mode::Dictionary(word) if word.is_empty() => return "Gõ từ tiếng Anh hoặc tiếng Việt cần tra".into(),
            Mode::Dictionary(_) if self.waiting && self.cards.is_empty() => return "Đang tra...".into(),
            Mode::Dictionary(_) if self.cards.is_empty() => return "Không có trong từ điển".into(),
            Mode::Dictionary(_) => {
                return "Enter: chép nghĩa   Dữ liệu: FVDP, OVDP (Hồ Ngọc Đức và cộng sự), GPL".into();
            }
        }
        if !self.connected && self.lead() > 0 {
            return "Dịch vụ tìm file chưa chạy nên chưa tìm được file.".into();
        }
        if !self.connected {
            return "Dịch vụ tìm file chưa chạy. Bấm Enter để khởi động (Windows sẽ hỏi quyền).".into();
        }
        if let Some(c) = &self.content {
            return c.footer();
        }
        let copies = self.selected < self.cards.len() && self.cards[self.selected].action != Action::None;
        let Some(total) = self.total else {
            return if copies { "Enter: chép kết quả".into() } else { HINT.into() };
        };
        let mut out = match total {
            0 if copies => "Enter: chép kết quả".to_owned(),
            n if copies => format!("Enter: chép kết quả   {} file bên dưới", count(n)),
            0 if !self.found_apps.is_empty() => "Không có file nào   Enter: mở ứng dụng".to_owned(),
            0 => "Không tìm thấy".to_owned(),
            n => format!("{} kết quả   Enter: mở   Ctrl+Enter: mở thư mục chứa", count(n)),
        };
        if self.updating {
            out += &self.drive_note();
        }
        out
    }

    fn drive_note(&self) -> String {
        let failed = self.drives.iter().find(|d| d.state == DriveState::Failed);
        let busy: Vec<String> = self
            .drives
            .iter()
            .filter(|d| matches!(d.state, DriveState::Scanning | DriveState::Updating))
            .map(|d| format!("{}:", d.letter))
            .collect();
        match failed {
            _ if !busy.is_empty() => format!("   (đang đọc ổ {})", busy.join(" ")),
            Some(d) => format!("   (không đọc được ổ {}: {})", d.letter, d.problem),
            None => "   (đang cập nhật)".into(),
        }
    }
}

/// `None` nếu không phải câu tìm nội dung, kể cả khi sai cú pháp (dịch vụ sẽ giải thích lỗi).
fn content_of(text: &str) -> Option<Result<Content, String>> {
    let Ok(Input::Files(mut query)) = parse(text, &Clock { now: 0, utc_offset: 0 }) else { return None };
    let words = query.content.take()?;
    Some(match Needle::new(&words) {
        Some(_) => Ok(Content::new(words, &query)),
        None => Err(format!("Gõ ít nhất {MIN_CONTENT} chữ sau nd:")),
    })
}

fn content_offer(text: &str) -> Option<Card> {
    let search = as_content_search(text)?;
    let words = content_of(&search)?.ok()?.text;
    Some(Card::offer(Symbol::Search, format!("Tìm “{words}” trong nội dung file"), Action::Type(search)))
}

/// Chỉ có chữ, không có bộ lọc hay phép loại trừ, nên có nghĩa khi tìm trên web.
fn is_plain(text: &str) -> bool {
    let Ok(Input::Files(q)) = parse(text, &Clock { now: 0, utc_offset: 0 }) else { return false };
    let words =
        |side: &Vec<Atom>| side.iter().all(|a| !a.negated && matches!(a.test, Test::Text(_) | Test::Wildcard(_)));
    q.content.is_none() && q.alternatives.len() == 1 && q.alternatives.iter().all(words)
}

/// Nghĩa của từ đúng như đã gõ, rồi đến các từ gần giống.
fn cards_of(found: Vec<Entry>) -> Vec<Card> {
    let same = found.iter().filter(|e| e.fit != Fit::Longer).count();
    // Gõ không dấu mà chỉ có một từ hợp thì không bắt chọn thêm lần nữa.
    let open = |e: &Entry| e.fit == Fit::Exact || (e.fit == Fit::Accents && same == 1);
    let mut cards = Vec::new();
    for e in &found {
        if !open(e) {
            let meanings: Vec<&str> = e.senses.iter().take(3).map(|s| s.meaning.as_str()).collect();
            let action = Action::Type(format!("td {}", e.word));
            cards.push(Card { symbol: Symbol::Search, main: e.word.clone(), note: meanings.join("; "), action });
            continue;
        }
        for (i, s) in e.senses.iter().enumerate() {
            let word = if i == 0 { format!("{} {}", e.word, e.sound) } else { String::new() };
            let parts = [word.trim(), &s.kind, &s.phrase, &s.example];
            let note = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
            let action =
                if s.see.is_empty() { Action::Copy(s.meaning.clone()) } else { Action::Type(format!("td {}", s.see)) };
            cards.push(Card { symbol: Symbol::Dictionary, main: s.meaning.clone(), note, action });
        }
    }
    cards
}
