//! Trạng thái của cửa sổ tìm, không phụ thuộc Windows.

use std::path::PathBuf;

use qc_core::calc::calculate;
use qc_core::dictionary::{Entry, Fit};
use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_core::query::{
    Atom, Clock, Input, MIN_CONTENT, Query, Test, as_content_search, narrowed, parse, with_filter, with_words,
};
use qc_core::text::{accent_form, fold};
use qc_core::units::convert;

use crate::apps::{self, App};
use crate::content::needle::{Needle, Snippet};
use crate::content::scan::{MAX_FOUND, Progress, Skipped};
use crate::format::count;
use crate::history::{History, Item, Past};
use crate::home::{self, Arrow, Drop, Layout, Place};
use crate::pins::{Pin, Pins};
use crate::start_layout;
use crate::web::Engine;

/// Số dòng nhìn thấy cùng lúc.
pub const ROWS: usize = 8;
const LIMIT: u16 = 50;
/// Khi tìm mọi thứ, chữ ngắn hơn mức này không được tìm trong nội dung file: khớp quá nhiều, đọc tốn công.
const MIN_INSIDE: usize = 3;
/// Số file có chữ bên trong được nêu ra khi tìm mọi thứ.
const MAX_INSIDE: usize = 20;
const HINT: &str = "Tab: đổi mục   ↑: lịch sử   Enter: mở   Ctrl+Enter: mở thư mục chứa   Ctrl+dấu phẩy: Cài đặt";
const ADMIN_HINT: &str = "   Ctrl+Shift+Enter: mở bằng quyền admin";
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
    /// Chuyển sang mục này và thay chữ trong ô nhập.
    Look(Scope, String),
    /// Chép vào bộ nhớ tạm.
    Copy(String),
    /// Mở địa chỉ này bằng trình duyệt mặc định.
    Browse(String),
    Power(Power),
    /// Nhờ Windows ghi các ô đang ghim ở menu Start của nó ra file này.
    ExportStart(PathBuf),
    /// Lấy các ứng dụng đang ghim ở menu Start của Windows.
    Import,
}

/// Khóa, ngủ, tắt máy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    ShutDown,
    Restart,
    SignOut,
    /// Hộp tắt máy của Windows, có cả lựa chọn cập nhật.
    Dialog,
}

impl Power {
    /// Các mục trong trang Nguồn.
    const LIST: [Self; 4] = [Self::ShutDown, Self::Restart, Self::SignOut, Self::Dialog];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lock => "Khóa",
            Self::Sleep => "Ngủ",
            Self::ShutDown => "Tắt máy",
            Self::Restart => "Khởi động lại",
            Self::SignOut => "Đăng xuất",
            Self::Dialog => "Hộp tắt máy của Windows",
        }
    }

    /// Các việc này đóng mọi ứng dụng nên phải chọn hai lần.
    pub fn asks_twice(self) -> bool {
        matches!(self, Self::ShutDown | Self::Restart | Self::SignOut)
    }
}

fn again(p: Power) -> String {
    format!("Bấm lần nữa để {}", p.name().to_lowercase())
}

/// Trang đang hiện ở menu Start khi chưa gõ gì.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    /// Bảng ghim.
    #[default]
    Pins,
    /// Mọi ứng dụng, theo thứ tự chữ cái.
    Apps,
    Power,
}

/// Cửa sổ được mở bằng đường nào.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Door {
    /// Để tìm: Win+Space, Win+S.
    #[default]
    Search,
    /// Thay menu Start: phím Windows, nút Start. Khi chưa gõ thì hiện bảng ghim.
    Start,
}

/// Mục đang chọn ở hàng nút dưới ô nhập, thay cho việc phải nhớ các từ khóa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Apps,
    Documents,
    Images,
    Videos,
    Music,
    Folders,
    Inside,
    Dictionary,
    Web,
}

impl Scope {
    pub const ALL: [Self; 10] = [
        Self::All,
        Self::Apps,
        Self::Documents,
        Self::Images,
        Self::Videos,
        Self::Music,
        Self::Folders,
        Self::Inside,
        Self::Dictionary,
        Self::Web,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "Tất cả",
            Self::Apps => "Ứng dụng",
            Self::Documents => "Tài liệu",
            Self::Images => "Ảnh",
            Self::Videos => "Video",
            Self::Music => "Nhạc",
            Self::Folders => "Thư mục",
            Self::Inside => "Trong file",
            Self::Dictionary => "Từ điển",
            Self::Web => "Web",
        }
    }

    /// Câu tìm đầy đủ cho chữ đã gõ khi đang ở mục này.
    fn query(self, typed: &str) -> String {
        match self {
            Self::All | Self::Apps => typed.to_owned(),
            Self::Documents => narrowed(typed, "loai:tailieu"),
            Self::Images => narrowed(typed, "loai:anh"),
            Self::Videos => narrowed(typed, "loai:video"),
            Self::Music => narrowed(typed, "loai:nhac"),
            Self::Folders => narrowed(typed, "loai:thumuc"),
            Self::Inside if typed.trim().is_empty() || content_of(typed).is_some() => typed.to_owned(),
            Self::Inside => as_content_search(typed).unwrap_or_else(|| format!("nd:{typed}")),
            Self::Dictionary => format!("td {typed}"),
            Self::Web => format!("g {typed}"),
        }
    }
}

/// Ký hiệu đứng trước một dòng không phải file hay ứng dụng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    Search,
    Web,
    Calculator,
    Dictionary,
    Pin,
    Power(Power),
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
    /// Chỉ ứng dụng.
    Apps,
    /// `g ...`
    Web(String),
    /// `td ...`
    Dictionary(String),
}

impl Mode {
    fn of(scope: Scope, text: &str) -> Self {
        if scope == Scope::Apps {
            return Self::Apps;
        }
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

/// Các loại file Windows cho chạy bằng quyền admin.
const PROGRAMS: [&[u8]; 6] = [b".exe", b".bat", b".cmd", b".lnk", b".msc", b".cpl"];

/// Windows chỉ cho ứng dụng và chương trình chạy bằng quyền admin, không cho tài liệu hay thư mục.
pub fn can_be_admin(item: &Item) -> bool {
    let is_program = |end: &&[u8]| {
        item.path.len().checked_sub(end.len()).is_some_and(|at| item.path[at..].eq_ignore_ascii_case(end))
    };
    item.app.is_some() || (!item.is_dir && PROGRAMS.iter().any(is_program))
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

/// Thứ nằm ở một điểm trên bảng ghim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeSpot {
    /// Các ô ghim được đếm trước, rồi đến các dòng.
    Line(usize),
    /// Tên của nhóm thứ mấy.
    Group(usize),
}

/// Các file cần đọc cho một lượt tìm nội dung.
pub struct Job {
    pub id: u32,
    pub needle: Needle,
    pub files: Vec<FileHit>,
    /// Thấy đủ chừng này file thì dừng.
    pub most: usize,
    /// Người dùng chủ ý tìm trong file nên chờ được: nhận dạng luôn các ảnh chưa đọc.
    pub patient: bool,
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
    /// Đang nhận dạng ảnh.
    pictures: bool,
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
            pictures: false,
        }
    }

