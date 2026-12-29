//! Bắt cú bấm nút Start, trên một luồng riêng. Không nạp gì vào Explorer, không giữ phím nào.
//!
//! - Cách 1: cửa sổ gần như trong suốt nằm đúng trên nút.
//! - Cách 2: nghe chuột cả máy, giữ lại cú bấm trúng nút.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::null_mut;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, WHITE_BRUSH};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_LWIN, VK_X};
use windows_sys::Win32::UI::Shell::{ABM_NEW, ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::area::{Area, is_full_screen, is_reachable};
use crate::report::Way;
use crate::sys::*;

/// Gửi tới cửa sổ chính khi bắt được một cú bấm. `wparam` là nút Start vừa bấm.
pub const CLICKED: u32 = WM_APP + 1;
pub const COVER_CLASS: &str = "ThuNutStart.O";
const CONTROL_CLASS: &str = "ThuNutStart.DieuKhien";

const REFRESH: u32 = WM_APP + 2;
const SET_WAY: u32 = WM_APP + 3;
const APPBAR: u32 = WM_APP + 4;
/// Xem lại một lần sau khi có thay đổi, vì Windows báo trước khi taskbar đổi xong. Không lặp.
const CHECK_AGAIN: usize = 1;
const CHECK_AGAIN_MS: u32 = 300;

/// Độ đậm nhỏ nhất còn nhận chuột: 0 thì chuột lọt qua.
const INVISIBLE: u8 = 1;
/// Lúc chuột ở trên nút, để nút sáng lên như của Windows.
const HOVER: u8 = 26;

struct Cover {
    button: HWND,
    window: HWND,
    /// Lần trước đang hiện hay ẩn, và vì sao. Chỉ để ghi nhật ký khi đổi.
    state: String,
}

struct State {
    way: Way,
    covers: Vec<Cover>,
    /// Hook sự kiện của các luồng có taskbar.
    hooks: Vec<(u32, [HWINEVENTHOOK; 2])>,
    log: Sender<String>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static CONTROL: Cell<HWND> = const { Cell::new(null_mut()) };
    static PANEL: Cell<HWND> = const { Cell::new(null_mut()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static MOUSE_HOOK: Cell<HHOOK> = const { Cell::new(null_mut()) };
    /// Nút và khung của nó, cho hàm nghe chuột.
    static BUTTONS: RefCell<Vec<(HWND, Area)>> = const { RefCell::new(Vec::new()) };
    /// Đã giấu lần nhấn thì phải giấu cả lần nhả.
    static HOLDING: Cell<bool> = const { Cell::new(false) };
}

pub struct Catcher {
    control: usize,
    thread: Option<JoinHandle<()>>,
    pub log: Receiver<String>,
}

impl Catcher {
    /// `panel` nhận tin `CLICKED`.
    pub(crate) fn start(panel: HWND, way: Way) -> io::Result<Self> {
        let panel = panel as usize;
        let (tell, ready) = channel();
        let (send, log) = channel();
        let thread = std::thread::spawn(move || {
            PANEL.set(panel as HWND);
            STATE.set(Some(State { way, covers: Vec::new(), hooks: Vec::new(), log: send }));
            let control = create_control();
            _ = tell.send(if control.is_null() { Err(io::Error::last_os_error()) } else { Ok(control as usize) });
            if !control.is_null() {
                listen(control);
            }
        });
        let control = ready.recv().map_err(|_| io::Error::other("luồng bắt nút Start không chạy"))??;
        Ok(Self { control, thread: Some(thread), log })
    }

    pub fn use_way(&self, way: Way) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.control as HWND, SET_WAY, way as usize, 0) };
    }
}

impl Drop for Catcher {
    /// Trả nút Start về cho Windows trước khi chương trình tắt.
    fn drop(&mut self) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.control as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

fn log(text: String) {
    STATE.with_borrow(|s| {
        if let Some(s) = s {
            _ = s.log.send(text);
        }
    });
}

fn create_control() -> HWND {
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi; hàm cửa sổ đúng kiểu và sống suốt chương trình.
    unsafe {
        let instance = GetModuleHandleW(null_mut());
        let (control, cover, name) = (wide(CONTROL_CLASS), wide(COVER_CLASS), wide("TaskbarCreated"));
        let brush = GetStockObject(if taskbar_is_light() { BLACK_BRUSH } else { WHITE_BRUSH });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hInstance: instance,
            lpszClassName: control.as_ptr(),
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(cover_proc),
            hInstance: instance,
            lpszClassName: cover.as_ptr(),
            hbrBackground: brush,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        TASKBAR_CREATED.set(RegisterWindowMessageW(name.as_ptr()));
        // Cửa sổ thường nhưng không hiện: cửa sổ chỉ nhận tin (HWND_MESSAGE) không nghe được "TaskbarCreated".
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            control.as_ptr(),
            null_mut(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        CONTROL.set(window);
        window
    }
}

fn listen(control: HWND) {
    // SAFETY: hàm nhận sự kiện đúng kiểu và sống suốt chương trình; mọi hook được gỡ trên chính luồng này.
    unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let front =
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(changed), 0, 0, flags);
        register_appbar(control);
        apply_way();
        refresh();
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
        UnhookWinEvent(front);
        stop_mouse();
        for (_, hooks) in STATE.take().into_iter().flat_map(|s| s.hooks) {
            _ = hooks.map(|h| UnhookWinEvent(h));
        }
        // Luồng kết thúc thì Windows xóa mọi ô đè do nó tạo.
    }
}

