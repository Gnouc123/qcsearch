//! Trạng thái của cửa sổ tìm, không phụ thuộc Windows.

use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, FileHit, Request, Response};
use qc_core::query::{Clock, Input, parse};

use crate::format::count;

/// Số dòng nhìn thấy cùng lúc.
pub const ROWS: usize = 8;
const LIMIT: u16 = 50;
const HINT: &str = "Lọc: loai:anh   ext:pdf   size:>100mb   ngay:homnay   path:D:\\Kho";

/// Việc cửa sổ phải làm sau một thao tác. Đường dẫn là WTF-8.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Open(Vec<u8>),
    /// Mở thư mục chứa và chọn sẵn mục này.
    Reveal(Vec<u8>),
    StartService,
}

pub struct View {
    utc_offset: i32,
    text: String,
    /// Số của truy vấn mới nhất. Câu trả lời mang số khác bị bỏ qua.
    latest: u32,
    waiting: bool,
    /// Đã bấm Enter khi chưa có kết quả; `true` là mở thư mục chứa.
    enter: Option<bool>,
    /// Mục phải giữ nguyên lựa chọn sau khi làm mới danh sách.
    keep: Option<Vec<u8>>,
    connected: bool,
    hits: Vec<FileHit>,
    /// `None` khi chưa có câu trả lời nào cho chữ đang gõ.
    total: Option<u64>,
    updating: bool,
    drives: Vec<DriveStatus>,
    selected: usize,
    top: usize,
    notice: Option<String>,
}

impl View {
    pub fn new(utc_offset: i32) -> Self {
        Self {
            utc_offset,
            text: String::new(),
            latest: 0,
            waiting: false,
            enter: None,
            keep: None,
            connected: false,
            hits: Vec::new(),
            total: None,
            updating: false,
            drives: Vec::new(),
            selected: 0,
            top: 0,
            notice: None,
        }
    }

    pub fn hits(&self) -> &[FileHit] {
        &self.hits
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

    fn clear(&mut self) {
        self.hits.clear();
        self.total = None;
        self.updating = false;
        self.waiting = false;
        (self.selected, self.top) = (0, 0);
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
        self.renumber();
        if let Some(why) = later_feature(text) {
            self.clear();
            self.notice = Some(why.into());
            return None;
        }
        if text.trim().is_empty() || !self.connected {
            self.clear();
        }
        self.ask()
    }

    /// Hỏi lại chữ đang có, giữ mục đang chọn.
    pub fn refresh(&mut self) -> Option<Request> {
        if later_feature(&self.text).is_some() {
            return None;
        }
        self.keep = self.hits.get(self.selected).map(|h| h.path.clone());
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
        self.clear();
        let enter = self.enter.take();
        match response.body {
            Answer::Files { total, updating, hits } => {
                self.selected =
                    self.keep.take().and_then(|k| hits.iter().position(|h| h.path == k)).unwrap_or_default();
                (self.total, self.updating, self.hits) = (Some(total), updating, hits);
                self.follow_selection();
            }
            Answer::BadQuery(why) => self.notice = Some(why),
            Answer::Status(_) => {}
        }
        enter.map_or(Action::None, |folder| self.enter(folder))
    }

    /// Đã nối được dịch vụ. Trả về câu cần hỏi lại, nếu có.
    pub fn connected(&mut self) -> Option<Request> {
        self.connected = true;
        self.refresh()
    }

    pub fn disconnected(&mut self) {
        self.connected = false;
        self.enter = None;
        self.drives.clear();
        self.clear();
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    /// Có ổ đang quét nên cần hỏi lại sau ít lâu.
    pub fn needs_refresh(&self) -> bool {
        let busy = |d: &DriveStatus| matches!(d.state, DriveState::Scanning | DriveState::Updating);
        self.updating && (self.drives.is_empty() || self.drives.iter().any(busy))
    }

    pub fn enter(&mut self, folder: bool) -> Action {
        if !self.connected {
            return Action::StartService;
        }
        if self.waiting {
            self.enter = Some(folder);
            return Action::None;
        }
        self.act_on(self.selected, folder)
    }

    /// Bấm chuột vào dòng `row`: mở đúng thứ đang nhìn thấy, kể cả khi danh sách mới sắp tới.
    pub fn click(&mut self, row: usize, folder: bool) -> Action {
        if self.point(row) { self.act_on(self.selected, folder) } else { Action::None }
    }

    fn act_on(&self, hit: usize, folder: bool) -> Action {
        match self.hits.get(hit) {
            Some(h) if folder => Action::Reveal(h.path.clone()),
            Some(h) => Action::Open(h.path.clone()),
            None => Action::None,
        }
    }

    fn follow_selection(&mut self) {
        self.top = self.top.clamp((self.selected + 1).saturating_sub(ROWS), self.selected);
    }

    pub fn step(&mut self, by: isize) {
        self.selected = self.selected.saturating_add_signed(by).min(self.hits.len().saturating_sub(1));
        self.follow_selection();
    }

    pub fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.hits.len().saturating_sub(ROWS));
        self.selected = self.selected.clamp(self.top, self.top + ROWS - 1).min(self.hits.len().saturating_sub(1));
    }

    /// Chuột ở dòng thứ `row` trên màn hình. `false` nếu ở đó không có kết quả.
    pub fn point(&mut self, row: usize) -> bool {
        let inside = row < ROWS && self.top + row < self.hits.len();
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
        if !self.connected {
            return "Dịch vụ tìm file chưa chạy. Bấm Enter để khởi động (Windows sẽ hỏi quyền).".into();
        }
        let Some(total) = self.total else { return HINT.into() };
        let mut out = match total {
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
        Ok(Input::Files(q)) if q.content.is_some() => Some("Tìm trong nội dung file (nd:) chưa có ở bản dùng thử này."),
        _ => None,
    }
}
