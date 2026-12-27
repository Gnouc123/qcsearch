//! Cửa sổ tìm, phím tắt và biểu tượng cạnh đồng hồ.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use qc_core::engine::CancelToken;
use qc_core::protocol::{Answer, Ask, Request, Response};
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HDC, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, RDW_ALLCHILDREN,
    RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows_sys::Win32::UI::Controls::{EM_REPLACESEL, EM_SETLIMITTEXT, EM_SETSEL, EM_UNDO, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::apps::App as Program;
use crate::content::background::{Background, is_idle};
use crate::content::pdf_helper::Pdfs;
use crate::content::recognise::{Helper, Pace};
use crate::content::scan::{Pictures, scan};
use crate::content::texts::Texts;
use crate::dialog::{Command, Dialog, pick_folder};
use crate::draw::{self, EDIT_HEIGHT, EDIT_LEFT, EDIT_RIGHT, Frame, INPUT, Look, Row, Spot, WIDTH, scale};
use crate::history::{self, Item, Past, Saver};
use crate::hook;
use crate::hotkey::Keys;
use crate::icon::IconKey;
use crate::icon_loader::{self, Icon};
use crate::link::Link;
use crate::lru::Lru;
use crate::mail::{Event, Mailbox, WM_MAIL};
use crate::settings::Choices;
use crate::view::{Action, How, Line, ROWS, Scope, View, can_be_admin};
use crate::web::Engine;
use crate::{clipboard, lookup, settings, setup, start_menu};

/// Tên tin nhắn để tiến trình khác yêu cầu QCsearch hiện cửa sổ hoặc thoát.
pub const SHOW: &str = "QCsearch.Show";
pub const QUIT: &str = "QCsearch.Quit";
/// Mở cửa sổ Cài đặt.
pub const SETTINGS: &str = "QCsearch.Settings";

const WM_TRAY: u32 = WM_APP + 2;
const TIMER: usize = 1;
/// Nhịp hỏi lại khi dịch vụ chưa chạy hoặc đang đọc ổ. Chỉ chạy khi cửa sổ đang hiện.
const RETRY_MS: u32 = 1000;
const CONTENT_TIMER: usize = 2;
/// Tìm trong nội dung chỉ bắt đầu khi đã ngừng gõ chừng này, để không đọc ổ đĩa theo từng phím.
const CONTENT_MS: u32 = 300;
const SUGGEST_TIMER: usize = 3;
/// Chỉ hỏi gợi ý web khi đã ngừng gõ chừng này.
const SUGGEST_MS: u32 = 200;
const INSIDE_TIMER: usize = 4;
/// Tìm mọi thứ chỉ đọc nội dung file khi đã ngừng gõ lâu hơn: người dùng chưa chắc đã cần.
const INSIDE_MS: u32 = 700;
const PAINT_TIMER: usize = 5;
/// Kết quả thường về sớm hơn thế này, nên chờ để chỉ phải vẽ một lần cho mỗi phím.
const PAINT_MS: u32 = 30;
const ICONS: usize = 128;

const MENU_OPEN: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_UNINSTALL: usize = 3;
const MENU_QUIT: usize = 4;
const MENU_FOLDER: usize = 5;
const MENU_CLEAR: usize = 6;
const MENU_ADMIN: usize = 7;
const MENU_REVEAL: usize = 8;
const MENU_COPY: usize = 9;
/// Mục đầu tiên của [`FILTERS`].
const MENU_FILTERS: usize = 100;

/// Menu của nút lọc: tên nhóm, rồi tên và bộ lọc của từng mục.
type Group = (&'static str, &'static [(&'static str, &'static str)]);
const FILTERS: &[Group] = &[
    (
        "Ngày sửa",
        &[
            ("Hôm nay", "ngay:homnay"),
            ("Hôm qua", "ngay:homqua"),
            ("7 ngày qua", "ngay:7ngay"),
            ("30 ngày qua", "ngay:30ngay"),
            ("365 ngày qua", "ngay:365ngay"),
            ("Bất kỳ", "ngay:"),
        ],
    ),
    (
        "Dung lượng",
        &[
            ("Dưới 1 MB", "size:<1mb"),
            ("Trên 10 MB", "size:>10mb"),
            ("Trên 100 MB", "size:>100mb"),
            ("Trên 1 GB", "size:>1gb"),
            ("Bất kỳ", "size:"),
        ],
    ),
    (
        "Kiểu file",
        &[
            ("PDF", "ext:pdf"),
            ("Word", "ext:doc;docx"),
            ("Excel", "ext:xls;xlsx;csv"),
            ("PowerPoint", "ext:ppt;pptx"),
            ("File nén", "ext:zip;rar;7z"),
            ("Chương trình", "ext:exe;msi"),
            ("Bất kỳ", "ext:"),
        ],
    ),
];

/// Ghi lại các lựa chọn cho lần chạy sau.
pub type Save = Arc<dyn Fn(&Choices) -> io::Result<()> + Send + Sync>;

/// Làm việc người dùng chọn. Chạy trên luồng riêng.
pub type Act = Arc<dyn Fn(&Action) -> io::Result<()> + Send + Sync>;

pub struct Options {
    /// Tên pipe của dịch vụ.
    pub pipe: String,
    pub class: String,
    pub choices: Choices,
    /// Ghi lại các lựa chọn khi người dùng bấm Lưu ở Cài đặt.
    pub save: Save,
    /// Hiện cửa sổ ngay khi chạy.
    pub show: bool,
    /// Nơi tìm trong nội dung khi người dùng không gõ `path:`.
    pub folders: Vec<String>,
    /// Lấy danh sách ứng dụng. Chạy trên luồng riêng, gọi lại khi có ứng dụng được cài hay gỡ.
    pub apps: fn() -> Vec<Program>,
    /// File từ điển. Không có file thì chỉ mất tính năng này.
    pub dictionary: Option<PathBuf>,
    /// Lấy gợi ý từ web. Chạy trên luồng riêng.
    pub suggest: fn(Engine, &str) -> Vec<String>,
    /// File lịch sử; `None` thì chỉ nhớ đến khi thoát.
    pub history: Option<PathBuf>,
    /// Nơi giữ chữ đã nhận dạng từ ảnh, và chương trình nhận dạng. `None` thì không tìm trong ảnh.
    pub pictures: Option<(PathBuf, PathBuf)>,
    /// Chương trình đọc PDF: chính `qcsearch.exe`, được chạy thêm với tham số riêng.
    pub pdf_reader: PathBuf,
    pub act: Act,
}

/// Mọi thứ để tìm chữ trong ảnh.
struct Reading {
    texts: Arc<Texts>,
    program: PathBuf,
    background: Background,
}

struct Icons {
    /// `None`: Windows không có icon cho mục này.
    known: Lru<IconKey, Option<Icon>>,
    wanted: Vec<IconKey>,
    ask: mpsc::Sender<IconKey>,
}

impl Icons {
    /// Icon đã có, hoặc icon chung trong lúc chờ.
    fn get(&mut self, key: IconKey) -> Option<HICON> {
        if let Some(icon) = self.known.get(&key) {
            if let Some(icon) = icon {
                return Some(icon.raw());
            }
        } else if !self.wanted.contains(&key) {
            _ = self.ask.send(key.clone());
            self.wanted.push(key);
        }
        self.known.get(&IconKey::Type(String::new()))?.as_ref().map(Icon::raw)
    }
}

/// Không giữ `RefCell` khi gọi hàm Windows có thể gửi tin nhắn ngược lại cửa sổ này.
struct App {
    window: HWND,
    edit: HWND,
    edit_proc: WNDPROC,
    view: RefCell<View>,
    look: RefCell<Look>,
    icons: RefCell<Icons>,
    mail: Arc<Mailbox>,
    link: Link,
    lookup: mpsc::Sender<(u32, String)>,
    suggest: fn(Engine, &str) -> Vec<String>,
    /// Bắt đầu lượt mới là hủy lượt đọc file đang chạy.
    scans: CancelToken,
    pdfs: Arc<Pdfs>,
    reading: Option<Reading>,
    act: Act,
    /// Hủy cùng `App` khi thoát, lúc đó chờ ghi xong.
    saver: Option<Saver>,
    choices: Cell<Choices>,
    save: Save,
    dialog: Dialog,
    class: String,
    /// Ô nhập đã đổi nhưng chưa gửi truy vấn.
    dirty: Cell<bool>,
    /// Phần lẻ của con lăn chuột.
    wheel: Cell<i32>,
    /// Vị trí chuột lần trước, để bỏ qua tin nhắn di chuột khi chuột không hề động.
    mouse: Cell<(i32, i32)>,
    /// Nút chuột đang chỉ vào.
    hot: Cell<Option<Spot>>,
    /// Bề rộng cửa sổ khi đặt ô nhập lần gần nhất.
    placed: Cell<i32>,
    /// Biểu tượng cạnh đồng hồ đang có.
    tray: Cell<bool>,
    show_message: u32,
    quit_message: u32,
    settings_message: u32,
    taskbar_message: u32,
}

/// Chạy cho đến khi người dùng thoát.
pub fn run(options: Options) -> io::Result<()> {
    // SAFETY: tham số rỗng nghĩa là chính chương trình này.
    let instance = unsafe { GetModuleHandleW(null()) };
    let window = create_window(instance, &options.class)?;
    let edit = create_edit(instance, window)?;
    let mail = Arc::new(Mailbox::new(window));
    let ask = icon_loader::start(Arc::clone(&mail));
    start_menu::start(Arc::clone(&mail), options.apps);
    let pdfs = Arc::new(Pdfs::new(options.pdf_reader));
    let reading = options.pictures.map(|(file, program)| {
        let texts = Arc::new(Texts::new(file));
        let background = Background::new(
            options.pipe.clone(),
            options.folders.clone(),
            program.clone(),
            Arc::clone(&pdfs),
            Arc::clone(&texts),
            is_idle,
        );
        Reading { texts, program, background }
    });
    if let Some(r) = reading.as_ref().filter(|_| options.choices.pictures) {
        r.background.start();
    }
    let mut view = View::new(utc_offset(), options.folders);
    use_choices(&mut view, &options.choices);
    if let Some(path) = &options.history {
        view.set_history(history::load(path));
    }
    let message = |name: &str| {
        // SAFETY: tên kết thúc bằng 0.
        unsafe { RegisterWindowMessageW(wide(name).as_ptr()) }
    };
    let app = Box::new(App {
        window,
        edit,
        // SAFETY: `edit` vừa tạo; `edit_proc` có đúng kiểu của thủ tục cửa sổ.
        edit_proc: unsafe {
            std::mem::transmute::<isize, WNDPROC>(SetWindowLongPtrW(
                edit,
                GWLP_WNDPROC,
                edit_proc as *const () as isize,
            ))
        },
        view: RefCell::new(view),
        look: RefCell::new(Look::new(96, settings::is_dark())),
        icons: RefCell::new(Icons { known: Lru::new(ICONS), wanted: Vec::new(), ask }),
        link: Link::new(options.pipe, Arc::clone(&mail)),
        lookup: lookup::start(options.dictionary, Arc::clone(&mail)),
        suggest: options.suggest,
        mail,
        scans: CancelToken::default(),
        pdfs,
        reading,
        act: options.act,
        saver: options.history.map(Saver::new),
        choices: Cell::new(options.choices),
        save: options.save,
        dialog: Dialog::default(),
        class: options.class,
        dirty: Cell::new(false),
        wheel: Cell::new(0),
        mouse: Cell::new((0, 0)),
        hot: Cell::new(None),
        placed: Cell::new(0),
        tray: Cell::new(false),
        show_message: message(SHOW),
        quit_message: message(QUIT),
        settings_message: message(SETTINGS),
        taskbar_message: message("TaskbarCreated"),
    });
    // SAFETY: `app` sống đến cuối hàm; con trỏ được xóa khi cửa sổ bị hủy, trước lúc đó.
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, (&raw const *app) as isize) };
    app.start(options.show);

    let mut m = MSG::default();
    let failed = loop {
        app.search_when_idle();
        // SAFETY: `m` là nơi nhận.
        match unsafe { GetMessageW(&mut m, null_mut(), 0, 0) } {
            0 => break None,
            -1 => break Some(io::Error::last_os_error()),
            // Phím Tab, Enter, Esc trong cửa sổ Cài đặt.
            // SAFETY: `m` vừa được Windows điền; cửa sổ kia còn sống khi `is_open`.
            _ if app.dialog.is_open() && unsafe { IsDialogMessageW(app.dialog.window(), &m) } != 0 => {}
            // SAFETY: `m` vừa được Windows điền.
            _ => unsafe {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            },
        }
    };
    if let Some(e) = failed {
        // SAFETY: cửa sổ do luồng này tạo và chưa bị hủy.
        unsafe { DestroyWindow(window) };
        return Err(e);
    }
    Ok(())
}

