//! Win+Space. Windows giữ phím này để đổi bàn phím nên `RegisterHotKey` không dùng được;
//! phải nghe bàn phím trước Windows. Chỉ nhìn phím cách, không ghi lại hay chuyển đi phím nào.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_LWIN,
    VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PostMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use crate::chord::{Chord, Verdict};
use crate::hotkey::HOTKEY_ID;

/// Mã phím không gắn với chức năng nào.
const NOTHING: u16 = 0xE8;

/// Cửa sổ nhận tin, giữ dạng số để dùng được từ luồng nghe phím.
static WINDOW: AtomicUsize = AtomicUsize::new(0);
static LISTENER: Mutex<Option<(u32, JoinHandle<()>)>> = Mutex::new(None);

thread_local! {
    static CHORD: RefCell<Chord> = RefCell::default();
}

/// Bấm nhả một phím vô nghĩa. Có hai tác dụng: Windows không coi là "chỉ bấm Win" nên không mở menu Start,
/// và chương trình vừa gửi phím thì được phép đưa cửa sổ của mình lên trước.
pub fn tap_nothing() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: NOTHING, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(0), key(KEYEVENTF_KEYUP)];
    // SAFETY: mảng sống hết lời gọi, cỡ phần tử đúng kiểu.
    unsafe { SendInput(2, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

/// Nghe trên luồng riêng, để cửa sổ có bận cũng không làm chậm bàn phím của cả máy.
pub fn start(window: HWND) -> io::Result<()> {
    stop();
    WINDOW.store(window as usize, Ordering::Relaxed);
    let (tell, ready) = mpsc::channel();
    let thread = std::thread::spawn(move || {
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
    *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, thread));
    Ok(())
}

pub fn stop() {
    if let Some((id, thread)) = LISTENER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        // SAFETY: tin nhắn không mang con trỏ. Luồng đã gọi hàm của user32 nên có hàng đợi.
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
        _ = thread.join();
    }
}

fn only_win_is_down() -> bool {
    // SAFETY: không nhận con trỏ.
    let down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) < 0 };
    (down(VK_LWIN) || down(VK_RWIN)) && ![VK_CONTROL, VK_MENU, VK_SHIFT].into_iter().any(down)
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: khi `code` là HC_ACTION, `l` trỏ tới KBDLLHOOKSTRUCT còn sống trong lời gọi.
    if code == HC_ACTION as i32 && unsafe { (*(l as *const KBDLLHOOKSTRUCT)).vkCode } == u32::from(VK_SPACE) {
        let down = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let verdict = CHORD.with_borrow_mut(|c| c.space(down, only_win_is_down()));
        if verdict == Verdict::Fire {
            tap_nothing();
            // SAFETY: tin nhắn không mang con trỏ; cửa sổ đã đóng thì lời gọi chỉ báo lỗi.
            unsafe { PostMessageW(WINDOW.load(Ordering::Relaxed) as HWND, WM_HOTKEY, HOTKEY_ID as usize, 0) };
        }
        if verdict != Verdict::Pass {
            return 1;
        }
    }
    // SAFETY: chuyển tiếp nguyên các tham số Windows đưa.
    unsafe { CallNextHookEx(null_mut(), code, message, l) }
}
