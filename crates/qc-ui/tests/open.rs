//! Mở file thật bằng Windows.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use qc_core::text::wtf8_from_utf16;
use qc_ui::open::act;
use qc_ui::view::Action;

fn folder(name: &str) -> PathBuf {
    let f = std::env::temp_dir().join(format!("QCsearch mở {} {name}", std::process::id()));
    std::fs::create_dir_all(&f).unwrap();
    f
}

fn bytes(p: &std::path::Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    wtf8_from_utf16(&p.as_os_str().encode_wide().collect::<Vec<_>>())
}

fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while !f() {
        if started.elapsed() > Duration::from_secs(20) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Tên có dấu, dấu cách và ký tự đặc biệt của dòng lệnh; thư mục làm việc là thư mục chứa file.
#[test]
fn a_file_opens_with_its_own_program_in_its_own_folder() {
    let folder = folder("a");
    let file = folder.join("Hóa đơn & (1) ^.cmd");
    std::fs::write(&file, "@echo ok> xong.txt\r\n").unwrap();
    act(&Action::Open(bytes(&file))).unwrap();
    let done = folder.join("xong.txt");
    assert!(eventually(|| done.exists()), "file không được chạy");
    std::thread::sleep(Duration::from_millis(500));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_missing_file_is_an_error() {
    let missing = folder("b").join("khong co.txt");
    assert!(act(&Action::Open(bytes(&missing))).is_err());
    assert!(act(&Action::Reveal(bytes(&missing))).is_err());
    std::fs::remove_dir(missing.parent().unwrap()).unwrap();
}

#[test]
#[ignore = "cần Windows thật"]
fn the_folder_opens_in_explorer() {
    use qc_service::security::wide;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
    let file = folder("c").join("Hóa đơn.txt");
    std::fs::write(&file, "x").unwrap();
    act(&Action::Reveal(bytes(&file))).unwrap();
    let mut window = std::ptr::null_mut();
    // SAFETY: tên lớp kết thúc bằng 0.
    let ok = eventually(|| {
        window = unsafe { FindWindowW(wide("CabinetWClass").as_ptr(), std::ptr::null()) };
        !window.is_null()
    });
    assert!(ok, "không thấy cửa sổ thư mục");
    // SAFETY: tin nhắn không mang con trỏ.
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
}
