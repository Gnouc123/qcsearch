//! Hỏi về taskbar và nút Start của Windows. Chỉ đọc, không đổi gì của Explorer.
#![allow(unsafe_code)]

use std::path::Path;
use std::ptr::{null, null_mut};

use qc_service::security::wide;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow,
    WS_CAPTION, WS_EX_TRANSPARENT,
};

use crate::shapes::Area;

fn from_rect(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right, r.bottom)
}

/// Khung cửa sổ, rỗng nếu cửa sổ không còn.
pub(crate) fn area_of(window: HWND) -> Area {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận; handle sai thì hàm chỉ báo lỗi.
    if unsafe { GetWindowRect(window, &mut r) } == 0 { Area::default() } else { from_rect(r) }
}

/// Khung của màn hình, và phần không bị taskbar chiếm.
pub(crate) fn monitor_areas(monitor: HMONITOR) -> (Area, Area) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` là nơi nhận và đã khai đúng cỡ.
    unsafe { GetMonitorInfoW(monitor, &mut info) };
    (from_rect(info.rcMonitor), from_rect(info.rcWork))
}

/// Màn hình có phần lớn cửa sổ này.
pub(crate) fn monitor_of(window: HWND) -> HMONITOR {
    // SAFETY: handle sai thì trả về màn hình gần nhất.
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }
}

pub(crate) fn class_of(window: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: bộ đệm dài đúng như đã báo.
    let n = unsafe { GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub(crate) fn exists(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsWindow(window) != 0 }
}

pub(crate) fn is_visible(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsWindowVisible(window) != 0 }
}

/// Luồng và tiến trình tạo ra cửa sổ.
pub(crate) fn owner_of(window: HWND) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: `process` là nơi nhận.
    let thread = unsafe { GetWindowThreadProcessId(window, &mut process) };
    (thread, process)
}

pub(crate) fn taskbar_of(button: HWND) -> HWND {
    // SAFETY: handle sai thì trả về rỗng.
    unsafe { GetAncestor(button, GA_ROOT) }
}

/// Người dùng nhìn thấy và bấm trúng được cửa sổ này. Windows giữ sẵn nhiều cửa sổ "có hiện" nhưng bị che giấu
/// (cloaked), và có phần mềm vẽ lớp phủ cho chuột đi xuyên qua.
pub(crate) fn can_be_clicked(window: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` là nơi nhận 4 byte; lỗi thì giữ 0.
    unsafe {
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        is_visible(window) && cloaked == 0 && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
    }
}

pub(crate) fn is_maximized_with_title(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsZoomed(window) != 0 && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION }
}

/// Nút Start của mọi taskbar, kể cả màn hình phụ. Màn hình chính đứng trước.
pub(crate) fn start_buttons() -> Vec<HWND> {
    let button = wide("Start");
    let mut found = Vec::new();
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].map(wide) {
        let mut taskbar = null_mut();
        // Danh sách cửa sổ có thể đổi giữa chừng; giới hạn số vòng để không bao giờ lặp mãi.
        for _ in 0..16 {
            // SAFETY: các tên lớp kết thúc bằng 0.
            unsafe {
                taskbar = FindWindowExW(null_mut(), taskbar, class.as_ptr(), null());
                if taskbar.is_null() {
                    break;
                }
                let b = FindWindowExW(taskbar, null_mut(), button.as_ptr(), null());
                if !b.is_null() {
                    found.push(b);
                }
            }
        }
    }
    found
}

/// Tên file của chương trình, rỗng nếu không hỏi được.
fn program_of(process: u32) -> String {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: handle được kiểm tra và đóng ngay; bộ đệm dài đúng như đã báo.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return String::new();
        }
        if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) == 0 {
            n = 0;
        }
        CloseHandle(handle);
    }
    let path = String::from_utf16_lossy(&buf[..n as usize]);
    Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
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
