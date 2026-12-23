//! Trạng thái của cửa sổ tìm, không phụ thuộc Windows.

use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_core::query::{Atom, Clock, Input, MIN_CONTENT, Query, Test, as_content_search, parse};
use qc_core::text::{accent_form, fold};

use crate::apps::{self, App};
use crate::content::needle::{Needle, Snippet};
use crate::content::scan::{MAX_FOUND, Progress, Skipped};
use crate::format::count;
use crate::history::{History, Item, Past};

/// Số dòng nhìn thấy cùng lúc.
pub const ROWS: usize = 8;
const LIMIT: u16 = 50;
const HINT: &str =
    "↑: lịch sử   Lọc: loai:anh   ext:pdf   size:>100mb   ngay:homnay   path:D:\\Kho   nd:\"chữ trong file\"";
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
    /// Lời mời tìm trong nội dung, hoặc khởi động dịch vụ.
    Offer(&'a str),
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
    Offer,
}

pub struct View {
    utc_offset: i32,
    /// Nơi tìm nội dung khi không gõ `path:`.
    folders: Vec<String>,
    text: String,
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
    /// Lời mời ở dòng cuối và việc sẽ làm.
    offer: Option<(String, Action)>,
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
            offer: None,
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
        let offer = self.offer.iter().map(|(label, _)| Line::Offer(label));
        // Đang xem lịch sử thì ô nhập trống, nên các phần khác đều trống.
        self.past.iter().flatten().map(Line::Past).chain(apps).chain(files).chain(offer)
    }

    /// Số dòng trong danh sách.
    pub fn len(&self) -> usize {
        let past = self.past.as_ref().map_or(0, Vec::len);
        past + self.found_apps.len() + self.hits.len() + usize::from(self.offer.is_some())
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

    /// Bỏ mọi kết quả đến từ dịch vụ. Ứng dụng vẫn giữ vì tìm ngay tại chỗ.
    fn clear(&mut self) {
        self.hits.clear();
        self.total = None;
        self.updating = false;
        self.waiting = false;
        self.content = None;
        self.offer = None;
        (self.selected, self.top) = (0, 0);
    }

    fn find_apps(&mut self) {
        let boost = |a: &App| self.history.boost(&a.path, self.now);
        self.found_apps = apps::find(&self.apps, &self.text, boost);
        self.offer_service();
    }

    /// Có ứng dụng để chọn thì Enter dành cho ứng dụng, nên việc khởi động dịch vụ cần một dòng riêng.
    fn offer_service(&mut self) {
        if !self.connected {
            let needed = !self.found_apps.is_empty();
            self.offer = needed.then(|| (START_SERVICE.into(), Action::StartService));
        }
    }

    /// Danh sách ứng dụng mới. Dòng đang chọn không đổi.
    pub fn set_apps(&mut self, apps: Vec<App>) {
        let (before, showing) = (self.found_apps.len(), !self.is_empty());
        let chosen = self.found_apps.get(self.selected).map(|i| self.apps[*i].path.clone());
        self.apps = apps;
        self.find_apps();
        let after = self.found_apps.len();
        if let Some(path) = chosen {
            let same = self.found_apps.iter().position(|i| self.apps[*i].path == path);
            self.selected = same.unwrap_or_default();
        } else if showing {
            self.selected = self.selected - before + after;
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
        if let Some(why) = later_feature(text) {
            self.clear();
            self.notice = Some(why.into());
            return None;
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
            self.offer_service();
        }
        self.ask()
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
        if later_feature(&self.text).is_some() || content_of(&self.text).is_some() {
            return None;
        }
        self.keep = match self.selected.checked_sub(self.found_apps.len()).map(|i| self.hits.get(i)) {
            // Đang chọn một ứng dụng: câu trả lời không làm đổi phần đó.
            None => None,
            Some(Some(h)) => Some(Keep::File(h.path.clone())),
            Some(None) => self.offer.as_ref().map(|_| Keep::Offer),
        };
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
        // Đã đi xuống phần file thì chọn file đầu tiên của câu trả lời mới, không quay lên ứng dụng.
        let first = self.selected.min(self.found_apps.len());
        self.clear();
        self.selected = first;
        let enter = self.enter.take();
        match response.body {
            Answer::Files { total, updating, hits } => {
                self.offer = offer(&self.text);
                self.selected = match self.keep.take() {
                    Some(Keep::File(path)) => {
                        self.found_apps.len() + hits.iter().position(|h| h.path == path).unwrap_or_default()
                    }
                    Some(Keep::Offer) if self.offer.is_some() => self.found_apps.len() + hits.len(),
                    _ => first,
                };
                (self.total, self.updating, self.hits) = (Some(total), updating, hits);
                self.selected = self.selected.min(self.len().saturating_sub(1));
                self.follow_selection();
            }
            Answer::BadQuery(why) => self.notice = Some(why),
            Answer::Candidates { .. } | Answer::Status(_) => {}
        }
        enter.map_or(Action::None, |how| self.enter(how))
    }

    /// Đã nối được dịch vụ. Trả về câu cần hỏi lại, nếu có.
    pub fn connected(&mut self) -> Option<Request> {
        self.connected = true;
        self.offer = None;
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
        self.enter = None;
        self.drives.clear();
        self.clear();
        self.offer_service();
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
        if !self.connected && self.is_empty() {
            return Action::StartService;
        }
        // Tìm nội dung có thể lâu; không mở bất ngờ một file đến sau.
        if self.waiting && self.content.is_none() && self.selected >= self.found_apps.len() {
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
            Some(Line::Offer(_)) => return self.offer.as_ref().map_or(Action::None, |(_, action)| action.clone()),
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

    pub fn keeps_history(&self) -> bool {
        self.remembers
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
        if !self.connected && !self.found_apps.is_empty() {
            return "Dịch vụ tìm file chưa chạy nên chỉ thấy ứng dụng.".into();
        }
        if !self.connected {
            return "Dịch vụ tìm file chưa chạy. Bấm Enter để khởi động (Windows sẽ hỏi quyền).".into();
        }
        if let Some(c) = &self.content {
            return c.footer();
        }
        let Some(total) = self.total else { return HINT.into() };
        let mut out = match total {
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

fn later_feature(text: &str) -> Option<&'static str> {
    match parse(text, &Clock { now: 0, utc_offset: 0 }) {
        Ok(Input::Web(_)) => Some("Tìm trên web (g ...) chưa có ở bản dùng thử này."),
        Ok(Input::Dictionary(_)) => Some("Từ điển (td ...) chưa có ở bản dùng thử này."),
        _ => None,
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

fn offer(text: &str) -> Option<(String, Action)> {
    let search = as_content_search(text)?;
    let words = content_of(&search)?.ok()?.text;
    Some((format!("Tìm “{words}” trong nội dung file"), Action::Type(search)))
}
