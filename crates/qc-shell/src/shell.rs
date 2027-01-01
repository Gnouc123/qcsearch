//! Làm giao diện của Windows thay Explorer: canh thanh, giữ phím, mở ứng dụng tự chạy, và luôn trả được Explorer.
//!
//! Chỉ làm khi không có Explorer. Đang có Explorer thì không đụng gì.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::Instant;

use qc_bar::app::{CONTROL_CLASS, ORDER, ORDER_DESKTOP, ORDER_START_MENU};
use qc_look::shapes::Area;
use qc_look::window::{all_of_class, area_of, can_be_clicked, monitor_areas, monitor_of, owner_of, wide};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::restart::Restart;
use crate::snap::{Arrow, Place, Step, step};
use crate::{rescue, run_apps};

const CLASS: &str = "QCsearch.NguoiCanh";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Do {
    Rescue,
    Files,
    Run,
    Desktop,
    StartMenu,
    Start,
    Settings,
    Group(usize),
    Snap(Arrow),
}

/// Phím người canh giữ. Explorer đang chạy thì nó giữ phần lớn phím này, nên chỉ đăng ký khi không có Explorer.
fn keys() -> Vec<(HOT_KEY_MODIFIERS, u16, Do)> {
    let win = MOD_WIN;
    let mut list = vec![
        (MOD_CONTROL | MOD_ALT | MOD_SHIFT, VK_E, Do::Rescue),
        (win, VK_E, Do::Files),
        (win, VK_R, Do::Run),
        (win, VK_D, Do::Desktop),
        (win, VK_M, Do::Desktop),
        (win, VK_X, Do::StartMenu),
        (win, VK_I, Do::Settings),
        (MOD_CONTROL, VK_ESCAPE, Do::Start),
        (win, VK_LEFT, Do::Snap(Arrow::Left)),
        (win, VK_RIGHT, Do::Snap(Arrow::Right)),
        (win, VK_UP, Do::Snap(Arrow::Up)),
        (win, VK_DOWN, Do::Snap(Arrow::Down)),
    ];
    list.extend((1..=9).map(|n| (win, VK_0 + n, Do::Group(usize::from(n)))));
    list
}

thread_local! {
    static KEYS: RefCell<Vec<Do>> = const { RefCell::new(Vec::new()) };
    /// Khung trước khi dính mép, để trả về.
    static FREE: RefCell<HashMap<usize, Area>> = RefCell::new(HashMap::new());
    static WANTS_RESCUE: Cell<bool> = const { Cell::new(false) };
}

fn open(what: &str, arguments: &str) {
    let (what, arguments) = (wide(what), wide(arguments));
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { ShellExecuteW(null_mut(), null(), what.as_ptr(), arguments.as_ptr(), null(), SW_SHOWNORMAL) };
}

/// Nhờ thanh làm.
fn order(what: usize) {
    if let Some(bar) = all_of_class(CONTROL_CLASS).into_iter().next() {
        // SAFETY: tin nhắn không mang con trỏ. Người canh vừa nhận phím nên trao được quyền đứng trước.
        unsafe {
            AllowSetForegroundWindow(owner_of(bar).1);
            PostMessageW(bar, RegisterWindowMessageW(wide(ORDER).as_ptr()), what, 0);
        }
    }
}

// ----- Dính mép -----

/// Khung nhìn thấy, không kể viền trong suốt Windows 10 thêm quanh cửa sổ.
fn frame(w: HWND) -> Area {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận, cỡ đúng như đã khai.
    let code = unsafe {
        let size = size_of::<RECT>() as u32;
        DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size)
    };
    if code == 0 { Area::new(r.left, r.top, r.right, r.bottom) } else { area_of(w) }
}

fn has_edges(w: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    let style = unsafe { GetWindowLongPtrW(w, GWL_STYLE) } as u32;
    can_be_clicked(w) && style & WS_THICKFRAME != 0 && style & WS_CHILD == 0
}

