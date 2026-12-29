//! Win+Space, Win+S và phím Win bấm riêng. Windows giữ các phím này nên `RegisterHotKey` không dùng được;
//! phải nghe bàn phím trước Windows. Với các phím còn lại chỉ biết là "có phím khác được bấm",
//! không ghi lại hay chuyển đi phím nào.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RWIN, VK_S, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PostMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use crate::chord::{Alone, Chord, Verdict};
use crate::hotkey::HOTKEY_ID;
use crate::start_button;

/// Mã phím không gắn với chức năng nào.
const NOTHING: u16 = 0xE8;

/// Cửa sổ nhận tin, giữ dạng số để dùng được từ luồng nghe phím.
static WINDOW: AtomicUsize = AtomicUsize::new(0);
static LISTENER: Mutex<Option<(u32, JoinHandle<()>, Watch)>> = Mutex::new(None);

/// Các phím cần nghe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Watch {
    pub space: bool,
    pub s: bool,
    /// Phím Win bấm riêng.
    pub win: bool,
}

thread_local! {
    static WATCH: Cell<Watch> = Cell::default();
    static SPACE: RefCell<Chord> = RefCell::default();
    static S: RefCell<Chord> = RefCell::default();
    static ALONE: RefCell<Alone> = RefCell::default();
}

fn key(vk: u16, flags: u32) -> INPUT {
    let ki = KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

fn tap(flags: u32) -> INPUT {
    key(NOTHING, flags)
}

fn win_up(vk: u16) -> INPUT {
    key(vk, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)
}

/// Đúng nếu Windows nhận đủ mọi phím.
fn send(inputs: &[INPUT]) -> bool {
    // SAFETY: mảng sống hết lời gọi, cỡ phần tử đúng kiểu.
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Bấm nhả một phím vô nghĩa. Có hai tác dụng: Windows không coi là "chỉ bấm Win" nên không mở menu Start,
/// và chương trình vừa gửi phím thì được phép đưa cửa sổ của mình lên trước.
pub fn tap_nothing() {
    send(&[tap(0), tap(KEYEVENTF_KEYUP)]);
}

/// Nghe trên luồng riêng, để cửa sổ có bận cũng không làm chậm bàn phím của cả máy.
pub fn start(window: HWND, watch: Watch) -> io::Result<()> {
    stop();
    WINDOW.store(window as usize, Ordering::Relaxed);
    let (tell, ready) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        WATCH.set(watch);
        // SAFETY: `keyboard` có đúng kiểu và sống suốt chương trình; hook được gỡ trên chính luồng này.
        unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), GetModuleHandleW(null()), 0);
            if hook.is_null() {
                _ = tell.send(Err(io::Error::last_os_error()));
                return;
            }
            _ = tell.send(Ok(GetCurrentThreadId()));
            let mut m = MSG::default();
            // Hook chỉ được gọi trong lúc luồng này chờ tin nhắn.
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        }
    });
    let id = ready.recv().map_err(|_| io::Error::other("luồng nghe phím không chạy"))??;
    *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, thread, watch));
    Ok(())
}

/// Gắn lại nếu đang nghe. Windows âm thầm bỏ hook khi máy ngủ dậy hoặc bận quá lâu, không báo gì.
pub fn restart() {
    let watch = LISTENER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(.., watch)| *watch);
    if let Some(watch) = watch {
        _ = start(WINDOW.load(Ordering::Relaxed) as HWND, watch);
    }
}

pub fn stop() {
    if let Some((id, thread, _)) = LISTENER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        // SAFETY: tin nhắn không mang con trỏ. Luồng đã gọi hàm của user32 nên có hàng đợi.
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
        _ = thread.join();
    }
}

fn is_down(key: u16) -> bool {
    // SAFETY: không nhận con trỏ.
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

fn modifier_is_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(is_down)
}

fn only_win_is_down() -> bool {
    (is_down(VK_LWIN) || is_down(VK_RWIN)) && !modifier_is_down()
}

/// Trạng thái ba nút chuột: số âm là đang giữ, khác 0 là đang giữ hoặc đã bấm từ lần hỏi trước.
/// Để Win kèm bấm chuột không bị coi là bấm Win một mình.
fn mouse() -> [i16; 3] {
    // SAFETY: không nhận con trỏ.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].map(|b| unsafe { GetAsyncKeyState(i32::from(b)) })
}

fn open_window() {
    // SAFETY: tin nhắn không mang con trỏ; cửa sổ đã đóng thì lời gọi chỉ báo lỗi.
    unsafe { PostMessageW(WINDOW.load(Ordering::Relaxed) as HWND, WM_HOTKEY, HOTKEY_ID as usize, 0) };
}

/// Xử lý một phím. Đúng nếu phải giấu phím này khỏi Windows.
fn handle(key: u16, down: bool) -> bool {
    let watch = WATCH.get();
    if key == VK_LWIN || key == VK_RWIN {
        let vk = u32::from(key);
        if down {
            let fresh = !is_down(key);
            // Chỉ hỏi chuột ở lần bấm đầu: hỏi cũng là xóa dấu của các lần bấm chuột trước đó.
            let clean = fresh && mouse().iter().all(|b| *b >= 0) && !modifier_is_down();
            ALONE.with_borrow_mut(|a| a.press(vk, fresh, clean));
            return false;
        }
        // Gửi phím làm hàm này được gọi lại, nên không được còn giữ `ALONE` lúc đó.
        let alone = ALONE.with_borrow_mut(|a| a.release(vk));
        // Giấu lần nhả thật, thay bằng phím vô nghĩa rồi lần nhả tự gửi: Windows nhận đúng thứ tự đó
        // nên không mở menu Start. Không gửi được thì để nguyên, nếu không phím Win sẽ kẹt.
        let able = watch.win && !start_button::is_stuck();
        if able && alone && mouse() == [0; 3] && send(&[tap(0), tap(KEYEVENTF_KEYUP), win_up(key)]) {
            start_button::call(WINDOW.load(Ordering::Relaxed) as HWND, null_mut());
            return true;
        }
        return false;
    }
    if down {
        ALONE.with_borrow_mut(Alone::disturb);
    }
    let chord = match key {
        VK_SPACE if watch.space => &SPACE,
        VK_S if watch.s => &S,
        _ => return false,
    };
    let verdict = chord.with_borrow_mut(|c| c.key(down, only_win_is_down()));
    if verdict == Verdict::Fire {
        tap_nothing();
        open_window();
    }
    verdict != Verdict::Pass
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: khi `code` là HC_ACTION, `l` trỏ tới KBDLLHOOKSTRUCT còn sống trong lời gọi.
        let key = unsafe { (*(l as *const KBDLLHOOKSTRUCT)).vkCode } as u16;
        if handle(key, matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN)) {
            return 1;
        }
    }
    // SAFETY: chuyển tiếp nguyên các tham số Windows đưa.
    unsafe { CallNextHookEx(null_mut(), code, message, l) }
}
