//! Hỏi Windows về cửa sổ của mọi chương trình. Chỉ đọc.
#![allow(unsafe_code)]
// Handle của Windows là mã số, không phải địa chỉ để đọc.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::place::is_full_screen;
use crate::shapes::Area;

/// Chuỗi của Windows, kết thúc bằng 0.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn from_rect(r: RECT) -> Area {
    Area::new(r.left, r.top, r.right, r.bottom)
}

/// Khung cửa sổ, rỗng nếu cửa sổ không còn.
pub fn area_of(window: HWND) -> Area {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận; handle sai thì hàm chỉ báo lỗi.
    if unsafe { GetWindowRect(window, &mut r) } == 0 { Area::default() } else { from_rect(r) }
}

/// Khung của màn hình, và phần không bị taskbar chiếm.
pub fn monitor_areas(monitor: HMONITOR) -> (Area, Area) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: `info` là nơi nhận và đã khai đúng cỡ.
    unsafe { GetMonitorInfoW(monitor, &mut info) };
    (from_rect(info.rcMonitor), from_rect(info.rcWork))
}

/// Màn hình có phần lớn cửa sổ này.
pub fn monitor_of(window: HWND) -> HMONITOR {
    // SAFETY: handle sai thì trả về màn hình gần nhất.
    unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }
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

/// Đường dẫn của chương trình, rỗng nếu không hỏi được. Hỏi được cả chương trình chạy quyền quản trị.
pub fn program_path(process: u32) -> String {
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
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Tên file của chương trình, rỗng nếu không hỏi được.
pub fn program_of(process: u32) -> String {
    Path::new(&program_path(process)).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Mọi cửa sổ cấp cao nhất thuộc lớp này, theo thứ tự từ trên xuống.
pub fn all_of_class(class: &str) -> Vec<HWND> {
    let class = wide(class);
    let mut found = Vec::new();
    let mut last = null_mut();
    // Danh sách cửa sổ có thể đổi giữa chừng; giới hạn số vòng để không bao giờ lặp mãi.
    for _ in 0..16 {
        // SAFETY: tên lớp kết thúc bằng 0.
        last = unsafe { FindWindowExW(null_mut(), last, class.as_ptr(), null()) };
        if last.is_null() {
            break;
        }
        found.push(last);
    }
    found
}

/// Ô con đầu tiên thuộc lớp này.
pub fn child_of(parent: HWND, class: &str) -> Option<HWND> {
    // SAFETY: tên lớp kết thúc bằng 0; handle sai thì trả về rỗng.
    let child = unsafe { FindWindowExW(parent, null_mut(), wide(class).as_ptr(), null()) };
    (!child.is_null()).then_some(child)
}

/// Cửa sổ này che cả màn hình, như video hay game.
pub fn fills_screen(window: HWND, monitor: &Area) -> bool {
    // Hỏi khung trước vì rẻ nhất và loại gần hết.
    let area = area_of(window);
    area.covers(monitor)
        && can_be_clicked(window)
        && is_full_screen(&area, monitor, is_maximized_with_title(window), &class_of(window))
}

/// Các cửa sổ nằm trên `window`, từ gần đến xa.
pub fn above(window: HWND) -> impl Iterator<Item = HWND> {
    // SAFETY: handle sai thì trả về rỗng.
    let up = |w: &HWND| Some(unsafe { GetWindow(*w, GW_HWNDPREV) }).filter(|w| !w.is_null());
    // Thứ tự có thể đổi giữa chừng; giới hạn để không bao giờ lặp mãi.
    std::iter::successors(up(&window), up).take(2000)
}

fn setting(name: &str) -> Option<u32> {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let (mut value, mut len) = (0u32, 4);
    // SAFETY: tên kết thúc bằng 0; `value` là nơi nhận 4 byte.
    let code = unsafe {
        let to = (&raw mut value).cast();
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), to, &mut len)
    };
    (code == 0).then_some(value)
}

/// Giao diện sáng hay tối của Windows.
pub fn is_dark() -> bool {
    setting("AppsUseLightTheme") == Some(0)
}

/// Taskbar sáng hay tối; chọn riêng được với giao diện của ứng dụng.
pub fn taskbar_is_light() -> bool {
    setting("SystemUsesLightTheme") == Some(1)
}