fn create_window(instance: HINSTANCE, class: &str) -> io::Result<HWND> {
    let class = wide(class);
    // SAFETY: các chuỗi kết thúc bằng 0; `window_proc` có đúng kiểu; giá trị trả về được kiểm tra.
    unsafe {
        let info = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&info) == 0 {
            return Err(io::Error::last_os_error());
        }
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("QCsearch").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            WIDTH,
            draw::height(0),
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(window)
    }
}

fn create_edit(instance: HINSTANCE, window: HWND) -> io::Result<HWND> {
    let style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32;
    // SAFETY: các chuỗi kết thúc bằng 0; giá trị trả về được kiểm tra.
    unsafe {
        let edit =
            CreateWindowExW(0, wide("EDIT").as_ptr(), null(), style, 0, 0, 0, 0, window, null_mut(), instance, null());
        if edit.is_null() {
            return Err(io::Error::last_os_error());
        }
        SendMessageW(edit, EM_SETLIMITTEXT, 1000, 0);
        Ok(edit)
    }
}

/// Chênh lệch với UTC, tính bằng giây.
fn utc_offset() -> i32 {
    let mut zone = TIME_ZONE_INFORMATION::default();
    // SAFETY: `zone` là nơi nhận.
    let season = unsafe { GetTimeZoneInformation(&mut zone) };
    // 2: đang giờ mùa hè.
    let extra = if season == 2 { zone.DaylightBias } else { zone.StandardBias };
    -(zone.Bias + extra) * 60
}

