//! Cài đặt của người dùng, lưu trong registry của riêng tài khoản.
#![allow(unsafe_code)]

use std::io;
use std::path::Path;
use std::ptr::null_mut;

use qc_service::security::wide;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW,
    RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, SHGetKnownFolderPath};

use crate::hotkey::Hotkey;

const KEY: &str = r"Software\QCsearch";
const HOTKEY: &str = "Hotkey";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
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

/// Giao diện sáng hay tối của Windows.
pub fn is_dark() -> bool {
    read_number(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0)
}

pub fn hotkey() -> Hotkey {
    read_number(KEY, HOTKEY).and_then(Hotkey::from_u32).unwrap_or(Hotkey::AltSpace)
}

pub fn set_hotkey(h: Hotkey) -> io::Result<()> {
    let value = h as u32;
    // SAFETY: tên kết thúc bằng 0; `value` dài đúng 4 byte.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(KEY).as_ptr(),
            wide(HOTKEY).as_ptr(),
            REG_DWORD,
            (&raw const value).cast(),
            4,
        )
    })
}

pub fn starts_with_windows() -> bool {
    // SAFETY: tên kết thúc bằng 0; không nhận dữ liệu, chỉ hỏi có hay không.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    code == ERROR_SUCCESS
}

/// Tự chạy `program` khi đăng nhập; `None` để tắt.
pub fn start_with_windows(program: Option<&Path>) -> io::Result<()> {
    let (key, name) = (wide(RUN), wide(NAME));
    let Some(program) = program else {
        // SAFETY: tên kết thúc bằng 0.
        return gone_is_fine(check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }));
    };
    let command = wide(&format!("\"{}\" --startup", program.display()));
    // SAFETY: các chuỗi kết thúc bằng 0; độ dài tính cả số 0 cuối.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            command.as_ptr().cast(),
            size_of_val(command.as_slice()) as u32,
        )
    })
}

/// Xóa mọi thứ QCsearch đã ghi vào registry.
pub fn forget() -> io::Result<()> {
    start_with_windows(None)?;
    // SAFETY: tên kết thúc bằng 0.
    gone_is_fine(check(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(KEY).as_ptr()) }))?;
    Ok(())
}

/// Desktop, Documents, Downloads ở đúng chỗ hiện tại, kể cả khi đã dời sang ổ khác hoặc OneDrive.
pub fn usual_folders() -> Vec<String> {
    let path = |id| {
        let mut text = null_mut();
        // SAFETY: `text` nhận chuỗi kết thúc bằng 0 do Windows cấp; được trả lại đúng một lần, kể cả khi lỗi.
        unsafe {
            let code = SHGetKnownFolderPath(&id, 0, null_mut(), &mut text);
            let found = (code >= 0 && !text.is_null()).then(|| {
                let len = (0..).take_while(|i| *text.add(*i) != 0).count();
                String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
            });
            CoTaskMemFree(text.cast());
            found
        }
    };
    [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads].into_iter().filter_map(path).collect()
}
