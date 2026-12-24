//! Win+Space, Win+S, phím Win từ một chương trình khác: QCsearch chạy ở tiến trình riêng, Notepad đang ở trên cùng.
#![cfg(windows)]
#![allow(unsafe_code)]

#[path = "keys/mod.rs"]
mod keys;

use std::process::{Child, Command};
use std::time::Duration;

use keys::*;
use qc_service::security::wide;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetForegroundWindow, SetForegroundWindow};

struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

#[test]
#[ignore = "cần Windows thật"]
fn it_opens_over_another_program_without_the_start_menu() {
    let _app = Program(Command::new(env!("CARGO_BIN_EXE_qcsearch")).arg("--run").spawn().unwrap());
    let w = Window::find("QCsearch.Window");
    std::thread::sleep(Duration::from_secs(1));
    w.wait_visible(true);
    let _other = Program(Command::new("notepad.exe").spawn().unwrap());
    // SAFETY: tên lớp kết thúc bằng 0; các hàm chỉ nhận handle.
    let other = unsafe {
        let find = || FindWindowW(wide("Notepad").as_ptr(), std::ptr::null());
        assert!(w.eventually(|| !find().is_null()), "Notepad không mở");
        // Vừa gửi phím thì mới được đổi cửa sổ trên cùng.
        press(&[0xE8]);
        SetForegroundWindow(find());
        find()
    };
    // SAFETY: không nhận tham số.
    let front = || unsafe { GetForegroundWindow() };
    assert!(w.eventually(|| front() == other), "Notepad không ở trên cùng");
    w.wait_visible(false);
    for round in 0..10 {
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write("chu");
        assert!(w.eventually(|| w.text() == "chu"), "vòng {round}: {}", w.text());
        // Menu Start mở ra thì ô nhập mất phím.
        std::thread::sleep(Duration::from_millis(300));
        assert!(w.has_focus(), "vòng {round}: mất phím sau khi nhả Win");
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(false);
        assert!(w.eventually(|| front() == other), "vòng {round}: không trả về Notepad");
    }
    for round in 0..10 {
        for keys in [&[VK_LWIN][..], &[VK_RWIN], &[VK_LWIN, VK_S]] {
            press(keys);
            w.wait_visible(true);
            w.wait_focus();
            write("chu");
            assert!(w.eventually(|| w.text() == "chu"), "vòng {round}, {keys:?}: {}", w.text());
            // Menu Start hay ô tìm kiếm của Windows mở ra thì ô nhập mất phím.
            std::thread::sleep(Duration::from_millis(300));
            assert!(w.has_focus(), "vòng {round}, {keys:?}: mất phím sau khi mở");
            press(keys);
            w.wait_visible(false);
            assert!(w.eventually(|| front() == other), "vòng {round}, {keys:?}: không trả về Notepad");
        }
    }
    // SAFETY: không nhận con trỏ.
    let held = |k: u16| unsafe { GetAsyncKeyState(i32::from(k)) < 0 };
    assert!(!held(VK_LWIN) && !held(VK_RWIN), "phím Win bị kẹt");
    // Tổ hợp khác vẫn của Windows: Win kèm phím khác, hay kèm Shift, không mở QCsearch.
    for keys in [&[VK_LWIN, VK_F24][..], &[VK_SHIFT, VK_LWIN], &[VK_LWIN, VK_SHIFT, VK_F24]] {
        press(keys);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!w.is_visible(), "{keys:?} không được mở QCsearch");
    }
}