/// Giây tính từ 1/1/1970 UTC.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

fn use_choices(view: &mut View, c: &Choices) {
    view.keep_history(c.history);
    view.show_recent(c.recent);
    view.set_engine(c.engine);
    view.suggest_always(c.suggest);
    view.look_inside(c.inside);
    view.read_pictures(c.pictures);
}

/// Các phím đang giữ cho biết muốn mở kiểu nào.
fn how() -> How {
    match (is_down(VK_CONTROL), is_down(VK_SHIFT)) {
        (true, true) => How::Admin,
        (true, false) => How::Folder,
        _ => How::Open,
    }
}

fn is_down(key: u16) -> bool {
    // SAFETY: không nhận con trỏ.
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    // SAFETY: `p` là nơi nhận.
    unsafe { GetCursorPos(&mut p) };
    p
}

impl App {
    fn start(&self, show: bool) {
        self.link.connect();
        self.restyle(96);
        let taken = self.choices.get().keys().register(self.window).is_err();
        // Phím mở không dùng được thì biểu tượng là đường vào duy nhất còn lại.
        self.set_tray(self.choices.get().tray || taken);
        if show || taken {
            self.show(true);
        }
        if taken {
            let name = self.choices.get().hotkey.name();
            let text = format!("{name} đang bị phần mềm khác dùng. Bấm nút bánh răng, chọn Cài đặt để đổi phím.");
            self.warn(&text);
            self.view.borrow_mut().notice(text);
            self.update();
        }
    }

    // ----- Hiện, ẩn, sắp xếp -----

    fn is_visible(&self) -> bool {
        // SAFETY: cửa sổ còn sống cùng `self`.
        unsafe { IsWindowVisible(self.window) != 0 }
    }

    /// Hiện ở màn hình đang có con trỏ. `fresh`: xóa chữ của lần trước.
    fn show(&self, fresh: bool) {
        if fresh {
            // SAFETY: chuỗi rỗng kết thúc bằng 0.
            unsafe { SetWindowTextW(self.edit, wide("").as_ptr()) };
            self.look(Scope::All, "");
        }
        self.view.borrow_mut().forget_drives();
        self.view.borrow_mut().set_decimal(settings::decimal_mark());
        let usage = self.view.borrow_mut().usage(now());
        self.send(Some(usage));
        if !self.view.borrow().is_connected() {
            self.link.connect();
        }
        let at = cursor();
        self.mouse.set((at.x, at.y));
        let mut monitor = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (96, 0);
        // SAFETY: các biến là nơi nhận, `monitor` khai đúng cỡ.
        unsafe {
            let handle = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(handle, &mut monitor);
            GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        let work = monitor.rcWork;
        let width = scale(WIDTH, dpi).min(work.right - work.left);
        let tallest = scale(draw::height(ROWS), dpi);
        let x = work.left + (work.right - work.left - width) / 2;
        let y = (work.top + (work.bottom - work.top) / 4).min(work.bottom - tallest).max(work.top);
        let height = scale(draw::height(self.view.borrow().len()), dpi);
        // Tạo lại font và đo chữ tốn vài ms nên chỉ làm khi đổi màn hình hoặc đổi sáng tối.
        let styled = {
            let look = self.look.borrow();
            look.dpi == dpi && look.dark == settings::is_dark()
        };
        if !styled {
            self.restyle(dpi);
        }
        if !self.is_visible() {
            // Nhận phím trước, vẽ sau: chuyển tiêu điểm có thể lâu, và cửa sổ chưa vẽ mà lộ ra thì nháy lên.
            draw::veil(self.window);
        }
        // SAFETY: các handle còn sống cùng `self`.
        unsafe {
            SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_SHOWWINDOW);
            SetForegroundWindow(self.window);
            if GetForegroundWindow() != self.window {
                // Khác với phím tắt đăng ký với Windows, Win+Space không kèm quyền nhảy lên trước.
                hook::tap_nothing();
                SetForegroundWindow(self.window);
            }
            SetFocus(self.edit);
        }
        self.look.borrow().shape(self.window, width, height);
        self.update();
        // SAFETY: cửa sổ còn sống cùng `self`.
        unsafe { RedrawWindow(self.window, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW) };
    }

    fn hide(&self) {
        self.scans.begin();
        self.view.borrow_mut().stop();
        // SAFETY: cửa sổ còn sống cùng `self`.
        unsafe {
            KillTimer(self.window, TIMER);
            KillTimer(self.window, CONTENT_TIMER);
            KillTimer(self.window, SUGGEST_TIMER);
            KillTimer(self.window, INSIDE_TIMER);
            KillTimer(self.window, PAINT_TIMER);
            ShowWindow(self.window, SW_HIDE);
        }
        self.hot.set(None);
    }

    fn toggle(&self) {
        if self.is_visible() { self.hide() } else { self.show(true) }
    }

    /// Tạo lại font và màu cho `dpi`, đặt lại ô nhập.
    fn restyle(&self, dpi: u32) {
        let look = Look::new(dpi, settings::is_dark());
        let font = look.input_font();
        let old = self.look.replace(look);
        let mut client = RECT::default();
        // SAFETY: font mới sống cùng `self.look`; font cũ chỉ bị hủy sau khi ô nhập đã đổi sang font mới.
        unsafe {
            SendMessageW(self.edit, WM_SETFONT, font as usize, 1);
            GetClientRect(self.window, &mut client);
        }
        drop(old);
        self.place_edit(client.right, dpi);
    }

