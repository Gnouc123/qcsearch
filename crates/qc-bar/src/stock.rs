//! Ẩn taskbar của Windows, và trả lại đúng như cũ. Không đụng gì bên trong Explorer: chỉ đặt "tự ẩn" bằng lời gọi
//! chính thức rồi ẩn cửa sổ. Trạng thái cũ được ghi ra đĩa trước khi đổi, nên chương trình khác cũng trả lại được.
#![allow(unsafe_code)]

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use qc_look::window::{all_of_class, is_visible, owner_of, program_of};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNA, ShowWindowAsync};

use crate::place_files;

/// Chính tiến trình này đang giữ taskbar ở trạng thái ẩn.
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Các thanh của Explorer; thanh ở màn hình chính đứng trước.
pub fn taskbars() -> Vec<HWND> {
    let all = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"].into_iter().flat_map(all_of_class);
    all.filter(|w| program_of(owner_of(*w).1).eq_ignore_ascii_case("explorer.exe")).collect()
}

fn ask(what: u32, state: u32) -> u32 {
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, lParam: state as isize, ..Default::default() };
    // SAFETY: `data` đã khai đúng cỡ và sống hết lời gọi.
    unsafe { SHAppBarMessage(what, &mut data) as u32 }
}

/// Ẩn taskbar. Không ghi được trạng thái cũ thì không ẩn.
pub fn hide() -> io::Result<()> {
    let file = place_files::stock().ok_or_else(|| io::Error::other("không có chỗ ghi trạng thái taskbar"))?;
    // File còn đó nghĩa là lần trước chưa kịp trả: trạng thái hiện giờ là của ta, không phải của người dùng.
    if !file.exists() {
        std::fs::write(&file, ask(ABM_GETSTATE, 0).to_string())?;
    }
    HIDDEN.store(true, Ordering::SeqCst);
    // "Tự ẩn" để Explorer trả chỗ của taskbar cho các cửa sổ phóng to.
    ask(ABM_SETSTATE, ABS_AUTOHIDE);
    hide_again();
    Ok(())
}

/// Windows đôi khi tự cho taskbar hiện lại. Trả về số thanh vừa phải ẩn.
pub fn hide_again() -> usize {
    if !HIDDEN.load(Ordering::SeqCst) {
        return 0;
    }
    let shown: Vec<HWND> = taskbars().into_iter().filter(|w| is_visible(*w)).collect();
    for w in &shown {
        // SAFETY: handle sai thì hàm chỉ báo lỗi; không chờ Explorer.
        unsafe { ShowWindowAsync(*w, SW_HIDE) };
    }
    shown.len()
}

/// Cho mọi thanh của Explorer hiện lại, chờ đến khi chắc chắn. Lệnh ẩn gửi trước đó có thể chưa được Explorer làm
/// tới, nên "đang hiện" chưa đủ tin: gửi lệnh hiện cho cả thanh đang hiện, để nó xếp sau lệnh ẩn.
fn show() -> bool {
    const STEP: Duration = Duration::from_millis(50);
    let mut calm = 0;
    for _ in 0..40 {
        let bars = taskbars();
        for w in &bars {
            if calm == 0 || !is_visible(*w) {
                calm = 0;
                // SAFETY: handle sai thì hàm chỉ báo lỗi; không chờ Explorer.
                unsafe { ShowWindowAsync(*w, SW_SHOWNA) };
            }
        }
        std::thread::sleep(STEP);
        if bars.iter().all(|w| is_visible(*w)) {
            calm += 1;
        }
        if calm == 4 {
            return true;
        }
    }
    false
}

/// Trả taskbar về như trước khi ẩn. Gọi lúc nào cũng được, kể cả khi chưa từng ẩn.
pub fn restore() {
    HIDDEN.store(false, Ordering::SeqCst);
    let file = place_files::stock();
    let old = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let shown = show();
    if let Some(old) = old {
        // File hỏng thì coi như taskbar luôn hiện, là mặc định của Windows.
        ask(ABM_SETSTATE, old.trim().parse().unwrap_or(0) & 3);
        // Chưa hiện được thì giữ file, để lần gọi sau còn biết phải trả gì.
        if let Some(file) = file.filter(|_| shown) {
            _ = std::fs::remove_file(file);
        }
    }
}