/// Đăng ký như một thanh ở mép màn hình nhưng không xin chỗ: chỉ để Windows báo khi có chương trình toàn màn hình.
fn register_appbar(control: HWND) {
    let mut data = appbar(control);
    // SAFETY: `data` đã khai đúng cỡ và sống hết lời gọi.
    if unsafe { SHAppBarMessage(ABM_NEW, &mut data) } == 0 {
        log("Không đăng ký được nhận tin toàn màn hình".into());
    }
}

fn appbar(control: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: control, uCallbackMessage: APPBAR, ..Default::default() }
}

fn stop_mouse() {
    let hook = MOUSE_HOOK.replace(null_mut());
    if !hook.is_null() {
        // SAFETY: hook do chính luồng này gắn.
        unsafe { UnhookWindowsHookEx(hook) };
    }
    HOLDING.set(false);
}

fn apply_way() {
    let way = STATE.with_borrow(|s| s.as_ref().map(|s| s.way));
    if way == Some(Way::Mouse) {
        if MOUSE_HOOK.get().is_null() {
            // SAFETY: `mouse` đúng kiểu và sống suốt chương trình.
            let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null_mut()), 0) };
            if hook.is_null() {
                log(format!("Không nghe được chuột: {}", io::Error::last_os_error()));
            }
            MOUSE_HOOK.set(hook);
        }
        // Tạo lại khi quay về cách 1.
        let covers = STATE.with_borrow_mut(|s| s.as_mut().map(|s| std::mem::take(&mut s.covers)));
        for c in covers.into_iter().flatten() {
            // SAFETY: ô do chính luồng này tạo.
            unsafe { DestroyWindow(c.window) };
        }
    } else {
        stop_mouse();
    }
    log(format!("Dùng {}", way.map_or("?", Way::name)));
}

/// Hẹn xem lại, gộp nhiều thay đổi thành một lần.
fn ask_refresh() {
    if !PENDING.replace(true) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(CONTROL.get(), REFRESH, 0, 0) };
    }
}

unsafe extern "system" fn changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let matters = event == EVENT_SYSTEM_FOREGROUND
        || object == OBJID_WINDOW && {
            // SAFETY: không nhận tham số. Taskbar đổi thứ tự thì Windows báo bằng cửa sổ cha là màn hình nền.
            let desktop = unsafe { GetDesktopWindow() };
            window == desktop
                || BUTTONS.with_borrow(|b| b.iter().any(|(b, _)| *b == window || taskbar_of(*b) == window))
        };
    if matters {
        ask_refresh();
    }
}

/// Tìm lại các nút Start và đặt mọi thứ đúng chỗ.
fn refresh() {
    let buttons = start_buttons();
    watch_taskbars(&buttons);
    BUTTONS.set(buttons.iter().map(|b| (*b, area_of(*b))).collect());
    // Lấy các ô ra khỏi `STATE` trong lúc gọi Windows, vì các lời gọi đó có thể gọi ngược lại luồng này.
    let taken = STATE.with_borrow_mut(|s| s.as_mut().map(|s| (s.way, std::mem::take(&mut s.covers))));
    let Some((way, old)) = taken else { return };
    if way == Way::Mouse {
        return;
    }
    let (mut covers, gone): (Vec<_>, Vec<_>) = old.into_iter().partition(|c| buttons.contains(&c.button));
    for c in gone {
        // SAFETY: ô do chính luồng này tạo.
        unsafe { DestroyWindow(c.window) };
        log("Nút Start cũ không còn, bỏ ô đè".into());
    }
    for b in buttons {
        if covers.iter().all(|c| c.button != b) {
            covers.push(Cover { button: b, window: create_cover(), state: String::new() });
        }
    }
    if covers.is_empty() {
        log("Không tìm thấy nút Start".into());
    }
    for c in &mut covers {
        let state = place(c);
        if state != c.state {
            log(format!("Ô đè: {state}"));
            c.state = state;
        }
    }
    STATE.with_borrow_mut(|s| {
        if let Some(s) = s {
            s.covers = covers;
        }
    });
}

