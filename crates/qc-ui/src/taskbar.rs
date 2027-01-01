//! Hỏi về taskbar và nút Start của Windows. Chỉ đọc, không đổi gì của Explorer.
#![allow(unsafe_code)]

pub(crate) use qc_look::window::*;
use qc_look::{BAR_CLASS, BAR_START_CLASS};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetForegroundWindow, IsHungAppWindow, SetForegroundWindow,
};

pub(crate) fn taskbar_of(button: HWND) -> HWND {
    // SAFETY: handle sai thì trả về rỗng.
    unsafe { GetAncestor(button, GA_ROOT) }
}

/// Nút Start của mọi taskbar của Windows, kể cả đang ẩn. Màn hình chính đứng trước.
/// Thanh QCsearch cũng có cửa sổ tên `Shell_TrayWnd` để nhận biểu tượng, nhưng trong đó không có nút Start.
pub(crate) fn windows_start_buttons() -> Vec<HWND> {
    let taskbars = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].into_iter().flat_map(all_of_class);
    taskbars.filter_map(|t| child_of(t, "Start")).collect()
}

/// Mọi nút Start đang nhìn thấy, của thanh QCsearch đứng trước.
pub(crate) fn start_buttons() -> Vec<HWND> {
    let ours = all_of_class(BAR_CLASS).into_iter().filter_map(|b| child_of(b, BAR_START_CLASS));
    ours.chain(windows_start_buttons()).filter(|b| is_visible(*b)).collect()
}

/// Menu Start hoặc ô tìm kiếm của Windows đang mở. Chúng nằm trên mọi cửa sổ và không nhường phím cho ai,
/// nên menu của QCsearch phải đợi chúng đóng.
pub(crate) fn windows_menu_is_open() -> bool {
    // SAFETY: không nhận tham số.
    let front = unsafe { GetForegroundWindow() };
    // Hỏi tên lớp trước vì rẻ và loại gần hết.
    class_of(front) == "Windows.UI.Core.CoreWindow"
        && can_be_clicked(front)
        && ["StartMenuExperienceHost.exe", "SearchApp.exe"]
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&program_of(owner_of(front).1)))
}

/// Taskbar đang giữ phím và vừa đóng menu Start thì Windows không cho ai lên trước, kể cả khi vừa có phím bấm.
/// Chỉ còn cách nối hàng đợi phím với nó trong chốc lát. Không làm với cửa sổ khác, và không làm khi nó treo.
pub(crate) fn take_front_from_taskbar(window: HWND) {
    // SAFETY: các hàm chỉ nhận handle và mã luồng; nối được thì luôn gỡ ngay.
    unsafe {
        let front = GetForegroundWindow();
        if !["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class_of(front).as_str())
            || IsHungAppWindow(front) != 0
        {
            return;
        }
        let (me, other) = (GetCurrentThreadId(), owner_of(front).0);
        if AttachThreadInput(me, other, 1) != 0 {
            SetForegroundWindow(window);
            AttachThreadInput(me, other, 0);
        }
    }
}

/// Bấm các phím theo thứ tự rồi nhả ngược lại.
pub(crate) fn press(keys: &[u16]) {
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
