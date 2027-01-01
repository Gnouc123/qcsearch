//! Điều khiển thanh: nhận tin của Windows, giữ dữ liệu, làm theo chuột.
#![allow(unsafe_code)]
// Handle cửa sổ là con trỏ về hình thức, nhưng không ai đọc vùng nhớ nó trỏ tới.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use qc_look::shapes::Area;
use qc_look::startup;
use qc_look::window::{all_of_class, area_of, class_of, exists, is_dark, owner_of, program_path, wide};
use qc_look::{BAR_CLASS, BAR_START_CLASS};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::RegisterPowerSettingNotification;
use windows_sys::Win32::System::Shutdown::{EWX_LOGOFF, ExitWindowsEx, SHTDN_REASON_FLAG_PLANNED};
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64};
use windows_sys::Win32::System::SystemServices::GUID_BATTERY_PERCENTAGE_REMAINING;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{ABN_FULLSCREENAPP, ABN_POSCHANGED};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

use crate::bar::Bar;
use crate::battery::{self, Battery};
use crate::filter::has_button;
use crate::glyph::Glyph;
use crate::icons::{self, Wanted};
use crate::layout::{Spot, Status};
use crate::menu::{Item, choose, follow_dark_mode};
use crate::network::{self, Ask, Network, ask};
use crate::note::{self, Note, Words};
use crate::panel::{HINT_CLASS, Hint, PANEL_CLASS, Panel};
use crate::pins::Pins;
use crate::place_files::{self, log};
use crate::power::Modes;
use crate::shelf::Shelf;
use crate::sound::{self, Order, Sound};
use crate::tasks::{Act, Group, Tasks, Window};
use crate::tray::{Host, Shared, window_of};
use crate::tray_message::{Id, Mouse, mouse_messages};
use crate::wifi::Wave;
use crate::windows::{self, Com, Program, facts, handle, run, run_as};
use crate::{old_pins, stock};

pub const CONTROL_CLASS: &str = "QCsearch.Thanh.DieuKhien";
/// Tin "hãy tự tắt" gửi tới cửa sổ điều khiển.
pub const QUIT: &str = "QCsearch.Thanh.Tat";
/// Tin người canh nhờ thanh làm: 0 là mở menu Start, 1 đến 9 là nút cửa sổ thứ mấy.
pub const ORDER: &str = "QCsearch.Thanh.Lenh";
pub const ORDER_DESKTOP: usize = 20;
pub const ORDER_START_MENU: usize = 21;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Nằm ngay trên taskbar Windows, để thử.
    Beside,
    /// Thay taskbar Windows.
    Replace,
    /// Như `Beside`, nhưng tự làm cả những việc Explorer đang lo. Chỉ để thử.
    Alone,
}

/// Mã thoát khi người dùng tự tắt; khác nó thì người canh mở lại thanh.
pub const DONE: i32 = 0;
const FAILED: i32 = 1;

const MAIL: u32 = WM_APP + 1;
pub const APPBAR: u32 = WM_APP + 2;

/// Các hẹn giờ của cửa sổ điều khiển.
const SCAN: usize = 1;
/// Mở một app làm Windows báo hàng chục lần; gộp lại xem một lần.
const SCAN_MS: u32 = 40;
const CLOCK: usize = 2;
const REBUILD: usize = 3;
const REBUILD_MS: u32 = 300;
/// Xem dải dành cho thanh có còn không.
const ROOM: usize = 4;
const ROOM_MS: u32 = 400;
/// Để chuột yên chừng này thì hiện chú thích.
const HOVER_MS: u32 = 400;
/// Hình của cửa sổ nào đã xin thì trong khoảng này không xin lại.
const ICON_AGAIN_MS: u64 = 1000;

/// Tin từ các luồng khác.
pub enum Event {
    Icon(Window, Option<Glyph>),
    /// Hình của ứng dụng ghim có mã này.
    PinIcon(String, Option<Glyph>),
    /// Biểu tượng cạnh đồng hồ vừa đổi.
    Tray,
    Sound(Option<Sound>),
    Network(Network),
    /// Các mạng Wi-Fi quanh đây.
    Waves(Vec<Wave>),
    /// Lời báo của chính thanh: tiêu đề và lời.
    Say(String, String),
    /// Bong bóng của ứng dụng.
    Words(Words),
    /// Explorer đã khởi động lại xong.
    ExplorerBack,
}

/// Hộp thư của luồng vẽ.
pub struct Mail {
    window: usize,
    list: Mutex<Vec<Event>>,
}

impl Mail {
    pub fn post(&self, e: Event) {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        list.push(e);
        if list.len() == 1 {
            // SAFETY: tin nhắn không mang con trỏ.
            unsafe { PostMessageW(self.window as HWND, MAIL, 0, 0) };
        }
    }

    fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.list.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Đang giữ chuột trên một biểu tượng.
#[derive(Clone, Copy)]
struct Held {
    id: Id,
    from: (i32, i32),
    moving: bool,
}

pub struct App {
    mode: Mode,
    control: HWND,
    mail: Arc<Mail>,
    pub shared: Arc<Shared>,
    pub tasks: RefCell<Tasks>,
    programs: RefCell<HashMap<Window, Program>>,
    pub icons: RefCell<HashMap<Window, Glyph>>,
    pub pins: RefCell<Pins>,
    pub pin_icons: RefCell<HashMap<String, Glyph>>,
    asked: RefCell<HashMap<Window, u64>>,
    painter: Sender<Wanted>,
    pub speaker: Sender<Order>,
    bars: RefCell<Vec<Rc<Bar>>>,
    pub sound: RefCell<Option<Sound>>,
    network: RefCell<Network>,
    pub battery: Cell<Option<Battery>>,
    /// Các mức hiệu năng, đọc lại mỗi lần mở bảng pin.
    pub power: RefCell<Modes>,
    /// Giờ và ngày.
    pub clock: RefCell<(String, String)>,
    pub panel: Panel,
    pub hint: Hint,
    pub note: Note,
    pub waves: RefCell<Vec<Wave>>,
    host: RefCell<Option<Host>>,
    held: Cell<Option<Held>>,
    /// Đang mở menu thì không hiện chú thích đè lên.
    in_menu: Cell<bool>,
    /// Vừa bấm ô này: không hiện chú thích nữa cho đến khi chuột sang ô khác, kẻo đè lên menu của ứng dụng.
    quiet: Cell<bool>,
    /// Chỗ của các biểu tượng như đang có trên đĩa.
    saved: RefCell<String>,
    /// Ô vừa được nhấn, để lần nhả ở ô khác không tính là bấm.
    pressed: Cell<Option<Spot>>,
    shell_message: u32,
    quit_message: u32,
    order_message: u32,
    /// Các cửa sổ vừa thu nhỏ bằng Win+D, để hiện lại.
    lowered: RefCell<Vec<Window>>,
    /// Lúc bắt đầu đếm và số lần phải ẩn lại taskbar từ đó.
    hides: Cell<(u64, u32)>,
    /// Lúc bắt đầu đếm và số lần phải xin lại dải dành cho thanh từ đó.
    asks: Cell<(u64, u32)>,
}

thread_local! {
    static APP: OnceCell<&'static App> = const { OnceCell::new() };
}

fn app() -> Option<&'static App> {
    APP.with(|a| a.get().copied())
}