/// Nghe taskbar đổi chỗ, đổi cỡ, ẩn hiện, đổi thứ tự. Explorer khởi động lại thì luồng cũ mất, phải nghe luồng mới.
fn watch_taskbars(buttons: &[HWND]) {
    let mut owners: Vec<_> = buttons.iter().map(|b| owner_of(*b)).filter(|(thread, _)| *thread != 0).collect();
    owners.sort_unstable();
    owners.dedup();
    STATE.with_borrow_mut(|s| {
        let Some(s) = s else { return };
        s.hooks.retain(|(thread, hooks)| {
            let keep = owners.iter().any(|(t, _)| t == thread);
            if !keep {
                // SAFETY: hook do chính luồng này gắn.
                _ = hooks.map(|h| unsafe { UnhookWinEvent(h) });
            }
            keep
        });
        for (thread, process) in owners {
            if s.hooks.iter().any(|(t, _)| *t == thread) {
                continue;
            }
            let hook = |from, to| {
                let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                let set = |process, thread| {
                    // SAFETY: `changed` đúng kiểu và sống suốt chương trình.
                    unsafe { SetWinEventHook(from, to, null_mut(), Some(changed), process, thread, flags) }
                };
                let hook = set(process, thread);
                if !hook.is_null() {
                    return hook;
                }
                // Wine không nhận kiểu nghe riêng một luồng. Trên Windows thật mà rơi vào đây thì tốn máy hơn,
                // nên phải ghi lại.
                _ = s.log.send("Phải nghe sự kiện của cả máy".into());
                set(0, 0)
            };
            let hooks = [
                hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
                hook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            ];
            if hooks.iter().any(|h| h.is_null()) {
                _ = s.log.send(format!("Không theo dõi được taskbar: {}", io::Error::last_os_error()));
            }
            s.hooks.push((thread, hooks));
        }
    });
}

fn create_cover() -> HWND {
    let class = wide(COVER_CLASS);
    // SAFETY: tên lớp kết thúc bằng 0. Không khai cửa sổ cha hay chủ: nối với cửa sổ của tiến trình khác sẽ nối
    // luôn hàng đợi phím chuột, file thử treo là taskbar treo theo.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            null_mut(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null_mut()),
            null_mut(),
        );
        set_opacity(window, INVISIBLE);
        window
    }
}

/// Đặt ô đúng trên nút, hoặc ẩn đi. Trả về trạng thái để ghi nhật ký.
fn place(c: &Cover) -> String {
    let button = area_of(c.button);
    let taskbar = taskbar_of(c.button);
    let monitor = monitor_of(taskbar);
    let reason = if !is_visible(c.button) || !is_visible(taskbar) {
        Some("nút không hiện".to_owned())
    } else if !is_reachable(&button, &monitor) {
        Some("taskbar đang ẩn".to_owned())
    } else {
        full_screen_over(taskbar, &monitor).map(|class| format!("toàn màn hình ({class})"))
    };
    // SAFETY: ô do chính luồng này tạo; handle sai thì hàm chỉ báo lỗi.
    unsafe {
        if let Some(reason) = reason {
            ShowWindow(c.window, SW_HIDE);
            return format!("ẩn, {reason}");
        }
        if area_of(c.window) != button || !is_visible(c.window) || !is_above(c.window, taskbar) {
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(c.window, HWND_TOPMOST, button.left, button.top, button.width(), button.height(), flags);
            if !is_above(c.window, taskbar) {
                return format!("KHÔNG lên trên được taskbar, khung {button:?}");
            }
        }
    }
    format!("hiện, khung {button:?}")
}

/// Các cửa sổ nằm trên `window`, từ gần đến xa.
fn above(window: HWND) -> impl Iterator<Item = HWND> {
    // SAFETY: handle sai thì trả về rỗng.
    let up = |w: &HWND| Some(unsafe { GetWindow(*w, GW_HWNDPREV) }).filter(|w| !w.is_null());
    // Thứ tự có thể đổi giữa chừng; giới hạn để không bao giờ lặp mãi.
    std::iter::successors(up(&window), up).take(2000)
}

fn is_above(cover: HWND, taskbar: HWND) -> bool {
    above(taskbar).any(|w| w == cover)
}

/// Lớp của cửa sổ đang che cả màn hình có taskbar này. Xem cả cửa sổ đang dùng lẫn các cửa sổ nằm trên taskbar,
/// vì video ở màn hình này vẫn che taskbar khi người dùng đã sang màn hình kia.
fn full_screen_over(taskbar: HWND, monitor: &Area) -> Option<String> {
    // SAFETY: không nhận tham số.
    let (front, me) = unsafe { (GetForegroundWindow(), GetCurrentProcessId()) };
    std::iter::once(front).chain(above(taskbar)).filter(|w| !w.is_null()).find_map(|w| {
        // Hỏi khung trước vì rẻ nhất và loại gần hết.
        if !area_of(w).covers(monitor) || owner_of(w).1 == me || !can_be_clicked(w) {
            return None;
        }
        let class = class_of(w);
        is_full_screen(&area_of(w), monitor, is_maximized_with_title(w), &class).then_some(class)
    })
}

