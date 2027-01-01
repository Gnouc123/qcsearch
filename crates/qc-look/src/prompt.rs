//! Hộp hỏi một dòng chữ, ví dụ tên nhóm hoặc mật khẩu Wi-Fi.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::window::wide;

pub const TEXT: i32 = 100;
const LONGEST: usize = 64;

/// Chữ đang có, rồi chữ người dùng nhập.
struct Answer(String);

/// Một phần tử của khuôn hộp thoại: kiểu, khung, mã, lớp có sẵn của Windows, chữ.
fn item(out: &mut Vec<u16>, style: u32, [x, y, w, h]: [u16; 4], id: i32, class: u16, text: &str) {
    // Mỗi phần tử phải bắt đầu ở địa chỉ chia hết cho 4.
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let style = style | WS_CHILD | WS_VISIBLE;
    out.extend([style as u16, (style >> 16) as u16, 0, 0, x, y, w, h, id as u16, 0xFFFF, class]);
    out.extend(wide(text));
    out.push(0);
}

/// Khuôn theo định dạng DLGTEMPLATE của Windows. Kích thước tính theo cỡ chữ nên tự hợp với độ phóng màn hình.
fn template(title: &str, save: &str, secret: bool) -> Vec<u16> {
    const BUTTON: u16 = 0x80;
    const EDIT: u16 = 0x81;
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_SETFONT | DS_MODALFRAME | DS_CENTER | DS_SETFOREGROUND) as u32;
    let extra = WS_EX_TOPMOST;
    let mut out = vec![style as u16, (style >> 16) as u16, extra as u16, (extra >> 16) as u16];
    out.extend([3, 0, 0, 200, 54, 0, 0]);
    out.extend(wide(title));
    out.push(9);
    out.extend(wide("Segoe UI"));
    let edit = (ES_AUTOHSCROLL | if secret { ES_PASSWORD } else { 0 }) as u32;
    item(&mut out, WS_TABSTOP | WS_BORDER | edit, [8, 8, 184, 14], TEXT, EDIT, "");
    item(&mut out, WS_TABSTOP | BS_DEFPUSHBUTTON as u32, [88, 32, 50, 14], IDOK, BUTTON, save);
    item(&mut out, WS_TABSTOP | BS_PUSHBUTTON as u32, [142, 32, 50, 14], IDCANCEL, BUTTON, "Hủy");
    out
}

/// Hỏi một dòng chữ, sửa từ `initial`. `None` nếu bấm Hủy hoặc để trống.
pub fn ask(title: &str, initial: &str) -> Option<String> {
    let text = show(template(title, "Lưu", false), initial)?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// Hỏi mật khẩu; chữ nhập vào không hiện ra và được giữ nguyên từng ký tự.
pub fn ask_secret(title: &str, button: &str) -> Option<String> {
    show(template(title, button, true), "").filter(|t| !t.is_empty())
}

fn show(template: Vec<u16>, initial: &str) -> Option<String> {
    // Windows đòi khuôn nằm ở địa chỉ chia hết cho 4.
    let aligned: Vec<u32> =
        template.chunks(2).map(|c| u32::from(c[0]) | u32::from(c.get(1).copied().unwrap_or(0)) << 16).collect();
    let mut answer = Answer(initial.to_owned());
    // SAFETY: khuôn đúng định dạng và sống hết lời gọi; `answer` sống đến khi hộp đóng, chỉ `proc` dùng nó.
    let done = unsafe {
        let data = (&raw mut answer) as isize;
        DialogBoxIndirectParamW(GetModuleHandleW(null()), aligned.as_ptr().cast(), null_mut(), Some(proc), data)
    };
    (done == IDOK as isize).then_some(answer.0)
}

unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> isize {
    match message {
        WM_INITDIALOG => {
            // SAFETY: `l` là con trỏ tới `Answer` do `ask` đưa, còn sống đến khi hộp đóng.
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, l);
                SendDlgItemMessageW(window, TEXT, EM_SETLIMITTEXT, LONGEST, 0);
                SetDlgItemTextW(window, TEXT, wide(&(*(l as *const Answer)).0).as_ptr());
            }
            // Windows tự đặt con trỏ vào ô chữ và bôi đen chữ cũ.
            1
        }
        WM_COMMAND if [IDOK, IDCANCEL].contains(&((w & 0xFFFF) as i32)) => {
            let mut buf = [0u16; LONGEST + 1];
            // SAFETY: bộ đệm dài đúng như đã báo; con trỏ như trên.
            unsafe {
                let n = GetDlgItemTextW(window, TEXT, buf.as_mut_ptr(), buf.len() as i32);
                if let Some(answer) = (GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Answer).as_mut() {
                    answer.0 = String::from_utf16_lossy(&buf[..n as usize]);
                }
                EndDialog(window, (w & 0xFFFF) as isize);
            }
            1
        }
        _ => 0,
    }
}