fn message_id(name: &str) -> u32 {
    // SAFETY: tên kết thúc bằng 0.
    unsafe { RegisterWindowMessageW(wide(name).as_ptr()) }
}

fn now() -> SYSTEMTIME {
    let mut t = SYSTEMTIME::default();
    // SAFETY: `t` là nơi nhận.
    unsafe { GetLocalTime(&mut t) };
    t
}

fn format(write: impl FnOnce(*mut u16, i32) -> i32) -> String {
    let mut buf = [0u16; 128];
    let n = write(buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize])
}

fn date(t: &SYSTEMTIME, style: u32) -> String {
    // SAFETY: tên rỗng là ngôn ngữ đang chọn; bộ đệm dài đúng như đã báo.
    format(|to, n| unsafe { GetDateFormatEx(null(), style, t, null(), to, n, null()) })
}

pub fn long_date(t: &SYSTEMTIME) -> String {
    const DAYS: [&str; 7] = ["Chủ nhật", "Thứ hai", "Thứ ba", "Thứ tư", "Thứ năm", "Thứ sáu", "Thứ bảy"];
    let name = DAYS[usize::from(t.wDayOfWeek) % 7];
    format!("{name}, {} tháng {}, {}", t.wDay, t.wMonth, t.wYear)
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    // SAFETY: `p` là nơi nhận.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Bảo thanh đang chạy tự tắt và chờ nó tắt xong, tối đa 5 giây.
pub fn stop_running() {
    for window in all_of_class(CONTROL_CLASS) {
        // SAFETY: tin nhắn không mang con trỏ; handle được kiểm tra và đóng đúng một lần.
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, owner_of(window).1);
            PostMessageW(window, message_id(QUIT), 0, 0);
            if !process.is_null() {
                WaitForSingleObject(process, 5000);
                CloseHandle(process);
            }
        }
    }
}

pub fn is_running() -> bool {
    !all_of_class(CONTROL_CLASS).is_empty()
}

fn register(class: &str, proc: WNDPROC, style: WNDCLASS_STYLES) {
    let class = wide(class);
    // SAFETY: tên lớp kết thúc bằng 0 và sống hết lời gọi; hàm cửa sổ đúng kiểu và sống suốt chương trình.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            style,
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
    }
}

/// Chạy đến khi có lệnh tắt. Trả về mã thoát.
pub fn run_bar(mode: Mode) -> i32 {
    let _com = Com::start();
    register(CONTROL_CLASS, Some(control_proc), 0);
    register(BAR_CLASS, Some(bar_proc), CS_DBLCLKS);
    register(BAR_START_CLASS, Some(start_proc), 0);
    register(PANEL_CLASS, Some(panel_proc), CS_DBLCLKS);
    register(HINT_CLASS, Some(hint_proc), 0);
    register(note::CLASS, Some(note_proc), 0);
    // Cửa sổ thường nhưng không hiện: cửa sổ chỉ nhận tin không nghe được các tin gửi cho mọi cửa sổ.
    // SAFETY: tên lớp kết thúc bằng 0.
    let control = unsafe {
        let class = wide(CONTROL_CLASS);
        let (class, instance) = (class.as_ptr(), GetModuleHandleW(null()));
        CreateWindowExW(WS_EX_TOOLWINDOW, class, null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
    };
    if control.is_null() {
        log("không tạo được cửa sổ điều khiển");
        return FAILED;
    }
    if mode == Mode::Replace
        && let Err(e) = stock::hide()
    {
        log(&format!("không ẩn được taskbar: {e}"));
        return FAILED;
    }
    let mail = Arc::new(Mail { window: control as usize, list: Mutex::default() });
    let places = place_files::icons().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let app: &'static App = Box::leak(Box::new(App {
        mode,
        control,
        mail: Arc::clone(&mail),
        shared: Arc::new(Shared::new(Shelf::load(&places))),
        tasks: RefCell::default(),
        programs: RefCell::default(),
        icons: RefCell::default(),
        pins: RefCell::default(),
        pin_icons: RefCell::default(),
        asked: RefCell::default(),
        painter: icons::start(Arc::clone(&mail)),
        speaker: sound::start(Arc::clone(&mail)),
        bars: RefCell::default(),
        sound: RefCell::new(None),
        network: RefCell::default(),
        battery: Cell::new(battery::read()),
        power: RefCell::default(),
        clock: RefCell::default(),
        panel: Panel::default(),
        hint: Hint::default(),
        note: Note::default(),
        waves: RefCell::default(),
        host: RefCell::new(None),
        held: Cell::new(None),
        in_menu: Cell::new(false),
        quiet: Cell::new(false),
        saved: RefCell::new(places),
        pressed: Cell::new(None),
        shell_message: message_id("SHELLHOOK"),
        quit_message: message_id(QUIT),
        order_message: message_id(ORDER),
        lowered: RefCell::default(),
        hides: Cell::new((0, 0)),
        asks: Cell::new((0, 0)),
    }));
    APP.with(|a| _ = a.set(app));
    follow_dark_mode();
    app.load_pins();
    app.tick();
    app.scan();
    app.rebuild();
    if app.bars.borrow().is_empty() {
        log("không tạo được thanh");
        stock::restore();
        return FAILED;
    }
    *app.host.borrow_mut() = Host::start(Arc::clone(&app.shared), Arc::clone(&mail));
    app.tell_area();
    network::start(mail);
    // SAFETY: hàm nhận sự kiện đúng kiểu và sống suốt chương trình; cửa sổ còn sống; khóa là hằng của Windows.
    unsafe {
        RegisterShellHookWindow(control);
        RegisterPowerSettingNotification(control, &GUID_BATTERY_PERCENTAGE_REMAINING, DEVICE_NOTIFY_WINDOW_HANDLE);
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hook = |from, to| SetWinEventHook(from, to, null_mut(), Some(changed), 0, 0, flags);
        hook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE);
        hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED);
    }
    // Cửa sổ mở trong lúc thanh đang dựng, trước khi có các tin trên, thì chưa ai thấy.
    app.ask_scan();
    log(&format!("thanh đã chạy, {mode:?}"));

    let mut m = MSG::default();
    // SAFETY: `m` là nơi nhận.
    unsafe {
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    app.leave();
    log("thanh đã tắt");
    DONE
}

/// Như [`run_bar`], nhưng dù hỏng kiểu gì cũng trả taskbar Windows.
pub fn start(mode: Mode) -> i32 {
    if is_running() {
        return DONE;
    }
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(&format!("lỗi: {info}"));
        stock::restore();
        old(info);
        // Hàm cửa sổ không được để lỗi lọt ra ngoài; thoát luôn để người canh mở lại.
        std::process::exit(FAILED);
    }));
    // Lần trước có thể đã tắt đột ngột mà chưa kịp trả.
    if mode != Mode::Replace {
        stock::restore();
    }
    run_bar(mode)
}

impl App {
    fn leave(&self) {
        // Bỏ cửa sổ giả trước, để lời gọi trả taskbar tới thẳng Explorer.
        drop(self.host.take());
        drop(self.bars.take());
        stock::restore();
    }

