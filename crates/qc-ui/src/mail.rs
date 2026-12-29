//! Các luồng nền gửi tin cho cửa sổ.
#![allow(unsafe_code)]

use std::io;
use std::sync::Mutex;

use qc_core::dictionary::Entry;
use qc_core::protocol::Response;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::apps::App;
use crate::content::scan::Progress;
use crate::icon::IconKey;
use crate::icon_loader::Icon;
use crate::view::Action;

/// Tin nhắn báo có thư. Nội dung nằm trong hàng đợi, không đi theo tin nhắn, vì chương trình khác
/// cũng gửi được tin nhắn này.
pub const WM_MAIL: u32 = WM_APP + 1;

pub enum Event {
    Connected,
    Lost,
    Answer(Response),
    /// Tin từ lượt tìm nội dung mang số này.
    Progress(u32, Progress),
    /// Kết quả tra từ điển mang số này; `None` nếu không có file từ điển.
    Words(u32, Option<Vec<Entry>>),
    /// Gợi ý từ web cho câu mang số này.
    Suggestions(u32, Vec<String>),
    /// Danh sách ứng dụng mới.
    Apps(Vec<App>),
    Icon(IconKey, Option<Icon>),
    /// Không ghi được bảng ghim.
    PinsNotSaved(io::Error),
    /// Các ô đang ghim ở menu Start của Windows, do nó ghi ra.
    StartLayout(io::Result<Vec<u8>>),
    /// Đã làm xong, hoặc không làm được.
    Done(Action, io::Result<()>),
}

pub struct Mailbox {
    /// Handle cửa sổ, giữ dạng số để dùng được từ nhiều luồng.
    window: usize,
    events: Mutex<Vec<Event>>,
}

impl Mailbox {
    pub fn new(window: HWND) -> Self {
        Self { window: window as usize, events: Mutex::default() }
    }

    pub fn post(&self, event: Event) {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(event);
        // SAFETY: tin nhắn không mang con trỏ; cửa sổ đã đóng thì lời gọi chỉ báo lỗi.
        unsafe { PostMessageW(self.window as HWND, WM_MAIL, 0, 0) };
    }

    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }
}
