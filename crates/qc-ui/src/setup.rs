//! Cài và gỡ, hỏi bằng hộp thoại. Phần cần quyền admin do `qcsearch-svc.exe` làm.
#![allow(unsafe_code)]

use std::io;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use qc_service::security::{Sid, is_elevated, wide};
use qc_service::setup::{program_folder, run_elevated, windows_folder};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetShellWindow, GetWindowThreadProcessId, IDYES, MB_ICONERROR,
    MB_ICONINFORMATION, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW, PostMessageW,
    RegisterWindowMessageW,
};

use crate::app::{QUIT, SHOW};
use crate::content::store::Store;
use crate::open::{SERVICE_PROGRAM, is_code, run};
use crate::{bar, pins, settings};

pub const CLASS: &str = "QCsearch.Window";
const PROGRAM: &str = "qcsearch.exe";

/// Chương trình nhận dạng chữ trong ảnh, nằm cạnh chương trình này.
pub fn picture_program() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(qc_service::setup::PICTURES))
}

/// Hỏi có hay không.
pub fn ask(question: &str) -> bool {
    ask_over(null_mut(), question)
}

/// Như [`ask`], chặn cửa sổ `owner` cho đến khi trả lời.
pub fn ask_over(owner: HWND, question: &str) -> bool {
    message_box(owner, question, MB_YESNO | MB_ICONQUESTION) == IDYES
}

fn dialog(text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    message_box(null_mut(), text, style)
}

fn message_box(owner: HWND, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    // SAFETY: hai chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("QCsearch").as_ptr(), style | MB_SETFOREGROUND) }
}

pub fn show_error(text: &str) {
    dialog(text, MB_ICONERROR);
}

pub fn installed_program() -> io::Result<PathBuf> {
    Ok(program_folder()?.join(PROGRAM))
}

pub fn is_installed_copy() -> io::Result<bool> {
    let installed = installed_program()?;
    Ok(installed.exists() && installed.canonicalize()? == std::env::current_exe()?.canonicalize()?)
}

/// Gửi tin nhắn cho QCsearch đang chạy. Trả về mã tiến trình của nó.
fn tell_running(message: &str) -> Option<u32> {
    // SAFETY: các chuỗi kết thúc bằng 0; tin nhắn không mang con trỏ.
    unsafe {
        let window = FindWindowW(wide(CLASS).as_ptr(), null());
        if window.is_null() {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        // Để cửa sổ kia được phép nhảy lên trước.
        AllowSetForegroundWindow(process);
        PostMessageW(window, RegisterWindowMessageW(wide(message).as_ptr()), 0, 0);
        Some(process)
    }
}

/// Nếu QCsearch đang chạy thì gọi nó hiện lên.
pub fn show_running() -> bool {
    tell_running(SHOW).is_some()
}

fn quit_running() {
    let Some(process) = tell_running(QUIT) else { return };
    // SAFETY: handle được kiểm tra trước khi dùng và đóng đúng một lần.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if !handle.is_null() {
            WaitForSingleObject(handle, 5000);
            CloseHandle(handle);
        }
    }
}

fn same_content(a: &Path, b: &Path) -> bool {
    matches!((std::fs::read(a), std::fs::read(b)), (Ok(a), Ok(b)) if a == b)
}

/// Mở bản đã cài, không để nó thừa hưởng quyền admin nếu bản này đang có.
fn launch_installed() -> io::Result<()> {
    if !is_elevated()? {
        std::process::Command::new(installed_program()?).current_dir(program_folder()?).spawn()?;
        return Ok(());
    }
    // SAFETY: không nhận con trỏ.
    if unsafe { GetShellWindow() }.is_null() {
        dialog("Đã cài xong. QCsearch sẽ tự mở sau khi bạn đăng xuất rồi đăng nhập lại.", MB_ICONINFORMATION);
        return Ok(());
    }
    // Giữ explorer.exe ở đây: nó chạy bằng quyền thường nên là cách đơn giản để bỏ quyền admin.
    std::process::Command::new(windows_folder()?.join("explorer.exe")).arg(installed_program()?).spawn()?;
    Ok(())
}