fn put(w: HWND, place: Place) {
    // SAFETY: các hàm chỉ nhận handle và số; không chờ ứng dụng trả lời.
    unsafe {
        if place == Place::Whole {
            ShowWindowAsync(w, SW_MAXIMIZE);
            return;
        }
        if IsZoomed(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        let (outer, inner) = (area_of(w), frame(w));
        if Place::of(&inner, &monitor_areas(monitor_of(w)).1).is_none() {
            FREE.with_borrow_mut(|f| {
                f.retain(|w, _| IsWindow(*w as HWND) != 0);
                f.insert(w as usize, outer);
            });
        }
        let a = place.area(&monitor_areas(monitor_of(w)).1);
        let (left, top) = (a.left - (inner.left - outer.left), a.top - (inner.top - outer.top));
        let (right, bottom) = (a.right + outer.right - inner.right, a.bottom + outer.bottom - inner.bottom);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        SetWindowPos(w, null_mut(), left, top, right - left, bottom - top, flags);
    }
}

fn snap(arrow: Arrow) {
    // SAFETY: không nhận con trỏ.
    let w = unsafe { GetForegroundWindow() };
    if !has_edges(w) {
        return;
    }
    // SAFETY: như trên.
    let whole = unsafe { IsZoomed(w) } != 0;
    let now = if whole { Some(Place::Whole) } else { Place::of(&frame(w), &monitor_areas(monitor_of(w)).1) };
    match step(now, arrow) {
        Step::To(place) => put(w, place),
        // SAFETY: như trong `put`.
        Step::Minimize => unsafe { _ = ShowWindowAsync(w, SW_MINIMIZE) },
        // SAFETY: như trên.
        Step::Free => unsafe {
            if whole {
                ShowWindowAsync(w, SW_RESTORE);
            } else if let Some(a) = FREE.with_borrow_mut(|f| f.remove(&(w as usize))) {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                SetWindowPos(w, null_mut(), a.left, a.top, a.width(), a.height(), flags);
            }
        },
    }
}

/// Vừa kéo xong một cửa sổ. Windows đã tự làm cho nó dính rồi thì khung đã đúng chỗ, không làm gì thêm.
unsafe extern "system" fn dropped(_: HWINEVENTHOOK, _: u32, w: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut p = POINT::default();
    // SAFETY: `p` là nơi nhận.
    let whole = unsafe {
        GetCursorPos(&mut p);
        IsZoomed(w) != 0
    };
    let (screen, work) = monitor_areas(monitor_of(w));
    if let Some(place) = Place::dropped((p.x, p.y), &screen)
        && has_edges(w)
        && !whole
        && Place::of(&frame(w), &work) != Some(place)
    {
        put(w, place);
    }
}

// ----- Phím -----

fn act(what: Do) {
    match what {
        Do::Rescue => WANTS_RESCUE.set(true),
        Do::Files => open("shell:MyComputerFolder", ""),
        // Hộp Chạy có sẵn của Windows, mở được mà không cần Explorer.
        Do::Run => open("rundll32.exe", "shell32.dll,#61"),
        Do::Desktop => order(ORDER_DESKTOP),
        Do::StartMenu => order(ORDER_START_MENU),
        Do::Start => order(0),
        Do::Settings => open("ms-settings:", ""),
        Do::Group(n) => order(n),
        Do::Snap(arrow) => snap(arrow),
    }
}

unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_HOTKEY {
        if let Some(what) = KEYS.with_borrow(|k| k.get(w).copied()) {
            act(what);
        }
        return 0;
    }
    // SAFETY: chuyển nguyên các tham số Windows đưa.
    unsafe { DefWindowProcW(window, message, w, l) }
}

/// Trả về số phím không giữ được vì chương trình khác đang giữ.
fn listen() -> usize {
    let (class, keys) = (wide(CLASS), keys());
    KEYS.set(keys.iter().map(|k| k.2).collect());
    // SAFETY: tên lớp kết thúc bằng 0; hàm cửa sổ và hàm nhận sự kiện đúng kiểu, sống suốt chương trình.
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
        let (class, none) = (class.as_ptr(), null_mut());
        let window = CreateWindowExW(0, class, null(), 0, 0, 0, 0, 0, HWND_MESSAGE, none, instance, null());
        let event = EVENT_SYSTEM_MOVESIZEEND;
        SetWinEventHook(event, event, none, Some(dropped), 0, 0, WINEVENT_OUTOFCONTEXT);
        let hold = |(i, (mods, key, _)): (usize, &(HOT_KEY_MODIFIERS, u16, Do))| {
            RegisterHotKey(window, i as i32, mods | MOD_NOREPEAT, u32::from(*key)) == 0
        };
        keys.iter().enumerate().filter(|k| hold(*k)).count()
    }
}