fn set_opacity(window: HWND, opacity: u8) {
    const LWA_ALPHA: u32 = 2;
    // SAFETY: handle sai thì hàm chỉ báo lỗi.
    unsafe { SetLayeredWindowAttributes(window, 0 as COLORREF, opacity, LWA_ALPHA) };
}

unsafe extern "system" fn control_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        REFRESH => {
            PENDING.set(false);
            refresh();
            // SAFETY: hẹn giờ của chính cửa sổ này; đặt lại thì thay lần hẹn cũ.
            unsafe { SetTimer(window, CHECK_AGAIN, CHECK_AGAIN_MS, None) };
        }
        WM_TIMER => {
            // SAFETY: như trên.
            unsafe { KillTimer(window, wparam) };
            refresh();
        }
        SET_WAY => {
            let way = if wparam == Way::Mouse as usize { Way::Mouse } else { Way::Cover };
            STATE.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.way = way;
                }
            });
            apply_way();
            ask_refresh();
        }
        APPBAR => {
            if wparam == ABN_FULLSCREENAPP as usize {
                log(format!("Windows báo toàn màn hình: {}", if lparam != 0 { "mở" } else { "đóng" }));
            }
            ask_refresh();
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => ask_refresh(),
        WM_DESTROY => {
            let mut data = appbar(window);
            // SAFETY: `data` đã khai đúng cỡ và sống hết lời gọi.
            unsafe {
                SHAppBarMessage(ABM_REMOVE, &mut data);
                PostQuitMessage(0);
            }
        }
        _ if message == TASKBAR_CREATED.get() && message != 0 => {
            log("Explorer vừa khởi động lại".into());
            register_appbar(window);
            ask_refresh();
        }
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// Nút Start nằm dưới ô này.
fn button_under(cover: HWND) -> Option<HWND> {
    STATE.with_borrow(|s| s.as_ref()?.covers.iter().find(|c| c.window == cover).map(|c| c.button))
}

unsafe extern "system" fn cover_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        // Không nhận tiêu điểm, để menu đang mở không tự ẩn trước khi cú bấm tới nơi.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => match button_under(window).filter(|b| exists(*b)) {
            // SAFETY: tin nhắn chỉ mang handle.
            Some(button) => unsafe {
                PostMessageW(PANEL.get(), CLICKED, button as usize, 0);
            },
            None => ask_refresh(),
        },
        WM_RBUTTONUP => {
            let sent = press(&[VK_LWIN, VK_X]);
            log(format!("Chuột phải: gửi Win+X {}", if sent { "xong" } else { "không được" }));
        }
        WM_MOUSEMOVE => {
            set_opacity(window, HOVER);
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: window,
                dwHoverTime: 0,
            };
            // SAFETY: `track` đã khai đúng cỡ và sống hết lời gọi.
            unsafe { TrackMouseEvent(&mut track) };
        }
        WM_MOUSELEAVE => set_opacity(window, INVISIBLE),
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

/// Nút Start ở điểm này, nếu không có gì che nó.
fn button_at(at: POINT) -> Option<HWND> {
    let button = BUTTONS.with_borrow(|b| b.iter().find(|(_, area)| area.contains(at.x, at.y)).map(|(b, _)| *b))?;
    // SAFETY: các hàm chỉ nhận giá trị; handle sai thì trả về rỗng.
    let hit = unsafe {
        let w = WindowFromPoint(at);
        w == button || IsChild(button, w) != 0
    };
    hit.then_some(button)
}

/// Mọi lần di chuột của cả máy đi qua đây, nên trả về ngay với tin khác nút trái.
unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        if wparam == WM_LBUTTONDOWN as usize {
            // SAFETY: với `HC_ACTION`, Windows đưa con trỏ tới `MSLLHOOKSTRUCT` sống hết lời gọi.
            let at = unsafe { (*(lparam as *const MSLLHOOKSTRUCT)).pt };
            if let Some(button) = button_at(at) {
                // SAFETY: tin nhắn chỉ mang handle.
                unsafe { PostMessageW(PANEL.get(), CLICKED, button as usize, 0) };
                HOLDING.set(true);
                return 1;
            }
        } else if wparam == WM_LBUTTONUP as usize && HOLDING.replace(false) {
            return 1;
        }
    }
    // SAFETY: chuyển nguyên các tham số Windows đưa.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}