    fn place_edit(&self, width: i32, dpi: u32) {
        let (left, height) = (scale(EDIT_LEFT, dpi), scale(EDIT_HEIGHT, dpi));
        let top = (scale(INPUT, dpi) - height) / 2;
        let right = (width - scale(EDIT_RIGHT, dpi)).max(left);
        self.placed.set(width);
        // SAFETY: ô nhập còn sống cùng `self`.
        unsafe {
            MoveWindow(self.edit, left, top, right - left, height, 1);
            InvalidateRect(self.edit, null(), 0);
        }
    }

    /// Vẽ lại sau khi trạng thái đổi.
    fn update(&self) {
        if !self.is_visible() {
            return;
        }
        let dpi = self.look.borrow().dpi;
        let (rows, retry) = {
            let v = self.view.borrow();
            (v.len(), !v.is_connected() || v.needs_refresh())
        };
        let mut r = RECT::default();
        // SAFETY: cửa sổ còn sống cùng `self`; `r` là nơi nhận.
        unsafe {
            GetWindowRect(self.window, &mut r);
            let height = scale(draw::height(rows), dpi);
            if height != r.bottom - r.top {
                let keep = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
                self.look.borrow().shape(self.window, r.right - r.left, height);
                SetWindowPos(self.window, null_mut(), 0, 0, r.right - r.left, height, keep);
            }
            InvalidateRect(self.window, null(), 0);
            KillTimer(self.window, PAINT_TIMER);
            if retry {
                SetTimer(self.window, TIMER, RETRY_MS, None);
            } else {
                KillTimer(self.window, TIMER);
            }
        }
    }

    fn paint(&self) {
        let view = self.view.borrow();
        let mut icons = self.icons.borrow_mut();
        let rows = view.lines().enumerate().skip(view.top()).take(ROWS).map(|(i, line)| {
            let key = match &line {
                Line::App(a) => Some(IconKey::of_path(&a.path, false)),
                Line::File(hit, _) => Some(IconKey::of(hit)),
                Line::Past(Past::Opened(item, _)) => Some(IconKey::of_path(&item.path, item.is_dir)),
                Line::Past(Past::Query(_)) | Line::Offer(_) | Line::Card(_) => None,
            };
            Row { icon: key.and_then(|k| icons.get(k)), line, selected: i == view.selected() }
        });
        let frame = Frame {
            rows: rows.collect(),
            footer: view.footer(),
            utc_offset: view.utc_offset(),
            scope: view.scope(),
            hot: self.hot.get(),
        };
        draw::paint(self.window, &self.look.borrow(), &frame);
    }

    fn paint_input(&self) {
        // SAFETY: ô nhập còn sống cùng `self`.
        let is_empty = unsafe { GetWindowTextLengthW(self.edit) == 0 };
        draw::paint_input(self.edit, &self.look.borrow(), is_empty, |dc| {
            // SAFETY: `edit_proc` là thủ tục gốc của ô nhập; DC còn sống hết lời gọi.
            unsafe { CallWindowProcW(self.edit_proc, self.edit, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize) };
        });
    }

    // ----- Tìm -----

    /// Gộp các phím đang chờ thành một truy vấn: bộ gõ Telex gửi nhiều Backspace liền nhau.
    fn search_when_idle(&self) {
        if !self.dirty.get() {
            return;
        }
        let mut m = MSG::default();
        // SAFETY: `m` là nơi nhận; tin nhắn không bị lấy ra khỏi hàng đợi.
        let more = unsafe { PeekMessageW(&mut m, null_mut(), WM_KEYFIRST, WM_KEYLAST, PM_NOREMOVE) };
        if more == 0 {
            self.read_text();
        }
    }

    /// Gửi truy vấn cho chữ đang có trong ô nhập, nếu nó đã đổi.
    fn read_text(&self) {
        self.dirty.set(false);
        let text = self.input_text();
        if text != self.view.borrow().text() {
            self.scans.begin();
        }
        let request = self.view.borrow_mut().typed(&text);
        self.changed(request);
    }

