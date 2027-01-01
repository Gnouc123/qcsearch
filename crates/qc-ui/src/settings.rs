//! Cài đặt của người dùng, lưu trong registry của riêng tài khoản.
#![allow(unsafe_code)]

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use qc_look::startup;
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Pictures,
    SHGetKnownFolderPath,
};
use windows_sys::core::GUID;

use crate::bar;
use crate::com::take_text;
use crate::hotkey::{Hotkey, Keys};
use crate::start_button::Way;

const KEY: &str = r"Software\QCsearch";
const HOTKEY: &str = "Hotkey";
const HISTORY: &str = "History";
const RECENT: &str = "ShowRecent";
const TRAY: &str = "TrayIcon";
/// Tên khác bản 1.1 (`SearchInside`): bản đó lưu "bật" mỗi khi bấm Lưu dù người dùng không chọn,
/// nên nay bỏ qua giá trị cũ để mặc định mới có hiệu lực.
const INSIDE: &str = "SearchInsideAll";
const PICTURES: &str = "ReadPictures";
const DOCUMENTS: &str = "RememberDocuments";
const WIN: &str = "WinKey";
const WIN_S: &str = "WinS";
const START_BUTTON: &str = "StartButton";
/// Không có trong cửa sổ Cài đặt: 0 là ô đè, 1 là nghe chuột.
const START_BUTTON_WAY: &str = "StartButtonWay";
const NAME: &str = "QCsearch";

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

fn gone_is_fine(r: io::Result<()>) -> io::Result<()> {
    match r {
        Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) => Ok(()),
        other => other,
    }
}

fn read_number(key: &str, name: &str) -> Option<u32> {
    let (mut value, mut len) = (0u32, 4);
    // SAFETY: tên kết thúc bằng 0; `value` là nơi nhận 4 byte.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut len,
        )
    };
    (code == ERROR_SUCCESS).then_some(value)
}

pub use qc_look::window::is_dark;
pub(crate) use qc_look::window::taskbar_is_light;

/// Dấu thập phân đang chọn trong Windows, để số được chép dán đúng vào Excel.
pub fn decimal_mark() -> char {
    let mut text = [0u16; 4];
    // SAFETY: tên rỗng là người dùng hiện tại; `text` là nơi nhận, độ dài đúng như đã báo.
    let n = unsafe { GetLocaleInfoEx(null(), LOCALE_SDECIMAL, text.as_mut_ptr(), text.len() as i32) };
    if n > 1 && text[0] == u16::from(b'.') { '.' } else { ',' }
}

/// Mọi lựa chọn của riêng người dùng này.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    pub hotkey: Hotkey,
    /// Tự chạy khi đăng nhập.
    pub startup: bool,
    /// Ghi thêm vào lịch sử.
    pub history: bool,
    /// Chưa gõ gì thì hiện các mục mở gần đây.
    pub recent: bool,
    /// Hiện biểu tượng cạnh đồng hồ.
    pub tray: bool,
    /// Khi tìm mọi thứ thì tìm cả chữ bên trong file.
    pub inside: bool,
    /// Nhận dạng chữ trong ảnh và PDF quét.
    pub pictures: bool,
    /// Nhớ chữ của tài liệu đã đọc, và đọc trước lúc máy rảnh.
    pub documents: bool,
    /// Phím Win bấm riêng mở menu Start của QCsearch.
    pub win: bool,
    /// Win+S mở QCsearch thay cho ô tìm kiếm của Windows.
    pub win_s: bool,
    /// Nút Start mở menu của QCsearch.
    pub start_button: bool,
    pub start_way: Way,
    /// Dùng thanh QCsearch thay taskbar Windows.
    pub bar: bool,
}

impl Choices {
    pub fn keys(&self) -> Keys {
        Keys { hotkey: self.hotkey, win: self.win, win_s: self.win_s }
    }
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            hotkey: Hotkey::WinSpace,
            startup: true,
            history: true,
            recent: true,
            tray: false,
            inside: false,
            pictures: true,
            documents: true,
            win: true,
            win_s: true,
            start_button: true,
            start_way: Way::default(),
            bar: false,
        }
    }
}

