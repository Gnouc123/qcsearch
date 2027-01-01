//! Menu bật lên của Windows.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};

use qc_look::window::wide;
use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub enum Item {
    Text(String),
    Checked(String),
    Line,
}

impl Item {
    pub fn text(s: &str) -> Self {
        // Dấu & trong tên cửa sổ không phải là phím tắt.
        Self::Text(s.replace('&', "&&"))
    }
}

/// Cho menu theo chế độ sáng tối của Windows. Microsoft không có tài liệu cho hai hàm này (số 135 và 136 của
/// uxtheme.dll, từ bản 1903); không có chúng thì menu vẫn sáng như thường.
pub fn follow_dark_mode() {
    /// "Cho phép tối": tối khi Windows đang tối.
    const ALLOW: i32 = 1;
    // SAFETY: tên kết thúc bằng 0; đúng kiểu hàm của hai số này từ bản dựng 18362, được kiểm tra trước khi gọi.
    unsafe {
        let mut version =
            OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        if RtlGetVersion(&mut version) != 0 || version.dwBuildNumber < 18362 {
            return;
        }
        let library = LoadLibraryExW(wide("uxtheme.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if library.is_null() {
            return;
        }
        let number = |n: usize| GetProcAddress(library, std::ptr::without_provenance(n));
        if let (Some(set), Some(flush)) = (number(135), number(136)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(ALLOW);
            flush();
        }
    }
}

/// Hiện menu, mép dưới ở `(x, y)`, và chờ chọn. `owner` phải là cửa sổ của ta. Trả về số thứ tự của mục.
pub fn choose(owner: HWND, (x, y): (i32, i32), items: &[Item]) -> Option<usize> {
    // SAFETY: menu do hàm này tạo và hủy; các chuỗi sống hết từng lời gọi.
    unsafe {
        let menu = CreatePopupMenu();
        for (i, item) in items.iter().enumerate() {
            let (text, flags) = match item {
                Item::Text(t) => (Some(t), MF_STRING),
                Item::Checked(t) => (Some(t), MF_STRING | MF_CHECKED),
                Item::Line => (None, MF_SEPARATOR),
            };
            let text = text.map(|t| wide(t));
            AppendMenuW(menu, flags, i + 1, text.as_ref().map_or(null(), |t| t.as_ptr()));
        }
        // Menu chỉ tự đóng khi bấm ra ngoài nếu cửa sổ chủ đang ở trước.
        let before = GetForegroundWindow();
        SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, x, y, 0, owner, null());
        PostMessageW(owner, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if chosen == 0 && GetForegroundWindow() == owner && !before.is_null() {
            SetForegroundWindow(before);
        }
        usize::try_from(chosen - 1).ok()
    }
}