    pub fn redraw(&self) {
        for b in self.bars.borrow().iter() {
            b.redraw();
        }
    }

    pub fn main_bar(&self) -> Option<Rc<Bar>> {
        let bars = self.bars.borrow();
        bars.iter().find(|b| b.main).or(bars.first()).cloned()
    }

    fn bar_of(&self, window: HWND) -> Option<Rc<Bar>> {
        self.bars.borrow().iter().find(|b| b.window == window || b.start == window).cloned()
    }

    /// Thanh ở cùng cột màn hình với `a`.
    pub fn bar_near(&self, a: &Area) -> Option<Rc<Bar>> {
        let middle = (a.left + a.right) / 2;
        self.bars.borrow().iter().find(|b| (b.area.get().left..b.area.get().right).contains(&middle)).cloned()
    }

    /// Dựng lại mọi thanh, khi số màn hình, độ phân giải, mức phóng hay giao diện đổi.
    fn rebuild(&self) {
        unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
            // SAFETY: `out` là con trỏ tới `Vec` ở dưới, còn sống suốt EnumDisplayMonitors.
            unsafe { (*(out as *mut Vec<HMONITOR>)).push(m) };
            1
        }
        self.close_panel();
        self.hide_hint();
        let old = std::mem::take(&mut *self.bars.borrow_mut());
        drop(old);
        let mut monitors: Vec<HMONITOR> = Vec::new();
        // SAFETY: `add` đúng kiểu và chỉ chạy trong lời gọi này.
        unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), (&raw mut monitors) as LPARAM) };
        let height = bar_height();
        let bars: Vec<_> = monitors.into_iter().filter_map(|m| Bar::new(m, height)).map(Rc::new).collect();
        *self.bars.borrow_mut() = bars;
        self.arrange();
        self.tell_area();
        self.make_way();
        self.ask_room();
    }

    fn ask_room(&self) {
        // SAFETY: như trong `ask_scan`.
        unsafe { SetTimer(self.control, ROOM, ROOM_MS, None) };
    }

    /// Cửa sổ phóng to phải dừng trên thanh. Explorer có lúc quên dải đã hứa; xin lại, không được thì tự đặt.
    fn check_room(&self) {
        const EACH_MS: u64 = 60_000;
        const MOST: u32 = 6;
        // SAFETY: không nhận con trỏ.
        let now = unsafe { GetTickCount64() };
        for b in self.bars.borrow().clone().iter().filter(|b| !b.has_room()) {
            let (since, count) = self.asks.get();
            let (since, count) = if now - since > EACH_MS { (now, 0) } else { (since, count) };
            self.asks.set((since, count + 1));
            if count >= MOST {
                return;
            }
            log(&format!("cửa sổ phóng to đang bị thanh che, xin lại chỗ lần {}", count + 1));
            if count == 0 {
                b.dock()
            } else {
                b.reserve()
            }
            self.ask_room();
        }
    }

    fn tell_area(&self) {
        if let Some(b) = self.main_bar() {
            self.shared.set_area(&b.area.get());
        }
    }

    /// Chia lại chỗ và vẽ lại.
    fn arrange(&self) {
        let bars = self.bars.borrow().clone();
        for b in &bars {
            b.arrange(self);
            b.redraw();
        }
        self.tell_places();
    }

    fn tell_places(&self) {
        let mut places = self.drawer_places();
        if let Some(b) = self.main_bar() {
            let layout = b.layout.borrow();
            let shelf = self.shared.shelf();
            for (i, icon) in shelf.list(true).iter().enumerate() {
                if let Some(a) = layout.area(Spot::Tray(i)) {
                    places.push((icon.id, b.on_screen(&a)));
                }
            }
        }
        self.shared.set_places(places);
    }

    fn make_way(&self) {
        let bars = self.bars.borrow().clone();
        for b in &bars {
            b.make_way();
        }
    }

    // ----- Cửa sổ -----

    fn ask_scan(&self) {
        // SAFETY: hẹn giờ của cửa sổ do luồng này tạo; đặt lại thì thay lần hẹn cũ.
        unsafe { SetTimer(self.control, SCAN, SCAN_MS, None) };
    }

    fn scan(&self) {
        let list = windows::all();
        // Hỏi chương trình của cửa sổ có thể làm Windows gọi ngược vào thanh, nên hỏi trước khi giữ danh sách.
        let unknown: Vec<Window> = {
            let tasks = self.tasks.borrow();
            list.iter().copied().filter(|w| !tasks.contains(*w)).collect()
        };
        let found: Vec<_> = unknown.into_iter().map(|w| (w, Program::of(handle(w)))).collect();
        self.programs.borrow_mut().extend(found);
        let (new, changed) = {
            let (programs, pins) = (self.programs.borrow(), self.pins.borrow());
            self.tasks.borrow_mut().sync(&list, |w| {
                let program = programs.get(&w).cloned().unwrap_or_default();
                pins.owner(&program.path, &program.id).unwrap_or_else(|| program.key(w))
            })
        };
        for w in new {
            self.ask_icon(w);
        }
        if changed {
            let tasks = self.tasks.borrow();
            self.programs.borrow_mut().retain(|w, _| tasks.contains(*w));
            self.icons.borrow_mut().retain(|w, _| tasks.contains(*w));
            self.asked.borrow_mut().retain(|w, _| tasks.contains(*w));
        }
        let front = self.tasks.borrow_mut().activate(windows::front());
        let swept = self.shared.shelf().sweep(|w| exists(window_of(&Id { window: w, ..Default::default() })));
        if changed || swept {
            self.arrange();
        } else if front {
            self.redraw();
        }
        self.make_way();
    }

    fn ask_icon(&self, w: Window) {
        // SAFETY: không nhận con trỏ.
        let now = unsafe { GetTickCount64() };
        let recent = self.asked.borrow().get(&w).is_some_and(|t| now - t < ICON_AGAIN_MS);
        if recent {
            return;
        }
        if let Some(p) = self.programs.borrow().get(&w) {
            self.asked.borrow_mut().insert(w, now);
            _ = self.painter.send(Wanted::Window(w, p.clone()));
        }
    }

    fn activated(&self) {
        if self.tasks.borrow_mut().activate(windows::front()) {
            self.redraw();
        }
        self.make_way();
    }

    fn shell(&self, what: u32, window: HWND) {
        match what {
            HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWREPLACED => self.ask_scan(),
            HSHELL_REDRAW => {
                if self.tasks.borrow().contains(window as Window) {
                    self.ask_icon(window as Window);
                }
            }
            _ if what == HSHELL_REDRAW | HSHELL_HIGHBIT => {
                if self.tasks.borrow_mut().flash(window as Window) {
                    self.redraw();
                }
            }
            _ if what & !HSHELL_HIGHBIT == HSHELL_WINDOWACTIVATED => {
                self.activated();
                if !self.tasks.borrow().contains(window as Window) {
                    self.ask_scan();
                }
            }
            HSHELL_MONITORCHANGED => self.make_way(),
            HSHELL_APPCOMMAND if self.is_alone() => self.volume_key(window as isize),
            _ => {}
        }
    }

    fn group(&self, i: usize) -> Option<Group> {
        self.tasks.borrow().groups().get(i).cloned()
    }

    fn act(&self, group: &Group, at: (i32, i32)) {
        // Tin "cửa sổ nào đang dùng" có thể đến sau cú bấm này.
        self.tasks.borrow_mut().activate(windows::front());
        let act = self.tasks.borrow().click(group, windows::is_minimized);
        match act {
            Act::Open => self.open_more(group),
            Act::Show(w) => windows::show(w),
            Act::Minimize(w) => windows::minimize(w),
            Act::Choose(list) => self.choose_window(&list, at),
        }
    }

    fn choose(&self, at: (i32, i32), items: &[Item]) -> Option<usize> {
        self.hide_hint();
        self.in_menu.set(true);
        let chosen = choose(self.control, at, items);
        self.in_menu.set(false);
        chosen
    }

    fn choose_window(&self, list: &[Window], at: (i32, i32)) {
        let front = windows::front();
        let item = |w: &Window| {
            let title: String = windows::title(*w).chars().take(80).collect();
            let Item::Text(title) = Item::text(&title) else { unreachable!() };
            if *w == front { Item::Checked(title) } else { Item::Text(title) }
        };
        let items: Vec<Item> = list.iter().map(item).collect();
        if let Some(w) = self.choose(at, &items).and_then(|i| list.get(i)) {
            windows::show(*w);
        }
    }

    /// Các nút không đủ chỗ: cửa sổ đang mở, và ứng dụng ghim chưa mở.
    fn choose_rest(&self, groups: &[Group], at: (i32, i32)) {
        let windows: Vec<Window> = groups.iter().flat_map(|g| g.windows.iter().copied()).collect();
        let closed: Vec<&Group> = groups.iter().filter(|g| g.windows.is_empty()).collect();
        if closed.is_empty() {
            return self.choose_window(&windows, at);
        }
        let mut items: Vec<Item> =
            windows.iter().map(|w| Item::text(&windows::title(*w).chars().take(80).collect::<String>())).collect();
        items.push(Item::Line);
        let name = |g: &&Group| self.pins.borrow().get(&g.app).map_or(String::new(), |p| p.name.clone());
        items.extend(closed.iter().map(|g| Item::text(&name(g))));
        match self.choose(at, &items) {
            Some(i) if i < windows.len() => windows::show(windows[i]),
            Some(i) if i > windows.len() => self.open_more(closed[i - windows.len() - 1]),
            _ => {}
        }
    }

    // ----- Ứng dụng ghim -----

    /// Lần đầu thì lấy các ứng dụng đang ghim trên taskbar Windows.
    fn load_pins(&self) {
        let (Some(file), Some(links)) = (place_files::pins(), place_files::links()) else { return };
        match std::fs::read_to_string(&file) {
            Ok(text) => *self.pins.borrow_mut() = Pins::load(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut pins = Pins::default();
                let taken = old_pins::read(&links).into_iter().filter(|p| pins.add(p.clone())).count();
                log(&format!("lấy {taken} ứng dụng ghim từ taskbar Windows"));
                *self.pins.borrow_mut() = pins;
                self.save_pins();
            }
            // Không đọc được thì để nguyên file, không ghi đè.
            Err(e) => return log(&format!("không đọc được danh sách ghim: {e}")),
        }
        self.tasks.borrow_mut().pins = self.pins.borrow().keys();
        for pin in self.pins.borrow().iter() {
            _ = self.painter.send(Wanted::Pin(pin.clone()));
        }
    }

    fn save_pins(&self) {
        let Some(file) = place_files::pins() else { return };
        // Ghi ra file tạm rồi đổi tên, để mất điện giữa chừng không mất danh sách.
        let new = file.with_extension("moi");
        let text = self.pins.borrow().save();
        if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &file)) {
            log(&format!("không lưu được danh sách ghim: {e}"));
        }
    }

    fn pins_changed(&self) {
        self.tasks.borrow_mut().pins = self.pins.borrow().keys();
        self.save_pins();
        self.arrange();
        self.redraw();
    }

    fn pin(&self, group: &Group) {
        let program = group.windows.iter().find_map(|w| self.programs.borrow().get(w).cloned());
        let Some(pin) = program.map(|p| p.pin()) else { return };
        // Cửa sổ không cho biết chương trình của nó thì không ghim được.
        if pin.key() == group.app && self.pins.borrow_mut().add(pin.clone()) {
            _ = self.painter.send(Wanted::Pin(pin));
            self.pins_changed();
        }
    }

    fn unpin(&self, group: &Group) {
        let Some(pin) = self.pins.borrow_mut().remove(&group.app) else { return };
        self.pin_icons.borrow_mut().remove(&group.app);
        // Chỉ xóa bản chép của ta.
        if let Some(links) = place_files::links().filter(|l| std::path::Path::new(&pin.open).parent() == Some(l)) {
            _ = std::fs::remove_file(links.join(std::path::Path::new(&pin.open).file_name().unwrap_or_default()));
        }
        self.pins_changed();
    }

    /// Đang giữ chuột trên một nút ghim thì nó là nút thứ mấy.
    fn held_pin(&self) -> Option<usize> {
        match self.pressed.get() {
            Some(Spot::Task(i)) if i < self.tasks.borrow().pins.len() => Some(i),
            _ => None,
        }
    }

    fn task_menu(&self, group: &Group, at: (i32, i32)) {
        let pinned = self.pins.borrow().get(&group.app).map(|p| p.name.clone());
        if group.windows.is_empty() {
            let items = [Item::text(&pinned.unwrap_or_default()), Item::Line, Item::text("Bỏ ghim khỏi thanh")];
            return match self.choose(at, &items) {
                Some(0) => self.open_more(group),
                Some(2) => self.unpin(group),
                _ => {}
            };
        }
        let many = group.windows.len();
        let close = if many > 1 { format!("Đóng cả {many} cửa sổ") } else { "Đóng".into() };
        let pin = if pinned.is_some() { "Bỏ ghim khỏi thanh" } else { "Ghim vào thanh" };
        let items = [Item::text("Mở thêm"), Item::text(pin), Item::text("Thu nhỏ"), Item::Line, Item::Text(close)];
        match self.choose(at, &items) {
            Some(0) => self.open_more(group),
            Some(1) if pinned.is_some() => self.unpin(group),
            Some(1) => self.pin(group),
            Some(2) => group.windows.iter().for_each(|w| windows::minimize(*w)),
            Some(4) => {
                let refused = group.windows.iter().filter(|w| !windows::close(**w)).count();
                if refused > 0 {
                    let text = "Ứng dụng này chạy bằng quyền quản trị nên phải đóng ngay trong cửa sổ của nó.";
                    let area = Area::new(at.0, at.1, at.0, at.1);
                    self.show_hint(text, &area, self.dpi());
                }
            }
            _ => {}
        }
    }

    fn dpi(&self) -> u32 {
        self.main_bar().map_or(96, |b| b.look.borrow().dpi)
    }

    fn open_more(&self, group: &Group) {
        if let Some(open) = self.pins.borrow().get(&group.app).map(|p| p.open.clone()) {
            return run(&open, "");
        }
        let program = group.windows.iter().find_map(|w| self.programs.borrow().get(w).cloned());
        if let Some(p) = program {
            p.open();
        }
    }

    // ----- Nút Start -----

    /// Mở menu Start của QCsearch, hoặc mở QCsearch nếu nó chưa chạy.
    fn open_start(&self, button: HWND) {
        /// Giống `START_ID` trong QCsearch.
        const START_ID: usize = 2;
        self.close_panel();
        let window = all_of_class("QCsearch.Window").into_iter().next();
        let ours = |w: &HWND| program_path(owner_of(*w).1).to_lowercase().ends_with(r"\qcsearch.exe");
        match window.filter(ours) {
            // SAFETY: tin nhắn chỉ mang handle. Thanh vừa được bấm nên được quyền trao chỗ đứng trước.
            Some(w) => unsafe {
                AllowSetForegroundWindow(owner_of(w).1);
                PostMessageW(w, WM_HOTKEY, START_ID, button as isize);
            },
            None => {
                let beside = std::env::current_exe().ok().map(|p| p.with_file_name("qcsearch.exe"));
                let installed =
                    std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"QCsearch\qcsearch.exe"));
                if let Some(p) = [beside, installed].into_iter().flatten().find(|p| p.exists()) {
                    run(&p.to_string_lossy(), "");
                }
            }
        }
    }

    fn start_menu(&self, at: (i32, i32)) {
        type Do = fn();
        let list: [(&str, Do); 16] = [
            ("Ứng dụng đã cài", || run("ms-settings:appsfeatures", "")),
            ("Nguồn điện", || run("ms-settings:powersleep", "")),
            ("Trình quản lý thiết bị", || run("devmgmt.msc", "")),
            ("Kết nối mạng", || run("ms-settings:network", "")),
            ("Quản lý ổ đĩa", || run("diskmgmt.msc", "")),
            ("", || {}),
            ("PowerShell", || run("powershell.exe", "")),
            ("PowerShell (quản trị)", || run_as("powershell.exe", "", true)),
            ("", || {}),
            ("Quản lý tác vụ", || run("taskmgr.exe", "")),
            ("Cài đặt Windows", || run("ms-settings:", "")),
            ("Mở thư mục", || run("shell:MyComputerFolder", "")),
            ("Chạy...", || run("rundll32.exe", "shell32.dll,#61")),
            ("Màn hình nền", show_desktop),
            ("", || {}),
            ("Đăng xuất...", sign_out),
        ];
        let items: Vec<Item> =
            list.iter().map(|(name, _)| if name.is_empty() { Item::Line } else { Item::text(name) }).collect();
        if let Some((_, act)) = self.choose(at, &items).and_then(|i| list.get(i)) {
            act();
        }
    }

    fn bar_menu(&self, at: (i32, i32)) {
        let leave = if self.mode == Mode::Replace { "Trả taskbar Windows" } else { "Đóng thanh QCsearch" };
        let items = [Item::text("Quản lý tác vụ"), Item::text("Màn hình nền"), Item::Line, Item::text(leave)];
        match self.choose(at, &items) {
            Some(0) => run("taskmgr.exe", ""),
            Some(1) => show_desktop(),
            Some(3) => {
                if self.mode == Mode::Replace {
                    // Trả hẳn: lần đăng nhập sau thanh cũng không tự mở.
                    _ = startup::set(startup::BAR, None);
                }
                self.quit();
            }
            _ => {}
        }
    }

    /// Phím âm lượng; có Explorer thì nó làm.
    fn volume_key(&self, l: isize) {
        const MUTE: isize = 8;
        const DOWN: isize = 9;
        const UP: isize = 10;
        match l >> 16 & 0xFFF {
            MUTE => self.toggle_mute(),
            DOWN => self.nudge_volume(false),
            UP => self.nudge_volume(true),
            _ => {}
        }
    }

    /// Không có Explorer: thanh phải lo cả những việc Explorer vẫn lo.
    fn is_alone(&self) -> bool {
        // SAFETY: không nhận tham số.
        self.mode == Mode::Alone || unsafe { GetShellWindow() }.is_null() && stock::taskbars().is_empty()
    }

    /// Việc người canh nhờ, khi không có Explorer.
    fn order(&self, what: usize) {
        let Some(bar) = self.main_bar() else { return };
        let corner = (bar.area.get().left, bar.area.get().top);
        match what {
            0 => self.open_start(bar.start),
            ORDER_START_MENU => self.start_menu(corner),
            ORDER_DESKTOP => self.toggle_desktop(),
            n => {
                if let Some(g) = n.checked_sub(1).and_then(|i| self.group(i)) {
                    self.act(&g, corner);
                }
            }
        }
    }

    /// Thu nhỏ mọi cửa sổ; lần sau thì hiện lại đúng những cửa sổ đó.
    fn toggle_desktop(&self) {
        let groups = self.tasks.borrow().groups();
        let open: Vec<Window> =
            groups.into_iter().flat_map(|g| g.windows).filter(|w| !windows::is_minimized(*w)).collect();
        if open.is_empty() {
            self.lowered.take().into_iter().rev().for_each(windows::show);
        } else {
            open.iter().for_each(|w| windows::minimize(*w));
            *self.lowered.borrow_mut() = open;
        }
    }

    fn quit(&self) {
        // SAFETY: không nhận con trỏ. Menu đang mở có vòng lặp riêng, phải đóng nó trước.
        unsafe {
            EndMenu();
            PostQuitMessage(DONE);
        }
    }

    // ----- Biểu tượng của ứng dụng -----

    fn save_places(&self) {
        let now = self.shared.shelf().save();
        if *self.saved.borrow() != now
            && let Some(f) = place_files::icons()
            && std::fs::write(f, &now).is_ok()
        {
            *self.saved.borrow_mut() = now;
        }
    }

    /// Báo một mã cho chủ của biểu tượng, theo bản mà nó đã khai.
    pub fn tell_icon(&self, id: &Id, code: u32) {
        let shelf = self.shared.shelf();
        let Some((callback, version)) = shelf.find(id).map(|i| (i.callback, i.version)) else { return };
        drop(shelf);
        let (w, l) = if version >= 4 { (0, code | id.number << 16) } else { (id.number as usize, code) };
        if callback != 0 {
            // SAFETY: tin nhắn không mang con trỏ.
            unsafe { PostMessageW(window_of(id), callback, w, l as LPARAM) };
        }
    }

    fn send_mouse(&self, id: &Id, mouse: Mouse) {
        let shelf = self.shared.shelf();
        let Some(icon) = shelf.find(id) else { return };
        let (callback, version, process) = (icon.callback, icon.version, icon.process);
        drop(shelf);
        if callback == 0 {
            return;
        }
        // SAFETY: tin nhắn không mang con trỏ; cửa sổ đã đóng thì lời gọi chỉ báo lỗi.
        unsafe {
            if mouse != Mouse::Move {
                // Để app được đưa menu hay cửa sổ của nó lên trước.
                AllowSetForegroundWindow(process);
            }
            for (w, l) in mouse_messages(version, id.number, mouse, cursor()) {
                PostMessageW(window_of(id), callback, w, l);
            }
        }
    }

    /// Nhấn chuột trái trên biểu tượng, từ thanh hoặc từ ngăn ẩn.
    pub fn icon_down(&self, window: HWND, id: Id, double: bool) {
        self.hide_hint();
        self.quiet.set(true);
        self.held.set(Some(Held { id, from: cursor(), moving: false }));
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe { SetCapture(window) };
        self.send_mouse(&id, if double { Mouse::LeftDouble } else { Mouse::LeftDown });
    }

    /// Đang giữ chuột trên một biểu tượng: kéo quá vài điểm thì là dời chỗ. Trả về đúng nếu đang giữ.
    pub fn drag_icon(&self) -> bool {
        let Some(mut held) = self.held.get() else { return false };
        let (x, y) = cursor();
        if !held.moving && (x - held.from.0).abs().max((y - held.from.1).abs()) > 6 {
            held.moving = true;
            self.held.set(Some(held));
        }
        if held.moving {
            // SAFETY: con trỏ chuột có sẵn của Windows.
            unsafe { SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL)) };
        }
        true
    }

    pub fn icon_up(&self) {
        let Some(held) = self.held.take() else { return };
        // SAFETY: không nhận con trỏ.
        unsafe { ReleaseCapture() };
        if !held.moving {
            return self.send_mouse(&held.id, Mouse::LeftUp);
        }
        let (x, y) = cursor();
        let target = match self.drawer_place(x, y) {
            Some(i) => Some((false, i)),
            None => self.main_bar().filter(|b| b.area.get().contains(x, y)).and_then(|b| {
                let layout = b.layout.borrow();
                let x = x - b.area.get().left;
                match layout.at(x, 0) {
                    Some(Spot::Drawer) => Some((false, usize::MAX)),
                    _ => layout.tray_place(x).map(|i| (true, i)),
                }
            }),
        };
        if let Some((shown, to)) = target {
            let moved = self.shared.shelf().place(&held.id, shown, to);
            if moved {
                self.save_places();
                self.arrange();
                self.refresh_panel(Spot::Drawer);
            }
        }
    }

    pub fn icon_right(&self, id: Id, up: bool) {
        self.hide_hint();
        self.quiet.set(true);
        self.send_mouse(&id, if up { Mouse::RightUp } else { Mouse::RightDown });
    }

    fn tray_id(&self, i: usize) -> Option<Id> {
        self.shared.shelf().list(true).get(i).map(|i| i.id)
    }

    // ----- Loa, mạng, pin, giờ -----

    /// Ký hiệu, và có nên vẽ rõ không.
    pub fn status_symbol(&self, s: Status) -> (u16, bool) {
        match s {
            Status::Volume => self.sound.borrow().as_ref().map_or((0xE74F, false), |s| (s.symbol(), true)),
            Status::Network => {
                let n = self.network.borrow();
                (n.symbol(), n.internet)
            }
            Status::Battery => self.battery.get().map_or((0xE83F, false), |b| (b.symbol(), true)),
        }
    }

    pub fn nudge_volume(&self, up: bool) {
        let Some(now) = self.sound.borrow().as_ref().map(|s| s.percent) else { return };
        self.set_volume(if up { (now + 2).min(100) } else { now.saturating_sub(2) });
    }

    /// Đọc lại giờ và hẹn đúng lúc sang phút mới.
    fn tick(&self) {
        let t = now();
        // SAFETY: tên rỗng là ngôn ngữ đang chọn; bộ đệm dài đúng như đã báo.
        let time = format(|to, n| unsafe { GetTimeFormatEx(null(), TIME_NOSECONDS, &t, null(), to, n) });
        let new = (time, date(&t, DATE_SHORTDATE));
        let wider = {
            let mut clock = self.clock.borrow_mut();
            let wider = clock.0.len() != new.0.len() || clock.1 != new.1;
            *clock = new;
            wider
        };
        if wider {
            self.arrange()
        } else {
            self.redraw()
        }
        let left = 60_000 - (u32::from(t.wSecond) * 1000 + u32::from(t.wMilliseconds));
        // SAFETY: như trong `ask_scan`.
        unsafe { SetTimer(self.control, CLOCK, left + 30, None) };
    }

    fn read_battery(&self) {
        let new = battery::read();
        let old = self.battery.replace(new);
        // Còn Explorer thì Windows tự cảnh báo.
        if let Some(level) = new.and_then(|now| battery::warning(old, now)).filter(|_| self.is_alone()) {
            let title = if level <= 5 { "Pin sắp hết" } else { "Pin yếu" };
            let text = format!("Còn {level}%. Hãy cắm sạc để không mất việc đang làm.");
            self.notify(Words { from: None, title: title.into(), text });
        }
        self.refresh_panel(Spot::Status(Status::Battery));
        if old.is_some() != new.is_some() {
            self.arrange();
        } else if old != new {
            self.redraw();
        }
    }

    fn read_mail(&self, events: Vec<Event>) {
        let (mut again, mut draw) = (false, false);
        for e in events {
            match e {
                Event::Icon(w, glyph) => {
                    if let Some(g) = glyph.filter(|_| self.tasks.borrow().contains(w)) {
                        draw |= self.icons.borrow_mut().insert(w, g.clone()) != Some(g);
                    }
                }
                Event::PinIcon(key, glyph) => {
                    if let Some(g) = glyph {
                        self.pin_icons.borrow_mut().insert(key, g);
                        draw = true;
                    }
                }
                Event::Tray => {
                    self.shared.seen();
                    self.save_places();
                    again = true;
                }
                Event::Sound(s) => {
                    again |= self.sound.borrow().is_some() != s.is_some();
                    *self.sound.borrow_mut() = s;
                    draw = true;
                    self.refresh_panel(Spot::Status(Status::Volume));
                }
                Event::Network(n) => {
                    *self.network.borrow_mut() = n;
                    draw = true;
                }
                Event::Waves(list) => {
                    *self.waves.borrow_mut() = list;
                    self.refresh_panel(Spot::Status(Status::Network));
                }
                Event::Say(title, text) => self.notify(Words { from: None, title, text }),
                Event::Words(words) => self.notify(words),
                Event::ExplorerBack => {
                    if self.mode == Mode::Replace {
                        _ = stock::hide();
                    }
                    self.rebuild();
                }
            }
        }
        if again {
            self.arrange();
            self.refresh_panel(Spot::Drawer);
        } else if draw {
            self.redraw();
        }
    }

    // ----- Chuột trên thanh -----

    fn hint_text(&self, spot: Spot) -> String {
        match spot {
            Spot::Task(i) => {
                let Some(g) = self.group(i) else { return String::new() };
                match g.windows[..] {
                    [] => self.pins.borrow().get(&g.app).map(|p| p.name.clone()).unwrap_or_default(),
                    [one] => windows::title(one),
                    _ => {
                        let name = self.programs.borrow().get(&g.windows[0]).map(Program::name).unwrap_or_default();
                        format!("{name}: {} cửa sổ", g.windows.len())
                    }
                }
            }
            Spot::More => "Các cửa sổ khác".into(),
            Spot::Drawer => "Biểu tượng ẩn".into(),
            Spot::Tray(i) => self.shared.shelf().list(true).get(i).map(|i| i.tip.clone()).unwrap_or_default(),
            Spot::Status(Status::Network) => self.network.borrow().words(),
            Spot::Status(Status::Volume) => self.sound.borrow().as_ref().map_or(String::new(), |s| {
                format!("{}: {}", s.device(), if s.muted { "đang tắt tiếng".into() } else { format!("{}%", s.percent) })
            }),
            Spot::Status(Status::Battery) => self.battery.get().map(Battery::words).unwrap_or_default(),
            Spot::Clock => long_date(&now()),
            Spot::Desktop => "Hiện màn hình nền".into(),
        }
    }

    fn hint(&self, bar: &Bar) {
        if self.in_menu.get() || self.quiet.get() {
            return;
        }
        let Some(spot) = bar.hot.get().filter(|s| self.panel_spot() != Some(*s)) else { return self.hide_hint() };
        let area = bar.layout.borrow().area(spot).map(|a| bar.on_screen(&a));
        if let Some(a) = area {
            self.show_hint(&self.hint_text(spot), &a, bar.look.borrow().dpi);
        }
    }

    fn hover(&self, bar: &Bar, at: (i32, i32)) {
        if self.drag_icon() {
            return;
        }
        let spot = bar.layout.borrow().at(at.0, at.1);
        if self.held_pin().is_some() && spot != self.pressed.get() && is_left_down() {
            // SAFETY: con trỏ chuột có sẵn của Windows.
            unsafe { SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL)) };
        }
        if let Some(Spot::Tray(i)) = spot
            && let Some(id) = self.tray_id(i)
        {
            self.send_mouse(&id, Mouse::Move);
        }
        if bar.hot.replace(spot) != spot {
            self.quiet.set(false);
            bar.redraw();
            if self.is_hint_shown() {
                self.hint(bar);
            }
            track(bar.window, TME_LEAVE | TME_HOVER);
        }
    }

    fn click(&self, bar: &Bar, spot: Spot) {
        let above = |spot| {
            let a = bar.layout.borrow().area(spot).map_or(bar.area.get(), |a| bar.on_screen(&a));
            (a.left, a.top)
        };
        self.hide_hint();
        if matches!(spot, Spot::Task(_) | Spot::More | Spot::Desktop) {
            self.close_panel();
        }
        match spot {
            Spot::Task(i) => {
                if let Some(g) = self.group(i) {
                    self.act(&g, above(spot));
                }
            }
            Spot::More => {
                let shown = bar.layout.borrow().shown;
                let rest: Vec<Group> = self.tasks.borrow().groups().into_iter().skip(shown).collect();
                self.choose_rest(&rest, above(spot));
            }
            // Không mở bảng của Windows: thanh không nhận chỗ đứng trước nên bảng đó không tự đóng khi bấm vào thanh.
            Spot::Status(Status::Network) => {
                ask(Ask::Look);
                self.toggle_panel(bar, spot);
            }
            Spot::Status(Status::Battery) => {
                *self.power.borrow_mut() = Modes::read();
                self.toggle_panel(bar, spot);
            }
            Spot::Desktop => show_desktop(),
            Spot::Drawer | Spot::Clock | Spot::Status(Status::Volume) => self.toggle_panel(bar, spot),
            Spot::Tray(_) => {}
        }
    }

    /// `None`: để Windows xử lý theo mặc định.
    fn bar_message(&self, bar: &Bar, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let at = (i32::from(l as i16), i32::from((l >> 16) as i16));
        let spot = || bar.layout.borrow().at(at.0, at.1);
        match message {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => bar.paint(self),
            WM_MOUSEMOVE => self.hover(bar, at),
            WM_MOUSEHOVER => self.hint(bar),
            WM_MOUSELEAVE => {
                self.quiet.set(false);
                if bar.hot.take().is_some() {
                    bar.redraw();
                }
                self.hide_hint();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let spot = spot();
                self.pressed.set(spot);
                // Bấm vào thanh không làm bảng đang mở mất chỗ đứng trước, nên phải tự đóng nó.
                if matches!(spot, None | Some(Spot::Tray(_))) {
                    self.close_panel();
                }
                if let Some(id) = spot.and_then(|s| if let Spot::Tray(i) = s { self.tray_id(i) } else { None }) {
                    self.icon_down(bar.window, id, message == WM_LBUTTONDBLCLK);
                }
            }
            WM_LBUTTONUP => {
                let from = self.held_pin();
                let pressed = self.pressed.take();
                if self.held.get().is_some() {
                    self.icon_up();
                } else if let (Some(from), Some(Spot::Task(to))) = (from, spot())
                    && from != to
                {
                    // Kéo nút ghim sang chỗ khác; thả ngoài vùng ghim thì nó đứng cuối vùng đó.
                    let last = self.pins.borrow().keys().len() - 1;
                    let moved = self.pins.borrow_mut().shift(from, to.min(last));
                    if moved {
                        self.pins_changed();
                    }
                } else if let Some(s) = spot().filter(|s| pressed == Some(*s)) {
                    self.click(bar, s);
                }
            }
            WM_MBUTTONUP => match spot() {
                Some(Spot::Task(i)) => {
                    if let Some(g) = self.group(i) {
                        self.open_more(&g);
                    }
                }
                Some(Spot::Status(Status::Volume)) => self.toggle_mute(),
                _ => {}
            },
            WM_RBUTTONDOWN => {
                if let Some(Spot::Tray(i)) = spot()
                    && let Some(id) = self.tray_id(i)
                {
                    self.icon_right(id, false);
                }
            }
            WM_RBUTTONUP => {
                self.hide_hint();
                let point = cursor();
                let above = (point.0, bar.area.get().top);
                match spot() {
                    Some(Spot::Tray(i)) => {
                        if let Some(id) = self.tray_id(i) {
                            self.icon_right(id, true);
                        }
                    }
                    Some(Spot::Task(i)) => {
                        if let Some(g) = self.group(i) {
                            self.task_menu(&g, above);
                        }
                    }
                    _ => self.bar_menu(above),
                }
            }
            WM_MOUSEWHEEL => {
                let (x, y) = cursor();
                let a = bar.area.get();
                if bar.layout.borrow().at(x - a.left, y - a.top) == Some(Spot::Status(Status::Volume)) {
                    self.nudge_volume((w >> 16) as i16 > 0);
                    self.hint(bar);
                }
            }
            APPBAR => match w as u32 {
                ABN_POSCHANGED => {
                    let before = bar.area.get();
                    bar.dock();
                    self.ask_room();
                    if bar.area.get() != before {
                        bar.arrange(self);
                        bar.redraw();
                        self.tell_area();
                        self.tell_places();
                    }
                }
                ABN_FULLSCREENAPP => self.make_way(),
                _ => {}
            },
            _ => return None,
        }
        Some(0)
    }

    fn start_message(&self, bar: &Bar, message: u32) -> Option<LRESULT> {
        match message {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as LRESULT),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => bar.paint_start(),
            WM_LBUTTONDOWN => self.open_start(bar.start),
            WM_RBUTTONUP => self.start_menu((bar.area.get().left, bar.area.get().top)),
            WM_MOUSEMOVE => {
                if !bar.start_hot.replace(true) {
                    self.hide_hint();
                    bar.redraw();
                    track(bar.start, TME_LEAVE);
                }
            }
            WM_MOUSELEAVE => {
                bar.start_hot.set(false);
                bar.redraw();
            }
            _ => return None,
        }
        Some(0)
    }

    fn control_message(&self, message: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match message {
            MAIL => self.read_mail(self.mail.take()),
            WM_TIMER if w == SCAN => {
                // SAFETY: hẹn giờ của chính cửa sổ này.
                unsafe { KillTimer(self.control, SCAN) };
                self.scan();
            }
            WM_TIMER if w == CLOCK => self.tick(),
            WM_TIMER if w == REBUILD => {
                // SAFETY: như trên.
                unsafe { KillTimer(self.control, REBUILD) };
                self.rebuild();
            }
            WM_TIMER if w == ROOM => {
                // SAFETY: như trên.
                unsafe { KillTimer(self.control, ROOM) };
                self.check_room();
            }
            WM_TIMECHANGE => self.tick(),
            WM_DISPLAYCHANGE | WM_DPICHANGED => self.ask_rebuild(),
            WM_SETTINGCHANGE if w == SPI_SETWORKAREA as usize => self.ask_room(),
            WM_SETTINGCHANGE => {
                let other = self.main_bar().is_some_and(|b| b.look.borrow().dark != is_dark());
                if other {
                    follow_dark_mode();
                    self.ask_rebuild();
                }
                self.tick();
            }
            WM_POWERBROADCAST => {
                self.read_battery();
                // Vừa ngủ dậy: màn hình và cửa sổ có thể đã khác.
                if w == PBT_APMRESUMEAUTOMATIC as usize {
                    self.tick();
                    self.ask_scan();
                }
                return Some(1);
            }
            // Đăng xuất hay tắt máy: trả ngay, vì Explorer ghi nhớ trạng thái của nó lúc thoát.
            WM_ENDSESSION if w != 0 => {
                stock::restore();
                log("hết phiên làm việc");
            }
            _ if message == self.shell_message => self.shell(w as u32, l as HWND),
            _ if message == self.quit_message => self.quit(),
            _ if message == self.order_message => self.order(w),
            _ => return None,
        }
        Some(0)
    }

    fn ask_rebuild(&self) {
        // SAFETY: như trong `ask_scan`.
        unsafe { SetTimer(self.control, REBUILD, REBUILD_MS, None) };
    }

    /// Windows vừa cho taskbar hiện lại.
    fn hide_stock(&self) {
        const EACH_MS: u64 = 10_000;
        const MOST: u32 = 40;
        if self.mode != Mode::Replace {
            return;
        }
        // SAFETY: không nhận con trỏ.
        let now = unsafe { GetTickCount64() };
        let (since, count) = self.hides.get();
        let (since, count) = if now - since > EACH_MS { (now, 0) } else { (since, count) };
        self.hides.set((since, count + 1));
        // Giằng co mãi với Explorer thì thà để hai thanh cùng hiện.
        if count < MOST {
            stock::hide_again();
        }
    }
}

