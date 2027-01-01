//! Nhận biểu tượng của ứng dụng. Ứng dụng tìm cửa sổ tên `Shell_TrayWnd` để gửi biểu tượng; ta đặt một cửa sổ ẩn
//! cùng tên lên trên thanh của Explorer, ghi lại mọi gói, rồi chuyển nguyên gói cho Explorer. Nhờ vậy taskbar của
//! Windows luôn đủ biểu tượng để quay về.
//!
//! Chạy trên luồng riêng: app gửi biểu tượng phải chờ trả lời, không được để việc vẽ thanh làm chậm.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use qc_look::shapes::Area;
use qc_look::window::{all_of_class, exists, is_visible, owner_of, program_of, wide};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{Event, Mail};
use crate::icons::glyph_of;
use crate::note::Words;
use crate::place_files::log;
use crate::shelf::{Owner, Shelf};
use crate::stock;
use crate::tray_message::{APPBAR, Change, ICON, ICON_PLACE, Id, Message, parse, parse_place};

const FAKE_CLASS: &str = "Shell_TrayWnd";
const CONTROL_CLASS: &str = "QCsearch.Thanh.Khay";
/// Xem Explorer đã dựng xong chưa sau khi nó khởi động lại.
const WAIT: usize = 1;
const WAIT_MS: u32 = 250;
const WAIT_TRIES: u32 = 60;
/// Explorer trả lời chậm hơn thế thì app không phải chờ thêm.
const ICON_MS: u32 = 300;
/// Gói AppBar làm Explorer xếp lại mọi cửa sổ nên lâu hơn.
const APPBAR_MS: u32 = 2000;

/// Phần dùng chung giữa luồng này và luồng vẽ.
#[derive(Default)]
pub struct Shared {
    shelf: Mutex<Shelf>,
    /// Chỗ trên màn hình của các biểu tượng đang hiện.
    places: Mutex<Vec<(Id, Area)>>,
    /// Đã báo mà luồng vẽ chưa xem.
    told: AtomicBool,
    fake: AtomicUsize,
}

impl Shared {
    pub fn new(shelf: Shelf) -> Self {
        Self { shelf: Mutex::new(shelf), ..Default::default() }
    }

    pub fn shelf(&self) -> MutexGuard<'_, Shelf> {
        self.shelf.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_places(&self, places: Vec<(Id, Area)>) {
        *self.places.lock().unwrap_or_else(|e| e.into_inner()) = places;
    }

    /// Luồng vẽ sắp xem danh sách mới nhất.
    pub fn seen(&self) {
        self.told.store(false, Ordering::SeqCst);
    }

    /// Có app hỏi khung của `Shell_TrayWnd` để biết đặt bảng của nó ở đâu.
    pub fn set_area(&self, a: &Area) {
        let fake = self.fake.load(Ordering::SeqCst) as HWND;
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: handle sai hoặc rỗng thì hàm chỉ báo lỗi.
        unsafe { SetWindowPos(fake, null_mut(), a.left, a.top, a.width(), a.height(), flags) };
    }
}

struct State {
    shared: Arc<Shared>,
    mail: Arc<Mail>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static FAKE: Cell<HWND> = const { Cell::new(null_mut()) };
    static EXPLORER_BAR: Cell<HWND> = const { Cell::new(null_mut()) };
    static CREATED: Cell<u32> = const { Cell::new(0) };
    /// Còn chờ Explorer mấy lần nữa; `None` là không chờ.
    static WAITING: Cell<Option<u32>> = const { Cell::new(None) };
    /// Explorer đã tự báo là dựng xong.
    static EXPLORER_READY: Cell<bool> = const { Cell::new(false) };
}

pub struct Host {
    control: usize,
    thread: Option<JoinHandle<()>>,
}

impl Host {
    pub fn start(shared: Arc<Shared>, mail: Arc<Mail>) -> Option<Self> {
        let (tell, ready) = channel();
        let thread = std::thread::spawn(move || {
            STATE.set(Some(State { shared, mail }));
            let control = create_control();
            _ = tell.send(control as usize);
            if !control.is_null() {
                serve(control);
            }
        });
        match ready.recv() {
            Ok(control) if control != 0 => Some(Self { control, thread: Some(thread) }),
            _ => None,
        }
    }
}

impl Drop for Host {
    /// Bỏ cửa sổ giả, từ đó mọi gói lại đi thẳng tới Explorer.
    fn drop(&mut self) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostMessageW(self.control as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

fn create(class: &str, proc: WNDPROC, ex: WINDOW_EX_STYLE) -> HWND {
    let class = wide(class);
    // SAFETY: tên lớp kết thúc bằng 0 và sống hết lời gọi; hàm cửa sổ đúng kiểu và sống suốt chương trình.
    unsafe {
        let instance = GetModuleHandleW(null());
        // Lần sau thì lớp đã có, lời gọi chỉ báo lỗi.
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        });
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
    }
}

