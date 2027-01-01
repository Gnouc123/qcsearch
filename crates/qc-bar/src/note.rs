//! Lời báo bật lên ở góc dưới bên phải, khi không có Explorer để hiện bong bóng của ứng dụng.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr::{null, null_mut};

use qc_look::gdi::write;
use qc_look::shapes::{Area, Picture};
use qc_look::window::{monitor_areas, monitor_of};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::App;
use crate::bar::{Look, paint, rect, utf16};
use crate::panel::{create, round};
use crate::tray_message::Id;

pub const CLASS: &str = "QCsearch.Thanh.Bao";
const WIDTH: i32 = 340;
const TALL: i32 = 84;
const SHOW_MS: u32 = 7000;
/// Ứng dụng gửi dồn dập thì chỉ giữ chừng này lời báo đang chờ.
const MOST: usize = 5;

pub struct Words {
    /// Biểu tượng gửi lời này; `None` là của chính thanh.
    pub from: Option<Id>,
    pub title: String,
    pub text: String,
}

pub struct Note {
    window: Cell<HWND>,
    look: RefCell<Option<Look>>,
    list: RefCell<VecDeque<Words>>,
}

impl Default for Note {
    fn default() -> Self {
        Self { window: Cell::new(null_mut()), look: RefCell::default(), list: RefCell::default() }
    }
}

impl App {
    pub fn notify(&self, words: Words) {
        let mut list = self.note.list.borrow_mut();
        if let Some(id) = words.from {
            // Lời mới của cùng một biểu tượng thay lời cũ còn đang chờ.
            let shown = list.front().is_some_and(|w| w.from == Some(id));
            let mut first = true;
            list.retain(|w| std::mem::take(&mut first) && shown || w.from != Some(id));
        }
        // Lời trống là ứng dụng rút lại lời đã báo.
        if words.title.is_empty() && words.text.is_empty() || list.len() >= MOST {
            return;
        }
        list.push_back(words);
        let alone = list.len() == 1;
        drop(list);
        if alone {
            self.show_note();
        }
    }

    fn show_note(&self) {
        let Some(bar) = self.main_bar() else { return };
        if self.note.window.get().is_null() {
            self.note.window.set(create(CLASS, WS_EX_NOACTIVATE));
        }
        let window = self.note.window.get();
        let look = Look::new(bar.look.borrow().dpi);
        let (w, h, gap) = (look.px(WIDTH), look.px(TALL), look.px(8));
        let right = monitor_areas(monitor_of(bar.window)).0.right;
        *self.note.look.borrow_mut() = Some(look);
        let (x, y) = (right - w - gap, bar.area.get().top - h - gap);
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe {
            SetWindowPos(window, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            InvalidateRect(window, null(), 0);
            SetTimer(window, 1, SHOW_MS, None);
        }
        round(window, w, h, gap);
    }

    /// Bỏ lời đang hiện. `clicked`: người dùng bấm vào nó.
    fn next_note(&self, clicked: bool) {
        /// `NIN_BALLOONTIMEOUT` và `NIN_BALLOONUSERCLICK`.
        const GONE: u32 = 0x404;
        const CLICKED: u32 = 0x405;
        let words = self.note.list.borrow_mut().pop_front();
        if let Some(id) = words.and_then(|w| w.from) {
            self.tell_icon(&id, if clicked { CLICKED } else { GONE });
        }
        if self.note.list.borrow().is_empty() {
            let window = self.note.window.get();
            // SAFETY: như trên.
            unsafe {
                KillTimer(window, 1);
                ShowWindow(window, SW_HIDE);
            }
        } else {
            self.show_note();
        }
    }

    pub fn note_message(&self, message: u32) -> Option<isize> {
        match message {
            WM_MOUSEACTIVATE => return Some(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => self.paint_note(),
            WM_TIMER => self.next_note(false),
            WM_LBUTTONUP => self.next_note(true),
            WM_RBUTTONUP => self.next_note(false),
            _ => return None,
        }
        Some(0)
    }

    fn paint_note(&self) {
        let (look, list) = (self.note.look.borrow(), self.note.list.borrow());
        let (look, words) = (look.as_ref(), list.front());
        paint(self.note.window.get(), |sheet, w, h| {
            let (Some(look), Some(words)) = (look, words) else { return };
            let (colors, px) = (&look.colors, |n| look.px(n));
            let mut p = Picture::new(w as usize, h as usize, colors.back);
            p.cover(Area::new(0, 0, px(4), h), 0, colors.accent, 255);
            p.outline(px(8), colors.rim, 255);
            sheet.put(&p);
            let title = Area::new(px(16), px(8), w - px(12), px(30));
            let end = DT_LEFT | DT_END_ELLIPSIS;
            write(sheet.dc, &utf16(&words.title), rect(&title), &look.name, colors.text, end);
            let mut r = RECT { left: px(16), top: px(32), right: w - px(12), bottom: h - px(8) };
            let chars = utf16(&words.text);
            // SAFETY: độ dài chữ khớp với mảng; DC và font còn sống.
            unsafe {
                SelectObject(sheet.dc, look.small.raw());
                SetTextColor(sheet.dc, colors.dim);
                let style = DT_NOPREFIX | DT_WORDBREAK | DT_END_ELLIPSIS | DT_EDITCONTROL;
                DrawTextW(sheet.dc, chars.as_ptr(), chars.len() as i32, &mut r, style);
            }
        });
    }
}
