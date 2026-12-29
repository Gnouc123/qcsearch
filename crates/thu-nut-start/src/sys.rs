//! Các lời gọi Windows nhỏ, dùng chung.
#![allow(unsafe_code)]

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, IsZoomed, WS_CAPTION, WS_EX_TRANSPARENT,
};

use crate::area::Area;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn from_rect(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right, r.bottom)
}

/// Khung cửa sổ, rỗng nếu cửa sổ không còn.
pub fn area_of(window: HWND) -> Area {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận; handle sai thì hàm chỉ báo lỗi.
    if unsafe { GetWindowRect(window, &mut r) } == 0 { Area::default() } else { from_rect(r) }
}

/// Khung màn hình có phần lớn cửa sổ này.
pub fn monitor_of(window: HWND) -> Area {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` là nơi nhận và đã khai đúng cỡ.
    unsafe { GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info) };
    from_rect(info.rcMonitor)
}

pub fn class_of(window: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: bộ đệm dài đúng như đã báo.
    let n = unsafe { GetClassNameW(window, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn exists(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsWindow(window) != 0 }
}

pub fn is_visible(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsWindowVisible(window) != 0 }
}

/// Luồng và tiến trình tạo ra cửa sổ.
pub fn owner_of(window: HWND) -> (u32, u32) {
    let mut process = 0;
    // SAFETY: `process` là nơi nhận.
    let thread = unsafe { GetWindowThreadProcessId(window, &mut process) };
    (thread, process)
}

pub fn taskbar_of(button: HWND) -> HWND {
    // SAFETY: handle sai thì trả về rỗng.
    unsafe { GetAncestor(button, GA_ROOT) }
}

/// Người dùng nhìn thấy và bấm trúng được cửa sổ này. Windows giữ sẵn nhiều cửa sổ "có hiện" nhưng bị che giấu
/// (cloaked), và có phần mềm vẽ lớp phủ cho chuột đi xuyên qua.
pub fn can_be_clicked(window: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` là nơi nhận 4 byte; lỗi thì giữ 0.
    unsafe {
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        is_visible(window) && cloaked == 0 && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT == 0
    }
}

pub fn is_maximized_with_title(window: HWND) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsZoomed(window) != 0 && GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION }
}

/// Nút Start của mọi taskbar, kể cả màn hình phụ.
pub fn start_buttons() -> Vec<HWND> {
    let button = wide("Start");
    let mut found = Vec::new();
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].map(wide) {
        let mut taskbar = null_mut();
        // Danh sách cửa sổ có thể đổi giữa chừng; giới hạn số vòng để không bao giờ lặp mãi.
        for _ in 0..16 {
            // SAFETY: các tên lớp kết thúc bằng 0.
            unsafe {
                taskbar = FindWindowExW(null_mut(), taskbar, class.as_ptr(), std::ptr::null());
                if taskbar.is_null() {
                    break;
                }
                let b = FindWindowExW(taskbar, null_mut(), button.as_ptr(), std::ptr::null());
                if !b.is_null() {
                    found.push(b);
                }
            }
        }
    }
    found
}

/// Bấm các phím theo thứ tự rồi nhả ngược lại. Đúng nếu Windows nhận đủ.
pub fn press(keys: &[u16]) -> bool {
    let key = |vk: u16, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let down = keys.iter().map(|k| key(*k, 0));
    let up = keys.iter().rev().map(|k| key(*k, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = down.chain(up).collect();
    // SAFETY: mảng sống hết lời gọi, cỡ phần tử đúng kiểu.
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) as usize == inputs.len() }
}

fn read_number(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let (key, name) = (wide(key), wide(name));
    // SAFETY: chuỗi kết thúc bằng 0; `value` là nơi nhận đúng 4 byte. Chỉ đọc registry.
    let error = unsafe {
        let out = (&raw mut value).cast();
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), out, &mut size)
    };
    (error == 0).then_some(value)
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 128];
    let mut size = size_of_val(&buf) as u32;
    let (key, name) = (wide(key), wide(name));
    // SAFETY: chuỗi kết thúc bằng 0; bộ đệm dài đúng như đã báo. Chỉ đọc registry.
    let error = unsafe {
        let out = buf.as_mut_ptr().cast();
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), out, &mut size)
    };
    (error == 0).then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

/// Taskbar đang dùng nền sáng.
pub fn taskbar_is_light() -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    read_number(HKEY_CURRENT_USER, key, "SystemUsesLightTheme") == Some(1)
}

pub fn windows_version() -> String {
    let read = |name| read_text(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", name);
    let part = |name| read(name).unwrap_or_else(|| "?".into());
    format!("{} (bản dựng {}, {})", part("ProductName"), part("CurrentBuildNumber"), part("EditionID"))
}
