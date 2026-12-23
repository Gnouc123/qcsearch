//! Mở file, mở thư mục chứa file, khởi động dịch vụ.
#![allow(unsafe_code)]

use std::io;
use std::ptr::{null, null_mut};

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use qc_service::setup::{program_folder, run_elevated};
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, ERROR_NO_ASSOCIATION};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::UI::Shell::{
    ILFree, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHOpenFolderAndSelectItems, SHParseDisplayName,
    ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::format::split_path;
use crate::view::Action;

pub const SERVICE_PROGRAM: &str = "qcsearch-svc.exe";

struct Com;

impl Com {
    fn start() -> Self {
        // SAFETY: gọi một lần cho luồng này, kết thúc bằng CoUninitialize trong Drop.
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: đi cặp với `start`, trên cùng một luồng.
        unsafe { CoUninitialize() };
    }
}

/// Đường dẫn WTF-8 sang chuỗi Windows, giữ nguyên cả tên không phải Unicode hợp lệ.
fn native(path: &[u8]) -> Vec<u16> {
    wtf8_to_utf16(path).into_iter().chain([0]).collect()
}

/// Gọi trên một luồng riêng vì có thể phải chờ.
pub fn act(action: &Action) -> io::Result<()> {
    let _com = Com::start();
    match action {
        // Ô nhập do cửa sổ tự đổi.
        Action::None | Action::Type(_) => Ok(()),
        Action::Open(path) => match shell_open(path, null()) {
            // Chưa có ứng dụng cho loại file này: để Windows hỏi mở bằng gì.
            Err(e) if is_code(&e, ERROR_NO_ASSOCIATION) => shell_open(path, wide("openas").as_ptr()),
            other => other,
        },
        Action::Reveal(path) => reveal(path),
        Action::StartService => run(run_elevated(&program_folder()?.join(SERVICE_PROGRAM), "--start")?),
    }
    .or_else(|e| if is_code(&e, ERROR_CANCELLED) { Ok(()) } else { Err(e) })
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
    let (file, folder) = (native(path), native(split_path(path).1));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb,
        lpFile: file.as_ptr(),
        lpDirectory: folder.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    if unsafe { ShellExecuteExW(&mut info) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn reveal(path: &[u8]) -> io::Result<()> {
    let check = |code: i32| if code < 0 { Err(io::Error::from_raw_os_error(code)) } else { Ok(()) };
    let mut item = null_mut();
    // SAFETY: đường dẫn kết thúc bằng 0; `item` nhận vùng nhớ do Windows cấp.
    check(unsafe { SHParseDisplayName(native(path).as_ptr(), null_mut(), &mut item, 0, null_mut()) })?;
    // SAFETY: `item` hợp lệ; không kèm danh sách con nghĩa là chọn chính nó trong thư mục cha.
    let code = unsafe { SHOpenFolderAndSelectItems(item, 0, null(), 0) };
    // SAFETY: `item` chỉ được trả lại một lần.
    unsafe { ILFree(item) };
    check(code)
}