fn create_control() -> HWND {
    // SAFETY: tên kết thúc bằng 0.
    CREATED.set(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });
    create(CONTROL_CLASS, Some(control_proc), 0)
}

/// Mở tiến trình Explorer đang giữ taskbar, để biết lúc nó tắt.
fn explorer() -> HANDLE {
    let Some(bar) = stock::taskbars().into_iter().next() else { return null_mut() };
    EXPLORER_BAR.set(bar);
    // SAFETY: chỉ xin quyền chờ; lỗi thì trả về rỗng.
    unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, owner_of(bar).1) }
}

fn close(h: HANDLE) {
    if !h.is_null() {
        // SAFETY: handle do `explorer` mở, chỉ đóng một lần.
        unsafe { CloseHandle(h) };
    }
}

fn serve(control: HWND) {
    let mut process = explorer();
    take_over();
    // SAFETY: hàm nhận sự kiện đúng kiểu và sống suốt chương trình; các hook được gỡ trên chính luồng này.
    let hooks = unsafe {
        let hook = |event| {
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            SetWinEventHook(event, event, null_mut(), Some(moved), 0, 0, flags)
        };
        [hook(EVENT_SYSTEM_FOREGROUND), hook(EVENT_OBJECT_REORDER)]
    };
    let mut m = MSG::default();
    'run: loop {
        let count = u32::from(!process.is_null());
        // SAFETY: mảng có đúng `count` handle còn sống.
        let woke = unsafe { MsgWaitForMultipleObjects(count, &process, 0, INFINITE, QS_ALLINPUT) };
        if count == 1 && woke == WAIT_OBJECT_0 {
            log("Explorer vừa tắt");
            close(process);
            process = null_mut();
            // Còn cửa sổ giả thì Explorer mới tưởng đã có taskbar và chỉ lên một nửa.
            give_back();
            WAITING.set(Some(WAIT_TRIES));
            EXPLORER_READY.set(false);
            // SAFETY: hẹn giờ của cửa sổ do luồng này tạo.
            unsafe { SetTimer(control, WAIT, WAIT_MS, None) };
        }
        // SAFETY: `m` là nơi nhận.
        unsafe {
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if m.message == WM_QUIT {
                    break 'run;
                }
                DispatchMessageW(&m);
            }
        }
        if process.is_null() && WAITING.get().is_none() {
            process = explorer();
        }
    }
    give_back();
    close(process);
    for h in hooks {
        // SAFETY: do chính luồng này gắn.
        unsafe { UnhookWinEvent(h) };
    }
}

/// Đặt cửa sổ giả lên trên cùng rồi mời mọi app đăng ký lại biểu tượng.
fn take_over() {
    let fake = create(FAKE_CLASS, Some(fake_proc), WS_EX_TOPMOST);
    FAKE.set(fake);
    STATE.with_borrow(|s| s.as_ref().inspect(|s| s.shared.fake.store(fake as usize, Ordering::SeqCst)).is_some());
    stay_first();
    // SAFETY: tin nhắn không mang con trỏ và không chờ ai.
    unsafe { SendNotifyMessageW(HWND_BROADCAST, CREATED.get(), 0, 0) };
}

fn give_back() {
    STATE.with_borrow(|s| s.as_ref().inspect(|s| s.shared.fake.store(0, Ordering::SeqCst)).is_some());
    let fake = FAKE.replace(null_mut());
    if !fake.is_null() {
        // SAFETY: cửa sổ do chính luồng này tạo.
        unsafe { DestroyWindow(fake) };
    }
    EXPLORER_BAR.set(null_mut());
}

/// App tìm thấy cửa sổ nào trước thì gửi cho cửa sổ đó.
fn stay_first() {
    let fake = FAKE.get();
    if !fake.is_null() && all_of_class(FAKE_CLASS).first() != Some(&fake) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: cửa sổ do chính luồng này tạo.
        unsafe { SetWindowPos(fake, HWND_TOPMOST, 0, 0, 0, 0, flags) };
    }
}

unsafe extern "system" fn moved(_: HWINEVENTHOOK, event: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    // SAFETY: không nhận tham số. Cửa sổ đổi thứ tự thì Windows báo bằng cửa sổ cha là màn hình nền.
    if event == EVENT_SYSTEM_FOREGROUND || window == unsafe { GetDesktopWindow() } {
        stay_first();
    }
}

fn is_explorer_ready() -> bool {
    stock::taskbars().first().is_some_and(|w| is_visible(*w))
}

