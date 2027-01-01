//! Mở các ứng dụng tự chạy, một lần cho mỗi lần đăng nhập. Chỉ dùng khi chính Windows không làm việc này.
#![allow(unsafe_code)]

use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use qc_look::startup::BAR;
use qc_look::window::wide;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_STATISTICS, TokenStatistics};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcess, OpenProcessToken, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::startup::{Entry, choose, split};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\Wow6432Node\Microsoft\Windows\CurrentVersion\Run";
const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const SESSION: &str = r"Software\QCsearch\PhienNay";

struct Key(HKEY);

impl Key {
    fn open(root: HKEY, path: &str, access: u32) -> Option<Self> {
        let mut key = null_mut();
        // SAFETY: tên kết thúc bằng 0; `key` là nơi nhận và được đóng ở Drop.
        let code = unsafe { RegOpenKeyExW(root, wide(path).as_ptr(), 0, access, &mut key) };
        (code == ERROR_SUCCESS).then_some(Self(key))
    }

    /// Tên, kiểu và dữ liệu của mọi giá trị.
    fn values(&self) -> Vec<(String, u32, Vec<u8>)> {
        let mut out = Vec::new();
        for i in 0.. {
            let mut name = vec![0u16; 16_384];
            let mut data = vec![0u8; 65_536];
            let (mut name_len, mut data_len, mut kind) = (name.len() as u32, data.len() as u32, 0);
            // SAFETY: các độ dài khớp với bộ đệm.
            let code = unsafe {
                let (name, data) = (name.as_mut_ptr(), data.as_mut_ptr());
                RegEnumValueW(self.0, i, name, &mut name_len, null(), &mut kind, data, &mut data_len)
            };
            match code {
                ERROR_SUCCESS => {
                    data.truncate(data_len as usize);
                    out.push((String::from_utf16_lossy(&name[..name_len as usize]), kind, data));
                }
                // Một giá trị lớn bất thường thì bỏ qua, không dừng cả danh sách.
                windows_sys::Win32::Foundation::ERROR_MORE_DATA => {}
                _ => break,
            }
        }
        out
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: khóa do `open` mở, chỉ đóng một lần.
        unsafe { RegCloseKey(self.0) };
    }
}

fn expand(text: &str) -> String {
    let text = wide(text);
    let mut out = vec![0u16; 32_768];
    // SAFETY: chuỗi kết thúc bằng 0; độ dài khớp với bộ đệm.
    let n = unsafe { ExpandEnvironmentStringsW(text.as_ptr(), out.as_mut_ptr(), out.len() as u32) };
    String::from_utf16_lossy(&out[..(n as usize).saturating_sub(1).min(out.len())])
}

fn commands(root: HKEY, path: &str) -> Vec<Entry> {
    let values = Key::open(root, path, KEY_READ).map(|k| k.values()).unwrap_or_default();
    let text = |data: &[u8]| {
        let units: Vec<u16> = data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    };
    let values = values.into_iter().filter(|v| v.1 == REG_SZ || v.1 == REG_EXPAND_SZ);
    values
        .map(|(name, kind, data)| {
            let command = text(&data);
            Entry { name, command: if kind == REG_EXPAND_SZ { expand(&command) } else { command } }
        })
        .collect()
}

fn with_choice(root: HKEY, list: &str, entries: Vec<Entry>) -> Vec<(Entry, Option<Vec<u8>>)> {
    let choices = Key::open(root, &format!(r"{APPROVED}\{list}"), KEY_READ).map(|k| k.values()).unwrap_or_default();
    let find = |name: &str| choices.iter().find(|c| c.0.eq_ignore_ascii_case(name)).map(|c| c.2.clone());
    entries.into_iter().map(|e| (e.clone(), find(&e.name))).collect()
}

/// Thư mục Startup.
fn files(base: &str) -> Vec<Entry> {
    let Some(base) = std::env::var_os(base) else { return Vec::new() };
    let folder = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    let Ok(list) = std::fs::read_dir(folder) else { return Vec::new() };
    let list = list.flatten().filter(|f| f.path().is_file());
    list.map(|f| Entry {
        name: f.file_name().to_string_lossy().into_owned(),
        command: format!("\"{}\"", f.path().display()),
    })
    .filter(|e| !e.name.eq_ignore_ascii_case("desktop.ini"))
    .collect()
}