pub fn load() -> Choices {
    let or = Choices::default();
    let number = |name| read_number(KEY, name);
    Choices {
        hotkey: number(HOTKEY).and_then(Hotkey::from_u32).unwrap_or(or.hotkey),
        startup: starts_with_windows(),
        history: number(HISTORY).map_or(or.history, |n| n != 0),
        recent: number(RECENT).map_or(or.recent, |n| n != 0),
        tray: number(TRAY).map_or(or.tray, |n| n != 0),
        inside: number(INSIDE).map_or(or.inside, |n| n != 0),
        pictures: number(PICTURES).map_or(or.pictures, |n| n != 0),
        documents: number(DOCUMENTS).map_or(or.documents, |n| n != 0),
        win: number(WIN).map_or(or.win, |n| n != 0),
        win_s: number(WIN_S).map_or(or.win_s, |n| n != 0),
        start_button: number(START_BUTTON).map_or(or.start_button, |n| n != 0),
        start_way: number(START_BUTTON_WAY).and_then(Way::from_u32).unwrap_or(or.start_way),
        bar: bar::is_wanted(),
    }
}

pub fn save(c: &Choices) -> io::Result<()> {
    write_number(HOTKEY, c.hotkey as u32)?;
    write_number(HISTORY, u32::from(c.history))?;
    write_number(RECENT, u32::from(c.recent))?;
    write_number(TRAY, u32::from(c.tray))?;
    write_number(INSIDE, u32::from(c.inside))?;
    write_number(PICTURES, u32::from(c.pictures))?;
    write_number(DOCUMENTS, u32::from(c.documents))?;
    write_number(WIN, u32::from(c.win))?;
    write_number(WIN_S, u32::from(c.win_s))?;
    write_number(START_BUTTON, u32::from(c.start_button))?;
    if c.startup != starts_with_windows() {
        let program = std::env::current_exe()?;
        start_with_windows(c.startup.then_some(&program))?;
    }
    if c.bar != bar::is_wanted() {
        bar::set(c.bar)?;
    }
    Ok(())
}

fn write_number(name: &str, value: u32) -> io::Result<()> {
    // SAFETY: tên kết thúc bằng 0; `value` dài đúng 4 byte.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(name).as_ptr(),
            REG_DWORD,
            (&raw const value).cast(),
            4,
        )
    })
}

pub fn starts_with_windows() -> bool {
    startup::has(NAME)
}

/// Tự chạy `program` khi đăng nhập; `None` để tắt.
pub fn start_with_windows(program: Option<&Path>) -> io::Result<()> {
    let command = program.map(|p| format!("\"{}\" --startup", p.display()));
    startup::set(NAME, command.as_deref())
}

/// Xóa mọi thứ QCsearch đã ghi vào registry.
pub fn forget() -> io::Result<()> {
    start_with_windows(None)?;
    startup::set(startup::BAR, None)?;
    // SAFETY: tên kết thúc bằng 0.
    gone_is_fine(check(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(KEY).as_ptr()) }))?;
    Ok(())
}

/// Chỗ hiện tại của một thư mục Windows, kể cả khi đã dời sang ổ khác hoặc OneDrive.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut text = null_mut();
    // SAFETY: `text` nhận chuỗi do Windows cấp; `take_text` trả lại đúng một lần, kể cả khi lỗi.
    let text = unsafe {
        let code = SHGetKnownFolderPath(id, 0, null_mut(), &mut text);
        take_text(text).filter(|_| code >= 0)
    };
    text.map(|t| String::from_utf16_lossy(&t).into())
}

/// Desktop, Documents, Downloads, Pictures.
pub fn usual_folders() -> Vec<String> {
    let folders = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures];
    folders.iter().filter_map(known_folder).filter_map(|f| f.into_os_string().into_string().ok()).collect()
}

pub fn history_file() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_LocalAppData)?.join(NAME).join("history.txt"))
}

/// Bảng ghim nằm cạnh file lịch sử.
pub fn pin_file(history: &Path) -> PathBuf {
    history.with_file_name("ghim.txt")
}

/// Nơi giữ chữ đã nhận dạng từ ảnh.
pub fn picture_file() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_LocalAppData)?.join(NAME).join("chu-trong-anh.dat"))
}

/// Nơi nhớ chữ của tài liệu đã đọc.
pub fn document_file() -> Option<PathBuf> {
    Some(known_folder(&FOLDERID_LocalAppData)?.join(NAME).join("chu-tai-lieu.dat"))
}

/// Bỏ thư mục dữ liệu của người dùng nếu trong đó không còn gì.
pub fn remove_empty_folder() {
    _ = history_file().as_deref().and_then(Path::parent).map(std::fs::remove_dir);
}