unsafe extern "system" fn control_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => {
            let left = WAITING.get().unwrap_or(0);
            if left > 0 && !(EXPLORER_READY.get() && is_explorer_ready()) {
                WAITING.set(Some(left - 1));
                return 0;
            }
            // SAFETY: hẹn giờ của chính cửa sổ này.
            unsafe { KillTimer(window, WAIT) };
            WAITING.set(None);
            take_over();
            STATE.with_borrow(|s| s.as_ref().inspect(|s| s.mail.post(Event::ExplorerBack)).is_some());
        }
        // SAFETY: cửa sổ của chính luồng này.
        WM_CLOSE => unsafe { _ = DestroyWindow(window) },
        // SAFETY: không nhận con trỏ.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ if message == CREATED.get() && message != 0 => EXPLORER_READY.set(true),
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

/// Chuyển nguyên tin cho thanh của Explorer. `None` nếu không có Explorer hoặc nó không trả lời kịp.
fn forward(message: u32, w: WPARAM, l: LPARAM, wait: u32) -> Option<LRESULT> {
    let mut bar = EXPLORER_BAR.get();
    if !exists(bar) {
        bar = stock::taskbars().into_iter().next()?;
        EXPLORER_BAR.set(bar);
    }
    let mut out = 0;
    // SAFETY: `l` còn hợp lệ suốt lời gọi này vì người gửi đang chờ; `out` là nơi nhận.
    let ok = unsafe { SendMessageTimeoutW(bar, message, w, l, SMTO_ABORTIFHUNG, wait, &mut out) };
    (ok != 0).then_some(out as LRESULT)
}

/// Mã cửa sổ và mã hình trong gói chỉ có 32 bit.
fn widen(handle: u32) -> HWND {
    handle as i32 as isize as HWND
}

pub fn window_of(id: &Id) -> HWND {
    widen(id.window)
}

/// Ghi lại một gói. Trả về đúng nếu gói đọc được.
fn note(bytes: &[u8]) -> bool {
    let Some(message) = parse(bytes) else { return false };
    // Còn Explorer thì nó hiện bong bóng.
    if stock::taskbars().is_empty()
        && let Message::Add(id, Change { balloon: Some((title, text)), .. })
        | Message::Modify(id, Change { balloon: Some((title, text)), .. }) = &message
    {
        let words = Words { from: Some(*id), title: title.clone(), text: text.clone() };
        STATE.with_borrow(|s| s.as_ref().inspect(|s| s.mail.post(Event::Words(words))).is_some());
    }
    let owner = |window| {
        let window = widen(window);
        exists(window).then(|| {
            let process = owner_of(window).1;
            Owner { process, program: program_of(process).to_lowercase() }
        })
    };
    STATE.with_borrow(|s| {
        let Some(s) = s else { return };
        let changed = s.shared.shelf().apply(message, owner, |icon| glyph_of(widen(icon) as HICON));
        if changed && !s.shared.told.swap(true, Ordering::SeqCst) {
            s.mail.post(Event::Tray);
        }
    });
    true
}

/// App hỏi biểu tượng của nó ở đâu, để đặt bảng của nó cạnh đó.
fn place(bytes: &[u8]) -> Option<LRESULT> {
    let (id, first) = parse_place(bytes)?;
    STATE.with_borrow(|s| {
        let places = s.as_ref()?.shared.places.lock().unwrap_or_else(|e| e.into_inner());
        let a = places.iter().find(|(i, _)| *i == id)?.1;
        let (x, y) = if first { (a.left, a.top) } else { (a.right, a.bottom) };
        Some(((y & 0xFFFF) << 16 | x & 0xFFFF) as LRESULT)
    })
}

unsafe extern "system" fn fake_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_COPYDATA if l != 0 => {
            // SAFETY: Windows đã chép gói vào tiến trình này và giữ nó đến khi hàm này trả về.
            let (kind, bytes) = unsafe {
                let data = &*(l as *const COPYDATASTRUCT);
                let len = if data.lpData.is_null() { 0 } else { data.cbData as usize };
                let start = if len == 0 { std::ptr::dangling() } else { data.lpData.cast::<u8>().cast_const() };
                (data.dwData, std::slice::from_raw_parts(start, len))
            };
            match kind {
                APPBAR => forward(message, w, l, APPBAR_MS).unwrap_or(0),
                ICON => {
                    let known = note(bytes);
                    forward(message, w, l, ICON_MS).unwrap_or(LRESULT::from(known))
                }
                ICON_PLACE => place(bytes).or_else(|| forward(message, w, l, ICON_MS)).unwrap_or(0),
                _ => forward(message, w, l, ICON_MS).unwrap_or(0),
            }
        }
        // Lệnh riêng của Explorer, ví dụ "thu nhỏ tất cả".
        WM_COMMAND | WM_USER..0x8000 => forward(message, w, l, ICON_MS).unwrap_or(0),
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}