/// Người dùng mở file vừa tải về.
pub fn install() -> io::Result<()> {
    let this = std::env::current_exe()?;
    if same_content(&this, &installed_program()?) {
        return if show_running() { Ok(()) } else { launch_installed() };
    }
    let service = this.with_file_name(SERVICE_PROGRAM);
    if !service.exists() {
        show_error(
            "Không thấy file qcsearch-svc.exe bên cạnh.\n\n\
             Hãy bấm chuột phải vào file .zip, chọn \"Giải nén tất cả\" (Extract All), rồi mở qcsearch.exe trong thư mục vừa giải nén.",
        );
        return Ok(());
    }
    let question = format!(
        "Cài QCsearch {} vào máy này?\nTác giả: {}\n\n\
         • Windows sẽ hỏi quyền admin một lần.\n\
         • QCsearch chỉ đọc ổ đĩa, không sửa hay xóa file của bạn.\n\
         • QCsearch tự chạy khi mở máy (tắt được trong Cài đặt).\n\
         • Lưu ý: ai dùng tài khoản Windows này đều tìm thấy tên mọi file trên ổ, kể cả file họ không có quyền mở.",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_AUTHORS")
    );
    if !ask(&question) {
        return Ok(());
    }
    quit_running();
    // Thanh đang mở thì đóng, để chép được bản mới; QCsearch mở lên sẽ mở lại nó.
    bar::close_in(&program_folder()?)?;
    match run_elevated(&service, &format!("--install {}", Sid::current()?.as_str())).and_then(run) {
        Err(e) if is_code(&e, ERROR_CANCELLED) => return Ok(()),
        other => other?,
    }
    settings::start_with_windows(Some(&installed_program()?))?;
    launch_installed()
}

/// Trả về `true` nếu đã gỡ và chương trình nên thoát.
pub fn uninstall() -> io::Result<bool> {
    let question = "Gỡ QCsearch khỏi máy?\n\nSẽ xóa chương trình, dịch vụ, dữ liệu tìm kiếm và cài đặt. \
                    File của bạn không bị đụng tới.";
    if !ask(question) {
        return Ok(false);
    }
    // Trả taskbar Windows trước, khi chương trình trả nó vẫn còn.
    bar::close_in(&program_folder()?)?;
    // Còn khai người canh làm giao diện mà file đã bị gỡ thì lần đăng nhập sau chỉ thấy màn hình đen.
    qc_look::startup::forget_shell();
    match run_elevated(&program_folder()?.join(SERVICE_PROGRAM), "--uninstall").and_then(run) {
        Err(e) if is_code(&e, ERROR_CANCELLED) => return Ok(false),
        other => other?,
    }
    settings::forget()?;
    if let Some(file) = settings::picture_file() {
        // Tạo lại được từ ảnh nên không cần hỏi.
        _ = std::fs::remove_file(file);
    }
    if let Some(file) = settings::document_file() {
        _ = Store::new(file).forget();
    }
    settings::remove_empty_folder();
    if let Some(file) = settings::history_file() {
        let mut kept = vec![file.clone()];
        kept.extend(pins::files(&settings::pin_file(&file)));
        kept.retain(|f| f.exists());
        let question = "Xóa luôn lịch sử tìm kiếm và bảng ghim của QCsearch?\n\n\
                        Chọn No nếu bạn định cài lại và muốn giữ chúng.";
        if !kept.is_empty() && ask(question) {
            for f in &kept {
                std::fs::remove_file(f)?;
            }
            if let Some(folder) = file.parent() {
                // Thư mục còn thứ khác thì để nguyên.
                _ = std::fs::remove_dir(folder);
            }
        }
    }
    dialog("Đã gỡ QCsearch. Vài file còn lại sẽ tự mất khi khởi động lại máy.", MB_ICONINFORMATION);
    Ok(true)
}
