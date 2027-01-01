//! Menu bật lên của Windows.
#![allow(unsafe_code)]

use std::ptr::null;

use qc_look::window::wide;
use windows_sys::Win32::Foundation::HWND;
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