/// Chiều cao của thanh ở 96 DPI: bằng taskbar Windows đang dùng.
fn bar_height() -> i32 {
    const USUAL: i32 = 40;
    let Some(bar) = stock::taskbars().into_iter().next() else { return USUAL };
    let area = area_of(bar);
    // SAFETY: handle sai thì trả về 0.
    let dpi = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(bar) } as i32;
    if area.is_empty() || area.width() < area.height() || dpi == 0 {
        return USUAL;
    }
    // Làm tròn lên để nhân lại ra đúng số điểm ảnh.
    let height = (area.height() * 96 + dpi / 2) / dpi;
    if (28..=60).contains(&height) { height } else { USUAL }
}

fn track(window: HWND, flags: u32) {
    let size = size_of::<TRACKMOUSEEVENT>() as u32;
    let mut t = TRACKMOUSEEVENT { cbSize: size, dwFlags: flags, hwndTrack: window, dwHoverTime: HOVER_MS };
    // SAFETY: `t` đã khai đúng cỡ và sống hết lời gọi.
    unsafe { TrackMouseEvent(&mut t) };
}

/// Bấm các phím theo thứ tự rồi nhả ngược lại.
fn press(keys: &[u16]) {
    let key = |vk: u16, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let down = keys.iter().map(|k| key(*k, 0));
    let up = keys.iter().rev().map(|k| key(*k, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = down.chain(up).collect();
    // SAFETY: mảng sống hết lời gọi, cỡ phần tử đúng kiểu.
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

fn is_left_down() -> bool {
    // SAFETY: không nhận con trỏ.
    unsafe { GetKeyState(i32::from(VK_LBUTTON)) < 0 }
}

fn show_desktop() {
    match app() {
        // Không có Explorer thì phím này chỉ về tới người canh; làm thẳng cho chắc.
        Some(a) if a.is_alone() => a.toggle_desktop(),
        _ => press(&[VK_LWIN, VK_D]),
    }
}

/// Không kèm cờ buộc đóng: ứng dụng còn việc chưa lưu thì Windows hỏi.
fn sign_out() {
    let (text, title) = (wide("Đăng xuất khỏi Windows? Các ứng dụng đang mở sẽ được đóng."), wide("QCsearch"));
    let style = MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST;
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe {
        if MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), style) == IDYES {
            ExitWindowsEx(EWX_LOGOFF, SHTDN_REASON_FLAG_PLANNED);
        }
    }
}

unsafe extern "system" fn changed(_: HWINEVENTHOOK, event: u32, w: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != OBJID_WINDOW || child != 0 {
        return;
    }
    let Some(app) = app() else { return };
    // SAFETY: handle sai thì trả về rỗng. Chỉ quan tâm cửa sổ cấp cao nhất.
    if unsafe { GetAncestor(w, GA_PARENT) != GetDesktopWindow() } {
        // Cửa sổ vừa bị hủy không còn cha.
        if app.tasks.borrow().contains(w as Window) {
            app.ask_scan();
        }
        return;
    }
    if event == EVENT_OBJECT_SHOW && ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class_of(w).as_str()) {
        return app.hide_stock();
    }
    if app.tasks.borrow().contains(w as Window) || has_button(&facts(w)) {
        app.ask_scan();
    }
}

unsafe extern "system" fn control_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = app().and_then(|a| a.control_message(message, w, l));
    // SAFETY: chuyển nguyên các tham số Windows đưa.
    done.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn bar_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = app().and_then(|a| a.bar_message(&*a.bar_of(window)?, message, w, l));
    // SAFETY: như trên.
    done.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn start_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = app().and_then(|a| a.start_message(&*a.bar_of(window)?, message));
    // SAFETY: như trên.
    done.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn panel_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = app().and_then(|a| a.panel_message(message, w, l));
    // SAFETY: như trên.
    done.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn note_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: như trên.
    app().and_then(|a| a.note_message(message)).unwrap_or_else(|| unsafe { DefWindowProcW(window, message, w, l) })
}

unsafe extern "system" fn hint_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match (message, app()) {
        (WM_PAINT, Some(a)) => a.paint_hint(),
        (WM_ERASEBKGND, _) => return 1,
        (WM_MOUSEACTIVATE, _) => return MA_NOACTIVATE as LRESULT,
        // SAFETY: như trên.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}
