//! Mở file, ứng dụng, thư mục chứa file, khởi động dịch vụ.
#![allow(unsafe_code)]

use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use qc_service::setup::{program_folder, run_elevated};
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::Shell::{
    ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SHParseDisplayName,
    ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, SW_SHOWNORMAL};

use crate::apps::APPS_FOLDER;
use crate::com::{Com, check};
use crate::format::split_path;
use crate::power;
use crate::view::Action;

pub const SERVICE_PROGRAM: &str = "qcsearch-svc.exe";

/// Đường dẫn WTF-8 sang chuỗi Windows, giữ nguyên cả tên không phải Unicode hợp lệ.
fn native(path: &[u8]) -> Vec<u16> {
    wtf8_to_utf16(path).into_iter().chain([0]).collect()
}

/// Gọi trên một luồng riêng vì có thể phải chờ.
pub fn act(action: &Action) -> io::Result<()> {
    let _com = Com::start();
    match action {
        // Ô nhập và bộ nhớ tạm do cửa sổ tự lo.
        Action::None | Action::Look(..) | Action::Copy(_) | Action::Import => Ok(()),
        Action::ExportStart(file) => export_start(file),
        Action::Open(path) => match shell_open(path, null()) {
            // Chưa có ứng dụng cho loại file này: để Windows hỏi mở bằng gì.
            Err(e) if is_code(&e, ERROR_NO_ASSOCIATION) => shell_open(path, wide("openas").as_ptr()),
            other => other,
        },
        Action::Reveal(path) => reveal(path),
        Action::RunAsAdmin(path) => shell_open(path, wide("runas").as_ptr()),
        Action::Power(what) => power::run(*what),
        Action::StartService => run(run_elevated(&program_folder()?.join(SERVICE_PROGRAM), "--start")?),
    }
    .or_else(|e| if is_code(&e, ERROR_CANCELLED) { Ok(()) } else { Err(e) })
}

/// Lâu hơn mức này thì PowerShell đã kẹt.
const EXPORT_LIMIT: Duration = Duration::from_secs(60);

/// Lệnh có sẵn của Windows 10 và 11; chỉ đọc, không đổi gì ở menu Start.
fn export_start(file: &Path) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let program = Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(program)
        // Quyền chạy mô-đun chỉ đổi cho riêng tiến trình này. Đường dẫn đi qua biến môi trường nên không cần thoát dấu nháy.
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "RemoteSigned", "-Command"])
        .arg("Export-StartLayout -UseDesktopApplicationID -Path $env:QCSEARCH_LAYOUT -ErrorAction Stop")
        .env("QCSEARCH_LAYOUT", file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let end = Instant::now() + EXPORT_LIMIT;
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() { Ok(()) } else { Err(io::Error::other("Windows không cho lấy")) };
        }
        if Instant::now() > end {
            _ = child.kill();
            _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Mã kết thúc khác 0 của chương trình dịch vụ là mã lỗi Windows.
pub fn run(exit_code: u32) -> io::Result<()> {
    if exit_code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(exit_code as i32)) }
}

pub fn is_code(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

/// Đường dẫn được đưa thẳng cho Windows, không qua dòng lệnh.
fn shell_open(path: &[u8], verb: *const u16) -> io::Result<()> {
    // Ứng dụng không nằm trong thư mục nào nên không có thư mục làm việc.
    let folder = if path.starts_with(APPS_FOLDER.as_bytes()) { b"" } else { split_path(path).1 };
    let (file, folder) = (native(path), native(folder));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb,
        lpFile: file.as_ptr(),
        lpDirectory: if folder.len() > 1 { folder.as_ptr() } else { null() },
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    if unsafe { ShellExecuteExW(&mut info) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn reveal(path: &[u8]) -> io::Result<()> {
    // Không có Explorer làm giao diện thì đừng gọi nó lên: mở thư mục bằng chương trình đang nhận thư mục.
    // SAFETY: không nhận con trỏ.
    if unsafe { GetShellWindow() }.is_null() && shell_open(split_path(path).1, null()).is_ok() {
        return Ok(());
    }
    let mut item = null_mut();
    // SAFETY: đường dẫn kết thúc bằng 0; `item` nhận vùng nhớ do Windows cấp.
    check(unsafe { SHParseDisplayName(native(path).as_ptr(), null_mut(), &mut item, 0, null_mut()) })?;
    // SAFETY: `item` hợp lệ; không kèm danh sách con nghĩa là chọn chính nó trong thư mục cha.
    let code = unsafe { SHOpenFolderAndSelectItems(item, 0, null(), 0) };
    // SAFETY: `item` chỉ được trả lại một lần.
    unsafe { ILFree(item) };
    check(code)
}