    fn footer(&self) -> String {
        let found = count(self.snippets.len() as u64);
        let total = count(self.total as u64);
        let mut out = match self.stage {
            Stage::Typing | Stage::Listing => return format!("Sắp tìm “{}” trong nội dung file...", self.text),
            Stage::Reading => {
                let checked = count(self.checked as u64);
                let what =
                    if self.pictures { "Đang nhận dạng chữ trong ảnh, đã đọc" } else { "Đang đọc" };
                return format!("{what} {checked}/{total} file, thấy {found}{}", self.skipped_note());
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
            out += " ở Desktop, Documents, Downloads, Pictures";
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
            out += "   Nơi khác: bấm nút lọc, chọn thư mục";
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

/// Tìm luôn trong nội dung khi đang tìm mọi thứ. Kết quả đứng ngay dưới các file khớp tên.
struct Inside {
    /// Số của lượt tìm, khác `View::latest` vì danh sách file vẫn được làm mới trong lúc này.
    id: u32,
    /// Câu gửi cho dịch vụ và chữ cần tìm.
    query: String,
    text: String,
    stage: Stage,
    files: Vec<FileHit>,
    found: Vec<(FileHit, Snippet)>,
}

/// Dòng phải giữ nguyên lựa chọn sau khi làm mới danh sách.
enum Keep {
    File(Vec<u8>),
    /// Thứ tự trong các dòng đứng dưới file.
    Below(usize),
}

pub struct View {
    utc_offset: i32,
    /// Nơi tìm nội dung khi không gõ `path:`.
    folders: Vec<String>,
    scope: Scope,
    /// Chữ trong ô nhập.
    text: String,
    /// Câu tìm đầy đủ, gồm cả bộ lọc của mục đang chọn.
    query: String,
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
    /// Nghĩa của chữ đang gõ khi tìm mọi thứ.
    meaning: Option<Card>,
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
    /// Người dùng đã tự chọn dòng từ lúc gõ. Chưa chọn thì dòng đầu tiên luôn được chọn.
    chose: bool,
    top: usize,
    notice: Option<String>,
    content: Option<Content>,
    /// Có tự tìm trong nội dung khi tìm mọi thứ không.
    looks_inside: bool,
    /// Tìm cả chữ trong ảnh và PDF quét.
    reads_pictures: bool,
    inside: Option<Inside>,
    /// Đã hỏi chữ gần giống cho chữ đang gõ chưa.
    asked_similar: bool,
    /// Các cách sửa chữ đang gõ, khi nó không có kết quả.
    similar: Vec<String>,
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
    /// Chưa gõ gì thì hiện các mục mở gần đây.
    shows_recent: bool,
    /// Các mục đó; trống khi đã gõ chữ hoặc khi tắt.
    recent: Vec<Past>,
    /// Đã yêu cầu mở nhưng chưa biết có được không, kèm chữ đã gõ.
    opening: Vec<(Action, String, Item)>,
    door: Door,
    page: Page,
    /// Lời mời lấy các ứng dụng đang ghim ở menu Start của Windows; `None` khi không mời.
    import: Option<Card>,
    /// Ô đang kéo và chỗ sẽ thả.
    drag: Option<(usize, Option<Drop>)>,
    /// Việc đã chọn một lần, đang chờ chọn lần nữa.
    armed: Option<Power>,
    /// Số dòng nhìn thấy cùng lúc.
    rows: usize,
    /// Chiều cao dành cho bảng ghim, ở 96 DPI.
    room: i32,
    pins: Pins,
    pins_changed: bool,
    /// Bảng ghim đã cuộn chừng nào, ở 96 DPI.
    offset: i32,
    /// Đã có danh sách ứng dụng của máy.
    knows_apps: bool,
}

impl View {
    pub fn new(utc_offset: i32, folders: Vec<String>) -> Self {
        Self {
            utc_offset,
            folders,
            scope: Scope::All,
            text: String::new(),
            query: String::new(),
            mode: Mode::Files,
            decimal: ',',
            engine: Engine::Google,
            suggests: false,
            typed: 0,
            suggested: Vec::new(),
            cards: Vec::new(),
            lookup: None,
            meaning: None,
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
            chose: false,
            top: 0,
            notice: None,
            content: None,
            looks_inside: false,
            reads_pictures: true,
            inside: None,
            asked_similar: false,
            similar: Vec::new(),
            offers: Vec::new(),
            history: History::default(),
            history_changed: false,
            remembers: true,
            now: 0,
            past: None,
            shows_recent: false,
            recent: Vec::new(),
            opening: Vec::new(),
            door: Door::Search,
            page: Page::Pins,
            import: None,
            drag: None,
            armed: None,
            rows: ROWS,
            room: ROWS as i32 * home::ROW,
            pins: Pins::default(),
            pins_changed: false,
            offset: 0,
            knows_apps: false,
        }
    }

    pub fn hits(&self) -> &[FileHit] {
        &self.hits
    }

    /// Danh sách dưới ô nhập, chưa kể các ô ghim đứng trước nó.
    pub fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        let snippets = self.content.as_ref().map_or(&[][..], |c| &c.snippets);
        let files = self.hits.iter().enumerate().map(|(i, h)| Line::File(h, snippets.get(i)));
        let apps = self.found_apps.iter().map(|i| Line::App(&self.apps[*i]));
        let cards = self.cards.iter().map(Line::Card);
        let inside = self.inside.iter().flat_map(|c| &c.found).map(|(h, s)| Line::File(h, Some(s)));
        let offers = self.offers.iter().map(Line::Offer);
        // Đang xem lịch sử hay mục mở gần đây thì ô nhập trống, nên các phần khác đều trống.
        self.past_lines()
            .iter()
            .map(Line::Past)
            .chain(cards)
            .chain(apps)
            .chain(files)
            .chain(inside)
            .chain(offers)
            .chain(self.invitation().map(Line::Offer))
    }

    /// Dòng đang chọn; `None` nếu đang chọn một ô ghim.
    fn line(&self) -> Option<Line<'_>> {
        self.lines().nth(self.selected.checked_sub(self.pinned())?)
    }

    /// Số ô ghim đang hiện và số dòng trong danh sách.
    pub fn len(&self) -> usize {
        self.pinned()
            + self.past_lines().len()
            + self.lead()
            + self.hits.len()
            + self.found_inside()
            + self.offers.len()
            + usize::from(self.invitation().is_some())
    }

    /// Lịch sử đang xem, hoặc các mục mở gần đây khi chưa gõ gì.
    fn past_lines(&self) -> &[Past] {
        self.past.as_deref().unwrap_or(&self.recent)
    }

    fn found_inside(&self) -> usize {
        self.inside.as_ref().map_or(0, |c| c.found.len())
    }

    /// Số dòng đứng trên file. Chúng có ngay khi gõ, không chờ dịch vụ.
    fn lead(&self) -> usize {
        self.cards.len() + self.found_apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Chữ trong ô nhập.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Mục cần tô sáng. Gõ thẳng `td `, `g `, `nd:` cũng làm sáng đúng mục.
    pub fn scope(&self) -> Scope {
        match &self.mode {
            Mode::Web(_) => Scope::Web,
            Mode::Dictionary(_) => Scope::Dictionary,
            _ if self.content.is_some() => Scope::Inside,
            _ => self.scope,
        }
    }

    /// Mục đã chọn bằng nút, không kể mục suy ra từ chữ đã gõ.
    pub fn chosen_scope(&self) -> Scope {
        self.scope
    }

    /// Mục cách mục đang chọn `by` nút, đi vòng.
    pub fn next_scope(&self, by: isize) -> Scope {
        let at = Scope::ALL.iter().position(|s| *s == self.scope()).unwrap_or(0) as isize;
        Scope::ALL[(at + by).rem_euclid(Scope::ALL.len() as isize) as usize]
    }

    /// Chuyển sang `scope` với chữ `text`. Trả về truy vấn cần gửi.
    pub fn look(&mut self, scope: Scope, text: &str) -> Option<Request> {
        self.scope = scope;
        self.change(text)
    }

    /// Chữ sau khi chọn một bộ lọc từ menu, và mục để dùng nó. `None`: bỏ hết bộ lọc.
    pub fn filtered(&self, filter: Option<&str>) -> (Scope, String) {
        let scope = match self.scope() {
            // Ở các mục này bộ lọc không có nghĩa.
            Scope::Apps | Scope::Dictionary | Scope::Web => Scope::All,
            _ => self.scope,
        };
        let text = match filter {
            Some(f) => with_filter(&self.text, f),
            None => ["ngay:", "size:", "ext:", "path:"].iter().fold(self.text.clone(), |t, f| with_filter(&t, f)),
        };
        (scope, text)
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
        self.disarm();
        (self.selected, self.top) = (0, 0);
    }

    fn find_apps(&mut self) {
        let boost = |a: &App| self.history.boost(&a.path, self.now);
        self.found_apps = match self.scope {
            _ if self.page == Page::Apps => apps::by_name(&self.apps),
            Scope::All => apps::find(&self.apps, &self.query, apps::SHOWN, boost),
            Scope::Apps => apps::find(&self.apps, &self.query, usize::from(LIMIT), boost),
            _ => Vec::new(),
        };
    }

    /// Lời mời ở cuối danh sách, theo những gì đang biết.
    fn make_offers(&mut self) {
        self.offers.clear();
        if self.mode != Mode::Files || self.is_blank() || self.content.is_some() {
            return;
        }
        for text in &self.similar {
            let action = Action::Look(self.scope, text.clone());
            let note = "Gợi ý vì không tìm thấy chữ đã gõ".into();
            self.offers
                .push(Card { symbol: Symbol::Search, main: format!("Có phải bạn tìm: {text}"), note, action });
        }
        if !self.connected {
            self.offers.push(Card::offer(Symbol::Search, START_SERVICE.into(), Action::StartService));
        }
        self.offers.extend(
            content_offer(&self.query).filter(|_| self.connected && self.scope == Scope::All && self.inside.is_none()),
        );
        self.offers.extend(self.meaning.clone());
        if is_plain(&self.query) {
            self.offers.push(self.web_offer(self.query.trim()));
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
        self.knows_apps = !apps.is_empty();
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

    /// Chưa gõ gì thì không liệt kê gì, dù đang ở mục nào.
    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    fn ask(&mut self) -> Option<Request> {
        if self.is_blank() || !self.connected {
            return None;
        }
        self.waiting = true;
        let body = Ask::Search { limit: LIMIT, utc_offset: self.utc_offset, text: self.query.clone() };
        Some(Request { id: self.latest, body })
    }

    /// Bỏ mọi câu trả lời đang trên đường về.
    fn renumber(&mut self) {
        // Số 0 dành cho yêu cầu trạng thái.
        self.latest = self.latest.checked_add(1).unwrap_or(1);
    }

    /// Chữ trong ô nhập vừa đổi. Trả về truy vấn cần gửi.
    pub fn typed(&mut self, text: &str) -> Option<Request> {
        if text == self.text { None } else { self.change(text) }
    }

    fn change(&mut self, typed: &str) -> Option<Request> {
        typed.clone_into(&mut self.text);
        self.query = self.scope.query(typed);
        let text = &self.query.clone();
        self.notice = None;
        self.enter = None;
        self.keep = None;
        self.past = None;
        (self.page, self.armed) = (Page::Pins, None);
        self.renumber();
        self.find_apps();
        self.find_recent();
        (self.selected, self.top, self.offset) = (0, 0, 0);
        self.lookup = None;
        self.meaning = None;
        self.inside = None;
        self.asked_similar = false;
        self.similar.clear();
        self.chose = false;
        self.typed = self.latest;
        self.suggested.clear();
        let before = std::mem::replace(&mut self.mode, Mode::of(self.scope, text));
        match self.mode.clone() {
            Mode::Files => {
                self.cards = self.figures();
                if self.scope == Scope::All {
                    self.look_everywhere();
                }
            }
            Mode::Apps => {
                self.cards.clear();
                self.clear();
                return None;
            }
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
        if self.is_blank() || !self.connected || self.content.is_some() {
            self.clear();
            self.make_offers();
        }
        self.ask()
    }

    // ----- Tìm mọi thứ -----

    /// Bật hoặc tắt việc tự tìm trong nội dung file khi đang tìm mọi thứ.
    pub fn look_inside(&mut self, on: bool) {
        self.looks_inside = on;
    }

    /// Bật hoặc tắt việc tìm chữ trong ảnh và PDF quét.
    pub fn read_pictures(&mut self, on: bool) {
        self.reads_pictures = on;
    }

    /// Câu hỏi dịch vụ các file cần đọc.
    fn ask_content(&self, query: &str) -> Ask {
        let text = if self.reads_pictures { query.to_owned() } else { narrowed(query, "!loai:anh") };
        Ask::Content { utc_offset: self.utc_offset, text, folders: self.folders.clone() }
    }

    /// Ngoài tên file và ứng dụng: chuẩn bị tra từ điển và tìm trong nội dung.
    fn look_everywhere(&mut self) {
        let text = self.query.trim();
        if text.chars().count() >= 2 && is_plain(text) && self.cards.is_empty() {
            self.lookup = Some(text.to_owned());
        }
        if !self.looks_inside {
            return;
        }
        let Some(query) = as_content_search(text) else { return };
        let Some(Ok(Content { text, .. })) = content_of(&query) else { return };
        if text.chars().count() >= MIN_INSIDE {
            let (files, found) = (Vec::new(), Vec::new());
            self.inside = Some(Inside { id: 0, query, text, stage: Stage::Typing, files, found });
        }
    }

    /// Đang chờ người dùng ngừng gõ để tìm trong nội dung. Xem [`Self::start_inside`].
    pub fn wants_inside(&self) -> bool {
        self.inside.as_ref().is_some_and(|c| c.stage == Stage::Typing)
    }

    /// `None` nếu chưa bắt đầu được vì còn chờ kết quả tìm tên; hãy gọi lại sau.
    pub fn start_inside(&mut self) -> Option<Request> {
        if self.waiting || !self.connected || !self.wants_inside() {
            return None;
        }
        self.renumber();
        let c = self.inside.as_mut()?;
        (c.id, c.stage) = (self.latest, Stage::Listing);
        let query = c.query.clone();
        Some(Request { id: self.latest, body: self.ask_content(&query) })
    }

    fn progress_inside(&mut self, p: Progress) {
        let below = self.selected.checked_sub(self.lead() + self.hits.len() + self.found_inside());
        let hits = &self.hits;
        let Some(c) = &mut self.inside else { return };
        let before = c.found.len();
        // File đã có vì khớp tên thì không nêu lại.
        c.found.extend(p.found.into_iter().filter(|(h, _)| hits.iter().all(|x| x.path != h.path)));
        if p.done {
            c.stage = Stage::Done;
        }
        let new = c.found.len() - before;
        if self.chose && below.is_some() && !self.offers.is_empty() {
            self.selected += new;
            self.follow_selection();
        }
        if let Some(Keep::Below(i)) = &mut self.keep
            && *i >= before
        {
            *i += new;
        }
    }

    // ----- Gõ sai -----

    /// Câu hỏi chữ gần giống khi chữ đang gõ không có kết quả nào. Mỗi lần gõ chỉ hỏi một lần.
    pub fn take_similar(&mut self) -> Option<Request> {
        let nothing = self.total == Some(0) && self.lead() == 0 && self.content.is_none();
        if self.mode != Mode::Files || !self.connected || !nothing || std::mem::replace(&mut self.asked_similar, true) {
            return None;
        }
        let body = Ask::Similar { utc_offset: self.utc_offset, text: self.query.clone() };
        Some(Request { id: self.typed, body })
    }

    fn set_similar(&mut self, list: &[Vec<(String, String)>]) {
        if self.total != Some(0) {
            return;
        }
        let below = self.selected >= self.lead() + self.found_inside() && !self.offers.is_empty();
        self.similar = list.iter().filter_map(|words| with_words(&self.text, words)).collect();
        let before = self.offers.len();
        self.make_offers();
        if self.chose && below {
            self.selected += self.offers.len() - before;
            self.follow_selection();
        }
    }

    // ----- Phép tính, từ điển, web -----

    pub fn set_decimal(&mut self, mark: char) {
        self.decimal = mark;
    }

    pub fn set_engine(&mut self, engine: Engine) {
        self.engine = engine;
    }

    fn figures(&self) -> Vec<Card> {
        let figure = convert(&self.query).or_else(|| calculate(&self.query));
        let card = |f: qc_core::number::Figure| {
            let copy = |n: String| Action::Copy(n.replace(',', &self.decimal.to_string()));
            Card { symbol: Symbol::Calculator, main: f.main, note: f.note, action: f.copy.map_or(Action::None, copy) }
        };
        figure.map(card).into_iter().collect()
    }

    /// Từ cần tra và số của lượt tra, trả về đúng một lần.
    pub fn take_lookup(&mut self) -> Option<(u32, String)> {
        Some((self.typed, self.lookup.take()?))
    }

    /// Các mục tìm được; `None` nếu không có file từ điển.
    pub fn words(&mut self, id: u32, found: Option<Vec<Entry>>) -> Action {
        if id != self.typed {
            return Action::None;
        }
        if self.mode == Mode::Files {
            self.set_meaning(&found.unwrap_or_default());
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

    /// Nghĩa của chữ đang gõ, thành một dòng dưới các file.
    fn set_meaning(&mut self, found: &[Entry]) {
        let entry = found.iter().find(|e| e.fit == Fit::Exact);
        let Some(entry) = entry.or_else(|| found.iter().find(|e| e.fit == Fit::Accents)) else { return };
        let senses = entry.senses.iter().filter(|s| s.phrase.is_empty() && !s.meaning.is_empty());
        let meanings: Vec<&str> = senses.take(4).map(|s| s.meaning.as_str()).collect();
        if meanings.is_empty() {
            return;
        }
        let below = self.selected >= self.lead() + self.hits.len() + self.found_inside() && !self.offers.is_empty();
        self.meaning = Some(Card {
            symbol: Symbol::Dictionary,
            main: format!("{}: {}", entry.word, meanings.join("; ")),
            note: "Từ điển   Enter: xem đủ nghĩa".into(),
            action: Action::Look(Scope::Dictionary, entry.word.clone()),
        });
        if self.total.is_some() || !self.connected {
            let before = self.offers.len();
            self.make_offers();
            if self.chose && below {
                self.selected += self.offers.len() - before;
                self.follow_selection();
            }
        }
    }

    /// Hỏi gợi ý cho mọi chữ đang gõ, không chỉ sau `g `.
    pub fn suggest_always(&mut self, on: bool) {
        self.suggests = on;
    }

    /// Câu cần hỏi gợi ý sau khi người dùng ngừng gõ. Không bao giờ gửi đường dẫn hay câu có bộ lọc.
    pub fn wants_suggestions(&self) -> Option<(u32, Engine, String)> {
        let text = match &self.mode {
            Mode::Web(q) => q,
            Mode::Files if self.suggests && self.cards.is_empty() && is_plain(&self.query) => self.query.trim(),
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
        let typed = accent_form(if let Mode::Web(q) = &self.mode { q } else { self.query.trim() });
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

    /// Ứng dụng, file hoặc thư mục đang chọn.
    pub fn item(&self) -> Option<Item> {
        if self.selected < self.pinned() {
            return self.pins.all().nth(self.selected).map(|p| p.item.clone());
        }
        match self.line()? {
            Line::App(a) => Some(Item { path: a.path.clone(), app: Some(a.name.clone()), is_dir: false }),
            Line::File(h, _) => Some(Item { path: h.path.clone(), app: None, is_dir: h.is_dir }),
            Line::Past(Past::Opened(item, _)) => Some(item.clone()),
            Line::Past(Past::Query(_)) | Line::Offer(_) | Line::Card(_) => None,
        }
    }

    /// Đường dẫn của file, thư mục đang chọn.
    pub fn path(&self) -> Option<String> {
        let item = self.item().filter(|i| i.app.is_none())?;
        Some(String::from_utf8_lossy(&item.path).into_owned())
    }

    /// Đã gõ câu tìm nội dung nhưng chưa bắt đầu. Đợi người dùng ngừng gõ rồi gọi [`Self::start_content`].
    pub fn is_typing_content(&self) -> bool {
        self.content.as_ref().is_some_and(|c| c.stage == Stage::Typing)
    }

    pub fn start_content(&mut self) -> Option<Request> {
        let content = self.content.as_mut().filter(|c| self.connected && c.stage == Stage::Typing)?;
        content.stage = Stage::Listing;
        self.waiting = true;
        Some(Request { id: self.latest, body: self.ask_content(&self.query) })
    }

    /// Các file cần đọc, trả về đúng một lần khi danh sách đã đủ.
    pub fn take_job(&mut self) -> Option<Job> {
        if let Some(c) = self.inside.as_mut().filter(|c| c.stage == Stage::Reading && !c.files.is_empty()) {
            let files = std::mem::take(&mut c.files);
            return Some(Job { id: c.id, needle: Needle::new(&c.text)?, files, most: MAX_INSIDE, patient: false });
        }
        let c = self.content.as_mut().filter(|c| c.stage == Stage::Reading && !c.files.is_empty())?;
        let files = std::mem::take(&mut c.files);
        Some(Job { id: self.latest, needle: Needle::new(&c.text)?, files, most: MAX_FOUND, patient: true })
    }

    /// Tin mới từ việc đọc file. Kết quả được thêm vào cuối nên dòng đang chọn không đổi.
    pub fn progress(&mut self, id: u32, p: Progress) {
        if self.inside.as_ref().is_some_and(|c| c.id == id && c.stage == Stage::Reading) {
            return self.progress_inside(p);
        }
        let Some(c) = self.content.as_mut().filter(|c| id == self.latest && c.stage == Stage::Reading) else { return };
        (c.checked, c.skipped, c.pictures) = (p.checked, p.skipped, p.pictures);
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
        self.disarm();
        self.drag = None;
        if let Some(c) = &mut self.inside {
            c.stage = Stage::Done;
            c.files = Vec::new();
        }
        if let Some(c) = self.content.as_mut().filter(|c| c.stage != Stage::Done) {
            c.stage = Stage::Stopped;
            c.files = Vec::new();
            self.waiting = false;
        }
    }

    /// Hỏi lại chữ đang có, giữ mục đang chọn.
    pub fn refresh(&mut self) -> Option<Request> {
        if self.mode != Mode::Files || content_of(&self.query).is_some() {
            return None;
        }
        // Dịch vụ bỏ lượt lấy danh sách file đang làm nếu nhận câu hỏi mới. Lần sau sẽ hỏi.
        if self.inside.as_ref().is_some_and(|c| c.stage == Stage::Listing) {
            return None;
        }
        // Đang chọn phần trên file thì câu trả lời không làm đổi phần đó.
        self.keep = self.selected.checked_sub(self.lead()).and_then(|i| match self.hits.get(i) {
            Some(h) => Some(Keep::File(h.path.clone())),
            None => {
                (self.chose && self.found_inside() + self.offers.len() > 0).then(|| Keep::Below(i - self.hits.len()))
            }
        });
        self.renumber();
        self.ask()
    }

    pub fn answer(&mut self, response: Response) -> Action {
        if let Answer::Status(drives) = response.body {
            self.drives = drives;
            return Action::None;
        }
        if let Answer::Similar(list) = response.body {
            if response.id == self.typed {
                self.set_similar(&list);
            }
            return Action::None;
        }
        if let Some(c) = self.inside.as_mut().filter(|c| c.id == response.id && c.stage == Stage::Listing) {
            match response.body {
                Answer::Candidates { more, files, .. } => {
                    c.files.extend(files);
                    if !more {
                        c.stage = if c.files.is_empty() { Stage::Done } else { Stage::Reading };
                    }
                }
                _ => c.stage = Stage::Done,
            }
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
                if total > 0 {
                    if let Some(Keep::Below(i)) = &mut self.keep {
                        *i = i.saturating_sub(self.similar.len());
                    }
                    self.similar.clear();
                }
                self.make_offers();
                self.selected = match self.keep.take() {
                    Some(Keep::File(path)) => {
                        self.lead() + hits.iter().position(|h| h.path == path).unwrap_or_default()
                    }
                    Some(Keep::Below(i)) => self.lead() + hits.len() + i,
                    None => first,
                };
                (self.total, self.updating, self.hits) = (Some(total), updating, hits);
                self.selected = self.selected.min(self.len().saturating_sub(1));
                self.follow_selection();
            }
            Answer::BadQuery(why) => self.notice = Some(why),
            Answer::Candidates { .. } | Answer::Status(_) | Answer::Scope { .. } | Answer::Similar(_) => {}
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
        if let Some(Ok(c)) = content_of(&self.query) {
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
        if self.inside.is_some() {
            self.inside = None;
            self.look_everywhere();
            self.lookup = None;
        }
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
        self.act_on(how)
    }

    /// Bấm chuột vào dòng `row`: mở đúng thứ đang nhìn thấy, kể cả khi danh sách mới sắp tới.
    pub fn click(&mut self, row: usize, how: How) -> Action {
        if self.point(row) { self.act_on(how) } else { Action::None }
    }

    fn act_on(&mut self, how: How) -> Action {
        if let Some(item) = self.item() {
            return self.open(item, how);
        }
        match self.line() {
            Some(Line::Past(Past::Query(text))) => Action::Look(Scope::All, text.clone()),
            Some(Line::Offer(c) | Line::Card(c)) => match c.action.clone() {
                Action::Power(p) => self.press_power(p),
                action => action,
            },
            _ => Action::None,
        }
    }

    /// Chọn một việc về nguồn, từ trang Nguồn hoặc từ nút ở hàng dưới cùng. Việc đóng mọi ứng dụng thì
    /// lần đầu chỉ hỏi lại.
    pub fn press_power(&mut self, p: Power) -> Action {
        if !p.asks_twice() || self.armed == Some(p) {
            return Action::Power(p);
        }
        self.disarm();
        self.armed = Some(p);
        let note = again(p);
        self.cards.iter_mut().filter(|c| c.action == Action::Power(p)).for_each(|c| c.note.clone_from(&note));
        self.notice = None;
        Action::None
    }

    /// Mở đúng `item`, kể cả khi danh sách đã đổi từ lúc người dùng chọn nó.
    pub fn open(&mut self, item: Item, how: How) -> Action {
        let path = item.path.clone();
        let action = match how {
            How::Open => Action::Open(path),
            How::Folder => Action::Reveal(path),
            How::Admin => Action::RunAsAdmin(path),
        };
        self.opening.push((action.clone(), self.query.clone(), item));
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
            self.find_recent();
        }
    }

    // ----- Lịch sử -----

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn set_history(&mut self, history: History) {
        self.history = history;
        self.find_recent();
    }

    /// Bật hoặc tắt việc ghi thêm. Những gì đã ghi vẫn còn cho đến khi xóa.
    pub fn keep_history(&mut self, on: bool) {
        self.remembers = on;
        self.find_recent();
    }

    /// Bật hoặc tắt việc hiện các mục mở gần đây khi chưa gõ gì.
    pub fn show_recent(&mut self, on: bool) {
        self.shows_recent = on;
        self.find_recent();
    }

    /// Chỉ có ở mục Tất cả và Ứng dụng. Tắt ghi lịch sử thì cũng thôi hiện, vì danh sách sẽ cũ dần.
    fn find_recent(&mut self) {
        let fits = matches!(self.scope, Scope::All | Scope::Apps) && self.is_blank() && self.page == Page::Pins;
        self.recent = if self.shows_recent && self.remembers && fits {
            let at_home = self.door == Door::Start && self.scope == Scope::All;
            let (most, pinned) = if at_home {
                let invited = usize::from(self.invitation().is_some());
                (home::recent_room(&self.pins.sizes(), self.room).saturating_sub(invited), self.pins.len())
            } else {
                (self.rows, 0)
            };
            let mut found = self.history.opened(self.scope == Scope::Apps, most + pinned);
            // Mục đã ghim thì đang thấy ngay ở trên.
            found
                .retain(|p| !matches!(p, Past::Opened(item, _) if at_home && self.pins.position(&item.path).is_some()));
            found.truncate(most);
            found
        } else {
            Vec::new()
        };
        self.selected = self.selected.min(self.len().saturating_sub(1));
        self.follow_selection();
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

    /// Phím ↑ khi ô nhập trống và đang ở dòng đầu: xem lại lịch sử. `false` nếu phím này chỉ để di chuyển.
    pub fn recall(&mut self) -> bool {
        if self.page != Page::Pins
            || self.scope != Scope::All
            || !self.query.trim().is_empty()
            || self.past.is_some()
            || !self.is_on_top()
        {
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

    /// Xóa mục lịch sử đang chọn. `false` nếu phím Delete vẫn của ô nhập.
    pub fn delete(&mut self) -> bool {
        let Some(past) = &mut self.past else {
            // Phải tự chọn dòng trước: giữ Delete để xóa chữ thì không được xóa lan sang danh sách này.
            let recent = self.selected.checked_sub(self.pinned()).and_then(|i| self.recent.get(i));
            let Some(past) = recent.filter(|_| self.chose) else { return false };
            self.history.remove(past);
            self.history_changed = true;
            self.find_recent();
            return true;
        };
        if self.selected < past.len() {
            self.history.remove(&past.remove(self.selected));
            self.history_changed = true;
        }
        if past.is_empty() {
            self.past = None;
        }
        self.find_recent();
        self.step(0);
        true
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_changed = true;
        self.leave_history();
        self.find_recent();
    }

    fn follow_selection(&mut self) {
        if self.is_home() {
            if let Some(area) = self.selected_area() {
                self.offset = home::follow(self.offset, area, self.room).max(0);
            }
            return;
        }
        self.top = self.top.clamp((self.selected + 1).saturating_sub(self.rows), self.selected);
    }

    pub fn step(&mut self, by: isize) {
        self.disarm();
        self.chose |= by != 0;
        self.selected = self.selected.saturating_add_signed(by).min(self.len().saturating_sub(1));
        self.follow_selection();
    }

    pub fn scroll(&mut self, by: isize) {
        self.disarm();
        self.chose = true;
        if self.is_home() {
            return self.scroll_home(by);
        }
        self.top = self.top.saturating_add_signed(by).min(self.len().saturating_sub(self.rows));
        self.selected = self.selected.clamp(self.top, self.top + self.rows - 1).min(self.len().saturating_sub(1));
    }

    /// Chuột ở dòng thứ `row` trên màn hình. `false` nếu ở đó không có kết quả.
    pub fn point(&mut self, row: usize) -> bool {
        // Ở bảng ghim, `row` là thứ tự trong cả bảng.
        let inside = (row < self.rows || self.is_home()) && self.top + row < self.len();
        if !inside || self.top + row != self.selected {
            self.disarm();
        }
        if inside {
            self.chose = true;
            self.selected = self.top + row;
        }
        inside
    }

    // ----- Bảng ghim -----

    /// Mở bằng đường nào, và có chỗ cho mấy dòng.
    pub fn enter_by(&mut self, door: Door, rows: usize) {
        (self.door, self.rows, self.room) = (door, rows, rows as i32 * home::ROW);
        self.find_recent();
    }

    pub fn door(&self) -> Door {
        self.door
    }

    /// Số dòng có chỗ để hiện.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Đang hiện bảng ghim thay cho danh sách.
    pub fn is_home(&self) -> bool {
        self.can_have_pages() && self.page == Page::Pins && self.past.is_none()
    }

    fn can_have_pages(&self) -> bool {
        self.door == Door::Start && self.scope == Scope::All && self.is_blank()
    }

    // ----- Mọi ứng dụng, Nguồn -----

    pub fn current_page(&self) -> Page {
        self.page
    }

    /// Chuyển sang `page`, chỉ khi đang ở menu Start và chưa gõ gì.
    pub fn open_page(&mut self, page: Page) {
        if !self.can_have_pages() {
            return;
        }
        self.leave_history();
        self.page = page;
        (self.selected, self.top, self.offset) = (0, 0, 0);
        (self.chose, self.armed, self.notice) = (false, None, None);
        self.cards.clear();
        if page == Page::Power {
            self.cards.extend(Power::LIST.map(|p| Card {
                symbol: Symbol::Power(p),
                main: p.name().into(),
                note: String::new(),
                action: Action::Power(p),
            }));
        }
        self.find_apps();
        self.find_recent();
    }

    /// `false` nếu đang ở bảng ghim.
    pub fn leave_page(&mut self) -> bool {
        let was = self.page != Page::Pins;
        if was {
            self.open_page(Page::Pins);
        }
        was
    }

    /// Việc đang chờ chọn lần nữa.
    pub fn armed(&self) -> Option<Power> {
        self.armed
    }

    /// Chuột hoặc phím đã đi chỗ khác. `false` nếu không có gì để hủy.
    pub fn disarm(&mut self) -> bool {
        let was = self.armed.take().is_some();
        if was {
            self.cards.iter_mut().for_each(|c| c.note.clear());
        }
        was
    }

    pub fn pins(&self) -> &Pins {
        &self.pins
    }

    pub fn set_pins(&mut self, pins: Pins) {
        self.pins = pins;
        self.find_recent();
    }

    /// Sửa bảng ghim rồi giữ nguyên lựa chọn, hoặc chọn mục mà `edit` trả về.
    pub fn change_pins(&mut self, edit: impl FnOnce(&mut Pins) -> Option<usize>) {
        self.drag = None;
        let chosen = edit(&mut self.pins);
        self.pins_changed = true;
        self.find_recent();
        if self.is_home() {
            self.selected = chosen.unwrap_or(self.selected).min(self.len().saturating_sub(1));
            self.scroll_home(0);
            self.follow_selection();
        }
    }

    /// Nội dung file ghim cần ghi, nếu có thay đổi từ lần gọi trước.
    pub fn take_changed_pins(&mut self) -> Option<Vec<u8>> {
        std::mem::take(&mut self.pins_changed).then(|| self.pins.encode())
    }

    /// Ứng dụng đã ghim nhưng không còn trong máy.
    pub fn is_missing(&self, pin: &Pin) -> bool {
        self.knows_apps && pin.item.app.is_some() && self.apps.iter().all(|a| a.path != pin.item.path)
    }

    /// Số ô ghim đang hiện.
    fn pinned(&self) -> usize {
        if self.is_home() { self.pins.len() } else { 0 }
    }

    pub fn layout(&self) -> Layout {
        let mut out = home::layout(&self.pins.sizes(), self.recent.len());
        if self.invitation().is_some() {
            let below =
                crate::shapes::Area { left: 0, top: out.height, right: home::WIDTH, bottom: out.height + home::ROW };
            out.recents.push(below);
            out.height += home::ROW;
        }
        out
    }

    // ----- Lấy ghim của Windows -----

    /// Mời lấy các ứng dụng đang ghim ở menu Start của Windows, khi bảng ghim còn trống.
    pub fn invite_import(&mut self) {
        let main = "Lấy các app đang ghim ở menu Start của Windows".into();
        self.import = Some(Card::offer(Symbol::Pin, main, Action::Import));
        self.find_recent();
    }

    fn invitation(&self) -> Option<&Card> {
        self.import.as_ref().filter(|_| self.is_home() && self.pins.is_empty())
    }

    /// Ghim các ứng dụng có trong file mà [`Action::ExportStart`] đã ghi, và nói kết quả.
    pub fn import(&mut self, file: &[u8]) {
        if !self.knows_apps {
            return self.notice("Chưa đọc xong danh sách ứng dụng, hãy thử lại sau ít giây.".into());
        }
        let mut pins = self.pins.clone();
        let said = match start_layout::import(file, &self.apps, &mut pins) {
            None => "Không đọc được các ô ghim của menu Start của Windows.".to_owned(),
            Some(n) if n.added == 0 => "Menu Start của Windows không có thêm app nào để lấy.".to_owned(),
            Some(n) => {
                let skipped = if n.skipped > 0 {
                    format!(", bỏ qua {} ô không mở được", n.skipped)
                } else {
                    String::new()
                };
                format!("Đã ghim {} app{skipped}.", n.added)
            }
        };
        if pins != self.pins {
            self.change_pins(|p| {
                *p = pins;
                Some(0)
            });
        }
        self.notice(said);
    }

    // ----- Kéo ô ghim -----

    /// Nhấc ô thứ `i`. `false` nếu ở đó không phải ô ghim.
    pub fn lift(&mut self, i: usize) -> bool {
        let can = i < self.pinned();
        if can {
            self.selected = i;
            self.drag = Some((i, None));
        }
        can
    }

    /// Ô đang kéo và chỗ sẽ thả.
    pub fn dragged(&self) -> Option<(usize, Option<Drop>)> {
        self.drag
    }

    /// Đang kéo đến điểm này; `y` tính từ mép trên của phần đang nhìn thấy, ở 96 DPI.
    pub fn drag_to(&mut self, x: i32, y: i32) {
        let seen = (0..self.room).contains(&y);
        let to = home::drop_at(&self.pins.sizes(), x, y + self.offset).filter(|_| seen);
        if let Some(drag) = &mut self.drag {
            drag.1 = to;
        }
    }

    /// Thả ô đang kéo. `true` nếu bảng ghim đổi.
    pub fn release(&mut self) -> bool {
        let Some((from, Some(to))) = self.drag.take() else { return false };
        let mut pins = self.pins.clone();
        let now = pins.move_to(from, to.group, to.at);
        if pins == self.pins {
            return false;
        }
        self.change_pins(|p| {
            *p = pins;
            Some(now)
        });
        true
    }

    /// Thôi kéo, mọi ô giữ chỗ cũ. `false` nếu không đang kéo.
    pub fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// Bảng ghim đã cuộn chừng nào, ở 96 DPI.
    pub fn offset(&self) -> i32 {
        self.offset
    }

    fn selected_area(&self) -> Option<crate::shapes::Area> {
        let l = self.layout();
        l.tiles.iter().chain(&l.recents).nth(self.selected).copied()
    }

    fn scroll_home(&mut self, by: isize) {
        let l = self.layout();
        let most = (l.height - self.room).max(0);
        self.offset = (self.offset + by as i32 * home::ROW).clamp(0, most);
        let seen = |a: &crate::shapes::Area| a.top >= self.offset && a.bottom <= self.offset + self.room;
        let mut all = l.tiles.iter().chain(&l.recents);
        if all.clone().nth(self.selected).is_some_and(|a| !seen(a)) {
            self.selected = all.position(seen).unwrap_or(self.selected);
        }
    }

    /// Thứ nằm ở điểm này của bảng ghim; `y` tính từ mép trên của phần đang nhìn thấy, ở 96 DPI.
    pub fn home_spot(&self, x: i32, y: i32) -> Option<HomeSpot> {
        if !(0..self.room).contains(&y) {
            return None;
        }
        let l = self.layout();
        let hit = |a: &crate::shapes::Area| a.contains(x, y + self.offset);
        let line = l.tiles.iter().chain(&l.recents).position(hit).map(HomeSpot::Line);
        line.or_else(|| l.titles.iter().take(self.pins.groups.len()).position(hit).map(HomeSpot::Group))
    }

    fn beside(&self, arrow: Arrow) -> Option<usize> {
        let pinned = self.pinned();
        let from = self.selected.checked_sub(pinned).map_or(Place::Tile(self.selected), Place::Recent);
        let below = self.recent.len() + usize::from(self.invitation().is_some());
        home::go(&self.pins.sizes(), below, from, arrow).map(|to| match to {
            Place::Tile(i) => i,
            Place::Recent(i) => pinned + i,
        })
    }

    /// Đang ở dòng đầu, hoặc hàng đầu của bảng ghim.
    fn is_on_top(&self) -> bool {
        if self.is_home() { self.beside(Arrow::Up).is_none() } else { self.selected == 0 }
    }

    /// Đi trong bảng ghim. `false` nếu phím này của ô nhập hoặc của danh sách.
    pub fn arrow(&mut self, arrow: Arrow) -> bool {
        if !self.is_home() || !self.text.is_empty() {
            return false;
        }
        self.disarm();
        if let Some(to) = self.beside(arrow) {
            self.chose = true;
            self.selected = to;
            self.follow_selection();
        }
        true
    }

    /// Phím Page Up, Page Down.
    pub fn page(&mut self, down: bool) {
        if self.is_home() {
            for _ in 0..4 {
                self.arrow(if down { Arrow::Down } else { Arrow::Up });
            }
            return;
        }
        let rows = self.rows as isize;
        self.step(if down { rows } else { -rows });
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
        if let Some(p) = self.armed
            && self.page != Page::Power
        {
            return again(p);
        }
        if self.past.is_some() {
            let off = if self.remembers { "" } else { "   (đang tắt ghi thêm)" };
            return format!("Lịch sử   Enter: mở hoặc tìm lại   Delete: xóa mục này   Esc: thoát{off}");
        }
        match self.page {
            Page::Pins => {}
            Page::Apps if self.found_apps.is_empty() => return "Đang đọc danh sách ứng dụng".into(),
            Page::Apps => return format!("{} ứng dụng   Esc: quay lại", count(self.found_apps.len() as u64)),
            Page::Power if self.armed.is_some() => return "Bấm chỗ khác để hủy".into(),
            Page::Power => return "Esc: quay lại".into(),
        }
        if self.is_home() && self.connected {
            let up = if self.is_on_top() { "   ↑: lịch sử" } else { "" };
            let delete = if self.chose && self.selected >= self.pinned() && !self.recent.is_empty() {
                "   Delete: xóa mục này"
            } else if self.pins.is_empty() {
                ""
            } else {
                "   Chuột phải: sắp xếp, bỏ ghim"
            };
            return format!("Gõ để tìm   Enter: mở{delete}{up}   Ctrl+dấu phẩy: Cài đặt");
        }
        if !self.recent.is_empty() && self.connected {
            let up = if self.scope == Scope::All && self.selected == 0 { "   ↑: lịch sử" } else { "" };
            let delete = if self.chose { "   Delete: xóa mục này" } else { "" };
            return format!("Mở gần đây   Enter: mở   Ctrl+Enter: mở thư mục chứa{up}{delete}");
        }
        match &self.mode {
            Mode::Files if self.scope == Scope::Inside && self.query.trim().is_empty() => {
                return "Gõ chữ cần tìm bên trong file (Word, Excel, PowerPoint, PDF, txt...)".into();
            }
            Mode::Files => {}
            Mode::Apps if self.is_blank() => return "Gõ tên ứng dụng cần mở".into(),
            Mode::Apps if self.is_empty() => return "Không có ứng dụng nào".into(),
            Mode::Apps => {
                let n = count(self.found_apps.len() as u64);
                return format!("{n} ứng dụng   Enter: mở{ADMIN_HINT}");
            }
            Mode::Web(q) if q.is_empty() => return "Gõ điều cần tìm trên web".into(),
            Mode::Web(_) => return format!("Enter: mở bằng trình duyệt   Gợi ý lấy từ {}", self.engine.name()),
            Mode::Dictionary(word) if word.is_empty() => return "Gõ từ tiếng Anh hoặc tiếng Việt cần tra".into(),
            Mode::Dictionary(_) if self.waiting && self.cards.is_empty() => return "Đang tra...".into(),
            Mode::Dictionary(_) if self.cards.is_empty() => return "Không có trong từ điển".into(),
            Mode::Dictionary(_) => {
                return "Enter: chép nghĩa   Dữ liệu: FVDP, OVDP (Hồ Ngọc Đức và cộng sự), GPL".into();
            }
        }
        if !self.connected && self.pinned() + self.lead() + self.recent.len() > 0 {
            return "Dịch vụ tìm file chưa chạy nên chưa tìm được file.".into();
        }
        if !self.connected {
            return "Dịch vụ tìm file chưa chạy. Bấm Enter để khởi động (Windows sẽ hỏi quyền).".into();
        }
        if let Some(c) = &self.content {
            return c.footer();
        }
        if self.is_blank() && self.scope != Scope::All {
            return format!("Gõ tên cần tìm trong mục {}", self.scope.name());
        }
        let copies = self.selected < self.cards.len() && self.cards[self.selected].action != Action::None;
        let Some(total) = self.total else {
            return if copies { "Enter: chép kết quả".into() } else { HINT.into() };
        };
        let mut out = match total {
            0 if copies => "Enter: chép kết quả".to_owned(),
            n if copies => format!("Enter: chép kết quả   {} file bên dưới", count(n)),
            0 if !self.found_apps.is_empty() => format!("Không có file nào   Enter: mở ứng dụng{ADMIN_HINT}"),
            0 if self.found_inside() > 0 => "Không có tên file nào khớp".to_owned(),
            0 => "Không tìm thấy".to_owned(),
            n if self.item().is_some_and(|i| can_be_admin(&i)) => {
                format!("{} kết quả   Enter: mở{ADMIN_HINT}", count(n))
            }
            n => format!("{} kết quả   Enter: mở   Ctrl+Enter: mở thư mục chứa", count(n)),
        };
        out += &self.inside_note();
        if self.updating {
            out += &self.drive_note();
        }
        out
    }

    fn inside_note(&self) -> String {
        let Some(c) = &self.inside else { return String::new() };
        match (c.stage, c.found.len()) {
            (Stage::Listing | Stage::Reading, 0) => "   Đang tìm bên trong file...".into(),
            (_, 0) => String::new(),
            (Stage::Done, n) if n >= MAX_INSIDE => format!("   Hơn {n} file có chữ này bên trong"),
            (_, n) => format!("   {n} file có chữ này bên trong"),
        }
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
        None => Err(format!("Gõ ít nhất {MIN_CONTENT} chữ để tìm bên trong file")),
    })
}

fn content_offer(text: &str) -> Option<Card> {
    let words = content_of(&as_content_search(text)?)?.ok()?.text;
    let action = Action::Look(Scope::Inside, text.trim().to_owned());
    Some(Card::offer(Symbol::Search, format!("Tìm “{words}” trong nội dung file"), action))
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
            let action = Action::Look(Scope::Dictionary, e.word.clone());
            cards.push(Card { symbol: Symbol::Search, main: e.word.clone(), note: meanings.join("; "), action });
            continue;
        }
        for (i, s) in e.senses.iter().enumerate() {
            let word = if i == 0 { format!("{} {}", e.word, e.sound) } else { String::new() };
            let parts = [word.trim(), &s.kind, &s.phrase, &s.example];
            let note = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ");
            let action = if s.see.is_empty() {
                Action::Copy(s.meaning.clone())
            } else {
                Action::Look(Scope::Dictionary, s.see.clone())
            };
            cards.push(Card { symbol: Symbol::Dictionary, main: s.meaning.clone(), note, action });
        }
    }
    cards
}