    fn input_text(&self) -> String {
        // SAFETY: bộ đệm dài hơn chữ một phần tử cho số 0 cuối, đúng như đã báo.
        unsafe {
            let mut buf = vec![0u16; GetWindowTextLengthW(self.edit) as usize + 1];
            let n = GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    /// Chuyển sang mục khác, và thay chữ trong ô nhập nếu khác.
    fn look(&self, scope: Scope, text: &str) {
        if text != self.input_text() {
            let end = text.encode_utf16().count();
            // SAFETY: chuỗi kết thúc bằng 0; ô nhập còn sống cùng `self`.
            unsafe {
                SetWindowTextW(self.edit, wide(text).as_ptr());
                SendMessageW(self.edit, EM_SETSEL, end, end as isize);
            }
        }
        self.dirty.set(false);
        self.scans.begin();
        let request = self.view.borrow_mut().look(scope, text);
        self.changed(request);
    }

    /// Làm những việc phải làm sau khi chữ hoặc mục thay đổi.
    fn changed(&self, request: Option<Request>) {
        let asked = request.is_some();
        self.send(request);
        if let Some(word) = self.view.borrow_mut().take_lookup() {
            _ = self.lookup.send(word);
        }
        let pause = self.view.borrow().is_typing_content();
        let suggest = self.view.borrow().wants_suggestions().is_some();
        let inside = self.view.borrow().wants_inside();
        // SAFETY: cửa sổ còn sống cùng `self`. Đặt lại đồng hồ sau mỗi phím.
        unsafe {
            if pause {
                SetTimer(self.window, CONTENT_TIMER, CONTENT_MS, None);
            } else {
                KillTimer(self.window, CONTENT_TIMER);
            }
            if suggest {
                SetTimer(self.window, SUGGEST_TIMER, SUGGEST_MS, None);
            } else {
                KillTimer(self.window, SUGGEST_TIMER);
            }
            if inside {
                SetTimer(self.window, INSIDE_TIMER, INSIDE_MS, None);
            } else {
                KillTimer(self.window, INSIDE_TIMER);
            }
        }
        if asked && self.is_visible() {
            // SAFETY: cửa sổ còn sống cùng `self`.
            unsafe { SetTimer(self.window, PAINT_TIMER, PAINT_MS, None) };
        } else {
            self.update();
        }
    }

    fn send(&self, request: Option<Request>) {
        if let Some(r) = request {
            self.link.send(r);
        }
    }

    fn save_history(&self) {
        let changed = self.view.borrow_mut().take_changed_history();
        if let (Some(data), Some(saver)) = (changed, &self.saver) {
            saver.save(data);
        }
    }

    fn read_mail(&self) {
        for event in self.mail.take() {
            if let Event::Done(action, result) = &event {
                self.view.borrow_mut().done(action, result.is_ok(), now());
                self.save_history();
            }
            match event {
                Event::Words(id, found) => {
                    let action = self.view.borrow_mut().words(id, found);
                    self.act(action);
                }
                Event::Suggestions(id, list) => self.view.borrow_mut().suggestions(id, list),
                Event::Apps(apps) => self.view.borrow_mut().set_apps(apps),
                Event::Connected => {
                    let usage = self.view.borrow_mut().usage(now());
                    self.send(Some(usage));
                    let request = self.view.borrow_mut().connected();
                    self.send(request);
                    if self.dialog.is_open() {
                        self.ask_scope();
                    }
                }
                Event::Lost => {
                    self.dialog.lost();
                    self.scans.begin();
                    self.view.borrow_mut().disconnected();
                }
                Event::Progress(id, p) => self.view.borrow_mut().progress(id, p),
                Event::Answer(Response { body: Answer::Scope { scope, problem }, .. }) => {
                    self.dialog.scope(scope, &problem);
                }
                Event::Answer(r) => {
                    if let Answer::Status(drives) = &r.body {
                        self.dialog.drives(drives.iter().map(|d| d.letter).collect());
                    }
                    let action = self.view.borrow_mut().answer(r);
                    self.act(action);
                    let similar = self.view.borrow_mut().take_similar();
                    self.send(similar);
                    self.read_files();
                }
                Event::Icon(key, icon) => {
                    let mut icons = self.icons.borrow_mut();
                    icons.wanted.retain(|k| *k != key);
                    icons.known.put(key, icon);
                }
                Event::Done(Action::StartService, Ok(())) => {
                    self.link.connect();
                    self.show(false);
                }
                Event::Done(_, Ok(())) => {}
                Event::Done(action, Err(e)) => {
                    let what = if action == Action::StartService {
                        "Không khởi động được dịch vụ"
                    } else {
                        "Không mở được"
                    };
                    self.view.borrow_mut().notice(format!("{what}: {e}"));
                    self.show(false);
                }
            }
        }
        self.update();
    }

    /// Bắt đầu đọc file ở luồng nền, nếu danh sách đã đủ.
    fn read_files(&self) {
        let Some(job) = self.view.borrow_mut().take_job() else { return };
        let (ticket, mail, pdfs) = (self.scans.begin(), Arc::clone(&self.mail), Arc::clone(&self.pdfs));
        let reading = self.reading.as_ref().filter(|_| self.choices.get().pictures);
        let reading = reading.map(|r| (Arc::clone(&r.texts), r.program.clone()));
        std::thread::spawn(move || {
            let mut pictures = Pictures::default();
            if let Some((texts, program)) = &reading {
                pictures.texts = Some(texts);
                if job.patient {
                    pictures.helper = Some(Box::new(Helper::new(program.clone(), Pace::Waited)));
                }
            }
            let report = |p| mail.post(Event::Progress(job.id, p));
            scan(&job.files, &job.needle, job.most, &ticket, &pdfs, pictures, &report);
        });
    }

    fn start_content(&self) {
        // SAFETY: cửa sổ còn sống cùng `self`.
        unsafe { KillTimer(self.window, CONTENT_TIMER) };
        let request = self.view.borrow_mut().start_content();
        self.send(request);
        self.update();
    }

    fn start_inside(&self) {
        let request = self.view.borrow_mut().start_inside();
        // Chưa có kết quả tìm tên thì đồng hồ gọi lại lần nữa.
        if !self.view.borrow().wants_inside() {
            // SAFETY: cửa sổ còn sống cùng `self`.
            unsafe { KillTimer(self.window, INSIDE_TIMER) };
        }
        self.send(request);
        self.update();
    }

    fn ask_suggestions(&self) {
        // SAFETY: cửa sổ còn sống cùng `self`.
        unsafe { KillTimer(self.window, SUGGEST_TIMER) };
        let Some((id, engine, text)) = self.view.borrow().wants_suggestions() else { return };
        let (suggest, mail) = (self.suggest, Arc::clone(&self.mail));
        std::thread::spawn(move || mail.post(Event::Suggestions(id, suggest(engine, &text))));
    }

    fn tick(&self) {
        if !self.view.borrow().is_connected() {
            self.link.connect();
        } else if self.view.borrow().needs_refresh() {
            let request = self.view.borrow_mut().refresh();
            self.send(request);
            self.send(Some(Request { id: 0, body: Ask::Status }));
        }
    }

    fn act(&self, action: Action) {
        if action == Action::None {
            return;
        }
        if let Action::Look(scope, text) = &action {
            return self.look(*scope, text);
        }
        if let Action::Copy(text) = &action {
            if let Err(e) = clipboard::copy(self.window, text) {
                self.view.borrow_mut().notice(format!("Không chép được: {e}"));
                self.update();
            } else {
                self.hide();
            }
            return;
        }
        // SAFETY: không nhận con trỏ. Phải gọi khi cửa sổ này còn ở trên cùng, để ứng dụng sắp mở được lên trước.
        unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let (act, mail) = (Arc::clone(&self.act), Arc::clone(&self.mail));
        std::thread::spawn(move || {
            let result = act(&action);
            mail.post(Event::Done(action, result));
        });
        self.hide();
    }

    // ----- Phím và chuột -----

    /// `true` nếu phím đã được xử lý, không đưa vào ô nhập nữa.
    fn key(&self, key: u16) -> bool {
        const C: u16 = b'C' as u16;
        if key == C && how() == How::Admin {
            let path = self.view.borrow().path();
            if let Some(path) = path {
                self.copy_path(&path);
            }
            return true;
        }
        if key == VK_OEM_COMMA && is_down(VK_CONTROL) {
            self.open_settings();
            return true;
        }
        let known = [VK_RETURN, VK_ESCAPE, VK_UP, VK_DOWN, VK_PRIOR, VK_NEXT, VK_DELETE, VK_TAB];
        if !known.contains(&key) {
            return false;
        }
        // Chữ gõ ngay trước phím này phải được tính.
        if self.dirty.get() {
            self.read_text();
        }
        let step = |by| self.view.borrow_mut().step(by);
        match key {
            VK_UP => {
                let recalled = self.view.borrow_mut().recall();
                if !recalled {
                    step(-1);
                }
            }
            VK_DELETE => {
                if !self.view.borrow_mut().delete() {
                    return false;
                }
                self.save_history();
            }
            VK_TAB => {
                let next = self.view.borrow().next_scope(if is_down(VK_SHIFT) { -1 } else { 1 });
                self.look(next, &self.input_text());
            }
            VK_DOWN => step(1),
            VK_PRIOR => step(-(ROWS as isize)),
            VK_NEXT => step(ROWS as isize),
            VK_RETURN => {
                let action = self.view.borrow_mut().enter(how());
                return {
                    self.act(action);
                    true
                };
            }
            _ if self.view.borrow_mut().leave_history() => {}
            // Lần lượt: xóa chữ, về mục Tất cả, rồi ẩn.
            _ if !self.input_text().is_empty() => {
                let scope = self.view.borrow().chosen_scope();
                self.look(scope, "");
            }
            _ if self.view.borrow().chosen_scope() != Scope::All => self.look(Scope::All, ""),
            _ => self.hide(),
        }
        self.update();
        true
    }

    /// Cửa sổ vẫn mở để người dùng thấy đã chép gì.
    fn copy_path(&self, path: &str) {
        let said = match clipboard::copy(self.window, path) {
            Ok(()) => format!("Đã chép: {path}"),
            Err(e) => format!("Không chép được: {e}"),
        };
        self.view.borrow_mut().notice(said);
        self.update();
    }

    fn spot(&self, (x, y): (i32, i32)) -> Option<Spot> {
        let mut r = RECT::default();
        // SAFETY: cửa sổ còn sống cùng `self`; `r` là nơi nhận.
        unsafe { GetClientRect(self.window, &mut r) };
        self.look.borrow().spot(x, y, r.right)
    }

    fn mouse_move(&self, at: (i32, i32)) {
        let p = cursor();
        if self.mouse.replace((p.x, p.y)) == (p.x, p.y) {
            return;
        }
        let spot = self.spot(at);
        let hot = spot.filter(|s| !matches!(s, Spot::Row(_)));
        if self.hot.replace(hot) != hot {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.window,
                dwHoverTime: 0,
            };
            // SAFETY: `track` khai đúng cỡ.
            unsafe { TrackMouseEvent(&mut track) };
            self.update();
        }
        let Some(Spot::Row(row)) = spot else { return };
        let moved = {
            let mut v = self.view.borrow_mut();
            let before = v.selected();
            v.point(row) && v.selected() != before
        };
        if moved {
            self.update();
        }
    }

    fn click(&self, at: (i32, i32)) {
        match self.spot(at) {
            None => {}
            Some(Spot::Row(row)) => {
                let action = self.view.borrow_mut().click(row, how());
                self.act(action);
            }
            Some(Spot::Scope(scope)) => self.look(scope, &self.input_text()),
            Some(Spot::Menu) => self.menu(),
            Some(Spot::Filter) => self.filter_menu(),
        }
    }

    /// Bấm chuột phải vào một kết quả thì hiện các cách mở nó; chỗ khác thì hiện menu chung.
    fn right_click(&self, at: (i32, i32)) {
        let Some(Spot::Row(row)) = self.spot(at) else { return self.menu() };
        let item = {
            let mut v = self.view.borrow_mut();
            if v.point(row) { v.item() } else { None }
        };
        let Some(item) = item else { return self.menu() };
        self.update();
        self.item_menu(item);
    }

    fn item_menu(&self, item: Item) {
        let at = cursor();
        // SAFETY: menu được tạo và hủy trong khối này; chuỗi kết thúc bằng 0.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            let add = |id, text: &str| AppendMenuW(menu, MF_STRING, id, wide(text).as_ptr());
            add(MENU_OPEN, "Mở\tEnter");
            if can_be_admin(&item) {
                add(MENU_ADMIN, "Mở bằng quyền admin\tCtrl+Shift+Enter");
            }
            // Ứng dụng không nằm trong thư mục nào.
            if item.app.is_none() {
                add(MENU_REVEAL, "Mở thư mục chứa\tCtrl+Enter");
                add(MENU_COPY, "Chép đường dẫn\tCtrl+Shift+C");
            }
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, self.window, null());
            DestroyMenu(menu);
            chosen as usize
        };
        let how = match chosen {
            MENU_OPEN => How::Open,
            MENU_ADMIN => How::Admin,
            MENU_REVEAL => How::Folder,
            MENU_COPY => return self.copy_path(&String::from_utf8_lossy(&item.path)),
            _ => return,
        };
        let action = self.view.borrow_mut().open(item, how);
        self.act(action);
    }

    /// Chọn bộ lọc bằng chuột; chữ của bộ lọc được viết vào ô nhập để thấy và sửa được.
    fn filter_menu(&self) {
        let at = cursor();
        // SAFETY: menu được tạo và hủy trong khối này, menu con bị hủy cùng menu cha; chuỗi kết thúc bằng 0.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            let mut id = MENU_FILTERS;
            for (group, items) in FILTERS {
                let sub = CreatePopupMenu();
                for (name, _) in *items {
                    AppendMenuW(sub, MF_STRING, id, wide(name).as_ptr());
                    id += 1;
                }
                AppendMenuW(menu, MF_POPUP, sub as usize, wide(group).as_ptr());
            }
            AppendMenuW(menu, MF_STRING, MENU_FOLDER, wide("Trong thư mục...").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, MENU_CLEAR, wide("Bỏ mọi bộ lọc").as_ptr());
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, self.window, null());
            DestroyMenu(menu);
            chosen as usize
        };
        let filter = match chosen {
            0 => return,
            MENU_CLEAR => None,
            MENU_FOLDER => {
                // Hộp chọn thư mục làm cửa sổ này ẩn đi, nên phải hiện lại sau đó.
                let folder = pick_folder(null_mut(), "Chỉ tìm trong thư mục nào?");
                self.show(false);
                let Some(folder) = folder else { return };
                Some(format!("path:\"{folder}\""))
            }
            id => {
                let all = FILTERS.iter().flat_map(|(_, items)| *items);
                all.clone().nth(id - MENU_FILTERS).map(|(_, filter)| (*filter).to_owned())
            }
        };
        let (scope, text) = self.view.borrow().filtered(filter.as_deref());
        self.look(scope, &text);
    }

    fn wheel(&self, delta: i32) {
        const NOTCH: i32 = 120;
        // Mỗi nấc cuộn 3 dòng.
        let total = self.wheel.get() + delta * 3;
        self.wheel.set(total % NOTCH);
        self.view.borrow_mut().scroll(-(total / NOTCH) as isize);
        self.update();
    }

    // ----- Biểu tượng cạnh đồng hồ -----

    fn tray_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uCallbackMessage: WM_TRAY,
            ..Default::default()
        }
    }

    /// Hiện, ẩn hoặc cập nhật biểu tượng.
    fn set_tray(&self, on: bool) {
        if on {
            self.add_tray_icon();
        } else if self.tray.get() {
            // SAFETY: dữ liệu khai đúng cỡ.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &self.tray_data()) };
        }
        self.tray.set(on);
    }

    fn add_tray_icon(&self) {
        let mut data = self.tray_data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        copy(&format!("QCsearch ({})", self.choices.get().hotkey.name()), &mut data.szTip);
        // SAFETY: `data` khai đúng cỡ. Icon số 1 nằm trong chính file chương trình.
        unsafe {
            data.hIcon = LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1));
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                Shell_NotifyIconW(NIM_MODIFY, &data);
            }
        }
    }

    fn warn(&self, text: &str) {
        if self.tray.get() {
            let mut data = self.tray_data();
            data.uFlags = NIF_INFO;
            data.dwInfoFlags = NIIF_WARNING;
            copy("QCsearch", &mut data.szInfoTitle);
            copy(text, &mut data.szInfo);
            // SAFETY: `data` khai đúng cỡ.
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        }
    }

    fn menu(&self) {
        let at = cursor();
        // SAFETY: menu được tạo và hủy trong khối này; chuỗi kết thúc bằng 0.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            let add = |flags, id, text: &str| AppendMenuW(menu, MF_STRING | flags, id, wide(text).as_ptr());
            let about = concat!("QCsearch ", env!("CARGO_PKG_VERSION"), " - ", env!("CARGO_PKG_AUTHORS"));
            add(MF_GRAYED, 0, about);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(0, MENU_OPEN, "Mở");
            add(0, MENU_SETTINGS, "Cài đặt...");
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(0, MENU_UNINSTALL, "Gỡ QCsearch...");
            add(0, MENU_QUIT, "Thoát");
            // Không có bước này thì menu không tự đóng khi bấm ra ngoài.
            SetForegroundWindow(self.window);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, self.window, null());
            DestroyMenu(menu);
            chosen as usize
        };
        match chosen {
            MENU_OPEN => self.show(true),
            MENU_SETTINGS => self.open_settings(),
            MENU_UNINSTALL => match setup::uninstall() {
                Ok(true) => {
                    // File đang mở nên bước gỡ ở trên chưa xóa được nó.
                    if let Some(r) = &self.reading {
                        r.background.forget();
                        settings::remove_empty_folder();
                    }
                    self.quit();
                }
                Ok(false) => {}
                Err(e) => self.report(Err(e)),
            },
            MENU_QUIT => self.quit(),
            _ => {}
        }
    }

    fn report(&self, result: io::Result<()>) {
        if let Err(e) = result {
            setup::show_error(&format!("Không làm được: {e}"));
        }
    }

    // ----- Cài đặt -----

    fn open_settings(&self) {
        let data = std::ptr::from_ref(self) as isize;
        let opened = self.dialog.open(&self.class, Some(dialog_proc), data, self.choices.get());
        self.report(opened);
        self.ask_scope();
    }

    fn ask_scope(&self) {
        self.send(Some(Request { id: 0, body: Ask::Scope(None) }));
        self.send(Some(Request { id: 0, body: Ask::Status }));
        if !self.view.borrow().is_connected() {
            self.link.connect();
        }
    }

    fn dialog_command(&self, id: i32) {
        match self.dialog.command(id) {
            None => {}
            Some(Command::Forget) => {
                let question = "Xóa hết lịch sử tìm kiếm và danh sách mục đã mở?\n\nFile của bạn không bị đụng tới.";
                if setup::ask_over(self.dialog.window(), question) {
                    self.view.borrow_mut().clear_history();
                    self.save_history();
                    self.update();
                    self.dialog.say("Đã xóa hết lịch sử.");
                }
            }
            Some(Command::Save(new, scope)) => {
                match self.apply(new) {
                    Err(e) => self.dialog.say(&e),
                    Ok(()) if scope.is_none() => self.dialog.say("Đã lưu, trừ phần ổ đĩa vì dịch vụ chưa chạy."),
                    Ok(()) => self.dialog.saving(),
                }
                if let Some(scope) = scope {
                    self.send(Some(Request { id: 0, body: Ask::Scope(Some(scope)) }));
                }
            }
        }
    }

    /// Dùng ngay các lựa chọn mới và ghi lại. Phím tắt không dùng được thì giữ phím cũ và báo lý do.
    fn apply(&self, mut new: Choices) -> Result<(), String> {
        let old = self.choices.get();
        let mut problem = Ok(());
        if new.keys() != old.keys() {
            Keys::unregister(self.window);
            if new.keys().register(self.window).is_err() {
                Keys::unregister(self.window);
                _ = old.keys().register(self.window);
                problem = Err(format!("{} đang bị phần mềm khác dùng.", new.hotkey.name()));
                (new.hotkey, new.win, new.win_s) = (old.hotkey, old.win, old.win_s);
            }
        }
        self.choices.set(new);
        if let Some(r) = self.reading.as_ref().filter(|_| new.pictures != old.pictures) {
            if new.pictures {
                r.background.start();
            } else {
                self.scans.begin();
                // Tắt nghĩa là không muốn giữ chữ của các ảnh nữa.
                r.background.forget();
            }
        }
        use_choices(&mut self.view.borrow_mut(), &new);
        self.set_tray(new.tray);
        (self.save)(&new).map_err(|e| format!("Chưa ghi lại được: {e}"))?;
        problem
    }

    fn quit(&self) {
        // SAFETY: cửa sổ còn sống cùng `self`; con trỏ tới `self` được xóa trong WM_DESTROY.
        unsafe { DestroyWindow(self.window) };
    }

    // ----- Tin nhắn -----

    /// `None`: để Windows xử lý theo mặc định.
    fn handle(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let at = (i32::from(l as i16), i32::from((l >> 16) as i16));
        match message {
            WM_HOTKEY => self.toggle(),
            WM_MAIL => self.read_mail(),
            WM_TIMER if w == CONTENT_TIMER => self.start_content(),
            WM_TIMER if w == SUGGEST_TIMER => self.ask_suggestions(),
            WM_TIMER if w == INSIDE_TIMER => self.start_inside(),
            WM_TIMER if w == PAINT_TIMER => self.update(),
            WM_TIMER => self.tick(),
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(1),
            WM_ACTIVATE if w & 0xFFFF == WA_INACTIVE as usize => self.hide(),
            WM_SETFOCUS => {
                // SAFETY: ô nhập còn sống cùng `self`.
                unsafe { SetFocus(self.edit) };
            }
            // Danh sách dài ra hay ngắn lại không đụng tới ô nhập.
            WM_SIZE if self.placed.get() == i32::from(l as i16) => {}
            WM_SIZE => {
                let dpi = self.look.borrow().dpi;
                self.place_edit(l as i16 as i32, dpi);
            }
            WM_COMMAND if l == self.edit as isize && (w >> 16) as u32 == EN_CHANGE => self.dirty.set(true),
            WM_CTLCOLOREDIT => {
                let look = self.look.borrow();
                let (brush, back) = look.input_back();
                // SAFETY: DC do Windows đưa trong tin nhắn này; cọ sống cùng `self.look`.
                unsafe {
                    SetTextColor(w as HDC, look.colors.text);
                    SetBkColor(w as HDC, back);
                }
                return Some(brush as LRESULT);
            }
            WM_MOUSEMOVE => self.mouse_move(at),
            WM_MOUSELEAVE => {
                self.hot.set(None);
                self.update();
            }
            WM_LBUTTONUP => self.click(at),
            WM_RBUTTONUP => self.right_click(at),
            WM_MOUSEWHEEL => self.wheel(i32::from((w >> 16) as i16)),
            WM_CLOSE => self.hide(),
            // Nhả Alt sau Alt+Space không được mở menu hệ thống.
            WM_SYSCOMMAND if w as u32 & 0xFFF0 == SC_KEYMENU => {}
            WM_DPICHANGED | WM_SETTINGCHANGE => {
                let dpi = if message == WM_DPICHANGED { (w & 0xFFFF) as u32 } else { self.look.borrow().dpi };
                self.restyle(dpi);
                self.update();
            }
            WM_TRAY => match l as u32 {
                WM_LBUTTONUP => self.show(true),
                WM_RBUTTONUP => self.menu(),
                _ => {}
            },
            WM_DESTROY => {
                Keys::unregister(self.window);
                self.scans.begin();
                if let Some(r) = &self.reading {
                    r.background.stop();
                }
                self.dialog.close();
                // SAFETY: sau bước này không tin nhắn nào còn dùng `self`.
                unsafe {
                    if self.tray.get() {
                        Shell_NotifyIconW(NIM_DELETE, &self.tray_data());
                    }
                    SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
                    PostQuitMessage(0);
                }
            }
            m if m == self.show_message => self.show(true),
            m if m == self.quit_message => self.quit(),
            m if m == self.settings_message => self.open_settings(),
            // Explorer vừa khởi động lại nên biểu tượng đã mất.
            m if m == self.taskbar_message && self.tray.get() => self.add_tray_icon(),
            _ => return None,
        }
        Some(0)
    }
}

