//! Phím tắt mở cửa sổ.
#![allow(unsafe_code)]

use std::io;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_SPACE,
};

use crate::hook::{self, Watch};

/// Mở cửa sổ tìm.
pub const HOTKEY_ID: i32 = 1;
/// Mở menu Start của QCsearch. Không đăng ký với Windows, chỉ dùng để phân biệt.
pub const START_ID: i32 = 2;

/// Không có Ctrl+Space vì đó là phím bật/tắt của VNIME.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Hotkey {
    AltSpace = 0,
    CtrlAltSpace = 1,
    AltQ = 2,
    WinSpace = 3,
}

impl Hotkey {
    pub const ALL: [Self; 4] = [Self::WinSpace, Self::AltSpace, Self::CtrlAltSpace, Self::AltQ];

    pub fn from_u32(n: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|h| *h as u32 == n)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::AltSpace => "Alt+Space",
            Self::CtrlAltSpace => "Ctrl+Alt+Space",
            Self::AltQ => "Alt+Q",
            Self::WinSpace => "Win+Space",
        }
    }

    /// Báo lỗi nếu phím đã bị phần mềm khác chiếm.
    fn reserve(self, window: HWND) -> io::Result<()> {
        let (modifiers, key) = match self {
            Self::AltSpace => (MOD_ALT, VK_SPACE),
            Self::CtrlAltSpace => (MOD_CONTROL | MOD_ALT, VK_SPACE),
            Self::AltQ => (MOD_ALT, u16::from(b'Q')),
            // Do `hook` nghe.
            Self::WinSpace => return Ok(()),
        };
        // SAFETY: cửa sổ do chính luồng này tạo.
        match unsafe { RegisterHotKey(window, HOTKEY_ID, modifiers | MOD_NOREPEAT, u32::from(key)) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }
}

/// Mọi phím mở cửa sổ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub hotkey: Hotkey,
    /// Phím Win bấm riêng, thay menu Start.
    pub win: bool,
    /// Win+S, thay ô tìm kiếm của Windows.
    pub win_s: bool,
}

impl Keys {
    /// Một phím hỏng thì các phím khác vẫn được đăng ký, rồi mới báo lỗi.
    pub(crate) fn register(self, window: HWND) -> io::Result<()> {
        let watch = Watch { space: self.hotkey == Hotkey::WinSpace, s: self.win_s, win: self.win };
        let hooked = if watch == Watch::default() { Ok(()) } else { hook::start(window, watch) };
        self.hotkey.reserve(window).and(hooked)
    }

    pub(crate) fn unregister(window: HWND) {
        hook::stop();
        // SAFETY: cửa sổ do chính luồng này tạo; chưa đăng ký thì lời gọi chỉ báo lỗi.
        unsafe { UnregisterHotKey(window, HOTKEY_ID) };
    }
}