/// Mã của lần đăng nhập này.
fn logon() -> Option<u64> {
    let mut token: HANDLE = null_mut();
    let mut about = TOKEN_STATISTICS::default();
    let (size, mut got) = (size_of::<TOKEN_STATISTICS>() as u32, 0);
    // SAFETY: các biến là nơi nhận, cỡ đúng như đã khai; handle được đóng một lần.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(token, TokenStatistics, (&raw mut about).cast(), size, &mut got);
        CloseHandle(token);
        (ok != 0).then(|| (about.AuthenticationId.HighPart as u64) << 32 | u64::from(about.AuthenticationId.LowPart))
    }
}

/// Đánh dấu đã mở các ứng dụng trong lần đăng nhập này. Trả về `false` nếu đã có dấu. Dấu nằm trong khóa tạm, mất
/// khi đăng xuất, nên người canh khởi động lại không mở mọi ứng dụng lần nữa.
fn first_time() -> bool {
    let Some(id) = logon() else { return false };
    let (mut key, mut state) = (null_mut(), 0);
    let path = wide(&format!(r"{SESSION}\{id:016x}"));
    // SAFETY: tên kết thúc bằng 0; các biến là nơi nhận; khóa được đóng một lần.
    unsafe {
        let (root, options) = (HKEY_CURRENT_USER, REG_OPTION_VOLATILE);
        let code = RegCreateKeyExW(root, path.as_ptr(), 0, null(), options, KEY_READ, null(), &mut key, &mut state);
        if code != ERROR_SUCCESS {
            return false;
        }
        RegCloseKey(key);
    }
    state == REG_CREATED_NEW_KEY
}

fn open(command: &str) -> io::Result<()> {
    let mut line = wide(command);
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    let folder = std::env::var("USERPROFILE").map(|f| wide(&f)).unwrap_or_else(|_| wide(r"C:\"));
    // SAFETY: dòng lệnh ghi được và kết thúc bằng 0; hai handle nhận được đều được đóng.
    unsafe {
        let none = null();
        if CreateProcessW(none, line.as_mut_ptr(), null(), null(), 0, 0, null(), folder.as_ptr(), &start, &mut process)
            != 0
        {
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
            return Ok(());
        }
        // Lối tắt, file không phải chương trình, hoặc chương trình xin quyền quản trị.
        let (program, arguments) = split(command);
        let (program, arguments) = (wide(program), wide(arguments));
        let verb = null();
        let code = ShellExecuteW(null_mut(), verb, program.as_ptr(), arguments.as_ptr(), folder.as_ptr(), SW_SHOWNORMAL)
            as isize;
        if code > 32 { Ok(()) } else { Err(io::Error::other(format!("mã {code}"))) }
    }
}

/// Lệnh chạy một lần: xóa trước khi chạy, như Windows, để lệnh hỏng không chạy mãi.
fn once() -> Vec<Entry> {
    let list = commands(HKEY_CURRENT_USER, RUN_ONCE);
    for e in &list {
        // SAFETY: các tên kết thúc bằng 0.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN_ONCE).as_ptr(), wide(&e.name).as_ptr()) };
    }
    list
}

/// Mở mọi ứng dụng tự chạy. Trả về số đã mở và số không mở được.
pub fn run() -> (usize, usize) {
    if !first_time() {
        return (0, 0);
    }
    let mut all = with_choice(HKEY_LOCAL_MACHINE, "Run", commands(HKEY_LOCAL_MACHINE, RUN));
    all.extend(with_choice(HKEY_LOCAL_MACHINE, "Run32", commands(HKEY_LOCAL_MACHINE, RUN_32)));
    all.extend(with_choice(HKEY_CURRENT_USER, "Run", commands(HKEY_CURRENT_USER, RUN)));
    all.extend(with_choice(HKEY_LOCAL_MACHINE, "StartupFolder", files("ProgramData")));
    all.extend(with_choice(HKEY_CURRENT_USER, "StartupFolder", files("APPDATA")));
    let mut list = choose(all, BAR);
    list.extend(once());
    let good = list.iter().filter(|e| open(&e.command).is_ok()).count();
    (good, list.len() - good)
}