/// Chép chữ vào mảng cố định, cắt bớt nếu dài, luôn chừa số 0 cuối.
fn copy(text: &str, to: &mut [u16]) {
    let room = to.len() - 1;
    for (slot, unit) in to[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

/// # Safety
/// `window` phải là cửa sổ tạo bởi [`create_window`] hoặc cửa sổ Cài đặt.
unsafe fn app<'a>(window: HWND) -> Option<&'a App> {
    // SAFETY: con trỏ hoặc rỗng, hoặc trỏ tới `App` còn sống trong `run`; chỉ luồng đó gọi tới đây.
    unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const App).as_ref() }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: thủ tục này chỉ gắn với cửa sổ do `create_window` tạo.
    let handled = unsafe { app(window) }.and_then(|a| a.handle(message, w, l));
    // SAFETY: chuyển tiếp nguyên các tham số Windows đưa.
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn dialog_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: con trỏ do `open_settings` đặt, trỏ tới `App` còn sống; cửa sổ này bị hủy trước `App`.
    if let Some(app) = unsafe { app(window) } {
        match message {
            WM_COMMAND => {
                app.dialog_command((w & 0xFFFF) as i32);
                return 0;
            }
            WM_CLOSE => {
                app.dialog.close();
                return 0;
            }
            WM_DPICHANGED => {
                // SAFETY: Windows gửi kèm một RECT sống hết tin nhắn.
                let at = unsafe { &*(l as *const RECT) };
                app.dialog.rescale((at.left, at.top));
                return 0;
            }
            WM_DESTROY => app.dialog.closed(),
            _ => {}
        }
    }
    // SAFETY: chuyển tiếp nguyên các tham số Windows đưa.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// Các tin nhắn làm ô nhập tự vẽ thẳng lên màn hình, không qua WM_PAINT.
const REDRAWS: &[u32] = &[
    WM_KEYDOWN,
    WM_CHAR,
    WM_SETTEXT,
    WM_LBUTTONDOWN,
    WM_LBUTTONDBLCLK,
    WM_CUT,
    WM_PASTE,
    WM_CLEAR,
    WM_UNDO,
    WM_SETFOCUS,
    WM_KILLFOCUS,
    WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION,
    EM_SETSEL,
    EM_REPLACESEL,
    EM_UNDO,
];

unsafe extern "system" fn edit_proc(edit: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: ô nhập luôn là con của cửa sổ do `create_window` tạo.
    let Some(app) = (unsafe { app(GetParent(edit)) }) else {
        // SAFETY: chuyển tiếp nguyên các tham số Windows đưa.
        return unsafe { DefWindowProcW(edit, message, w, l) };
    };
    match message {
        WM_KEYDOWN if app.key(w as u16) => return 0,
        // Ký tự điều khiển sinh ra từ Enter, Esc, Ctrl+Backspace: ô nhập sẽ kêu bíp hoặc chèn ô vuông.
        WM_CHAR if matches!(w, 0x09 | 0x0A | 0x0D | 0x1B | 0x7F) => return 0,
        // Ctrl+Shift+C đã được xử lý; không để ô nhập chép đè phần chữ đang chọn.
        WM_CHAR if w == 0x03 && is_down(VK_SHIFT) => return 0,
        // Gõ khi chưa kịp nhả Alt.
        WM_SYSCHAR => return 0,
        WM_MOUSEWHEEL => {
            app.wheel(i32::from((w >> 16) as i16));
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            app.paint_input();
            return 0;
        }
        _ => {}
    }
    // SAFETY: `edit_proc` là thủ tục gốc của ô nhập; các tham số được chuyển nguyên.
    let result = unsafe { CallWindowProcW(app.edit_proc, edit, message, w, l) };
    let moves = message == WM_MOUSEMOVE && w & MK_LBUTTON as usize != 0;
    if moves || REDRAWS.contains(&message) {
        // SAFETY: ô nhập còn sống.
        unsafe { InvalidateRect(edit, null(), 0) };
    }
    result
}