// ----- Dựng môi trường -----

fn prepare() {
    // SAFETY: cấu trúc khai đúng cỡ và sống hết lời gọi; các chuỗi kết thúc bằng 0; handle được đóng một lần.
    unsafe {
        // Cửa sổ thu nhỏ phải biến mất, không thành thanh tiêu đề nhỏ ở góc màn hình.
        let size = size_of::<MINIMIZEDMETRICS>() as u32;
        let mut m = MINIMIZEDMETRICS { cbSize: size, ..Default::default() };
        SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, size, (&raw mut m).cast(), 0);
        m.iArrange |= ARW_HIDE;
        SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, size, (&raw mut m).cast(), 0);

        // Đặt lại đúng hình nền đang chọn, để Windows vẽ nó.
        let mut path = [0u16; 1024];
        if SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, path.as_mut_ptr().cast(), 0) != 0 {
            SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, path.as_mut_ptr().cast(), 0);
        }

        // Màn hình chào chờ hai tín hiệu này. Microsoft không có tài liệu; không có thì thôi.
        for name in ["msgina: ShellReadyEvent", "ShellDesktopSwitchEvent"] {
            let event: HANDLE = OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr());
            if !event.is_null() {
                SetEvent(event);
                CloseHandle(event);
            }
        }
    }
}

fn say(text: &str) {
    let (text, title) = (wide(text), wide("QCsearch"));
    // SAFETY: hai chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONWARNING | MB_SETFOREGROUND) };
}

/// Trả Explorer rồi đứng yên. Không thoát: Shell Launcher sẽ mở lại người canh nếu nó thoát.
fn give_back(why: Option<&str>) -> ! {
    rescue::forget_shell();
    let opened = rescue::open_explorer();
    match (opened, why) {
        (Err(e), _) => say(&format!("Không mở được Explorer: {e}\n\nNhấn Ctrl+Shift+Esc để mở Quản lý tác vụ.")),
        (Ok(()), Some(why)) => say(why),
        _ => {}
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

fn start_bar() -> Option<Child> {
    let bar = std::env::current_exe().ok()?.with_file_name("qcbar.exe");
    Command::new(bar).arg("--thay").spawn().ok()
}

/// Windows không tự mở ứng dụng khi giao diện được đổi bằng giá trị `Shell` của riêng tài khoản; Shell Launcher thì có.
fn must_open_apps() -> bool {
    rescue::is_account_shell()
}

/// `Some` nếu không có giao diện nào đang chạy, và chỉ trả về khi lỗi.
pub fn run() {
    // SAFETY: các hàm không nhận con trỏ.
    let (taken, safe_mode) = unsafe { (!GetShellWindow().is_null(), GetSystemMetrics(SM_CLEANBOOT) != 0) };
    if taken {
        return;
    }
    if safe_mode || rescue::is_ordered() {
        give_back(None);
    }
    prepare();
    let missing = listen();
    qc_bar::log(&format!("người canh làm giao diện, {missing} phím không giữ được"));
    let mut bar = start_bar();
    if must_open_apps() {
        std::thread::spawn(|| {
            let (good, bad) = run_apps::run();
            qc_bar::log(&format!("mở {good} ứng dụng tự chạy, {bad} không mở được"));
        });
    }
    let mut restart = Restart::default();
    let mut m = MSG::default();
    loop {
        let handle = bar.as_ref().map_or(null_mut(), |b| b.as_raw_handle());
        let count = u32::from(!handle.is_null());
        let wait = if count == 0 { 500 } else { INFINITE };
        // SAFETY: mảng có đúng `count` handle còn sống; `m` là nơi nhận.
        let woke = unsafe {
            let woke = MsgWaitForMultipleObjects(count, &handle, 0, wait, QS_ALLINPUT);
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            woke
        };
        if WANTS_RESCUE.get() {
            qc_bar::app::stop_running();
            give_back(None);
        }
        if count == 0 || woke == WAIT_OBJECT_0 {
            // SAFETY: không nhận con trỏ.
            if unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 {
                return;
            }
            // Không có Explorer thì thanh luôn phải có, kể cả khi nó tự thoát êm.
            if !restart.failed(Instant::now()) {
                give_back(Some("Thanh QCsearch bị lỗi nên đã trả lại giao diện của Windows."));
            }
            bar = start_bar();
        }
    }
}
