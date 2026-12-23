//! Cửa sổ thật với dịch vụ giả: bấm phím như người dùng rồi xem QCsearch định mở gì.
//! Các bài dùng chung bàn phím nên chạy lần lượt trong một bài.
#![cfg(windows)]
#![allow(unsafe_code)]

#[path = "../../qc-service/tests/common/mod.rs"]
mod common;
#[path = "keys/mod.rs"]
mod keys;

use std::sync::{Arc, mpsc};
use std::time::Duration;

use keys::*;
use qc_ntfs::win::Event;
use qc_service::pipe::listen;
use qc_service::security::{Permissions, Sid};
use qc_ui::app::{Options, run};
use qc_ui::apps::App;
use qc_ui::history::load;
use qc_ui::hotkey::Hotkey;
use qc_ui::view::Action;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const KHAC_BIET: &str = r"shell:AppsFolder\Khac.Biet";

#[test]
fn the_window_works_from_the_keyboard() {
    exit_on_panic();
    let id = std::process::id();
    let (pipe, class) = (format!(r"\\.\pipe\QCsearch-ui-{id}"), format!("QCsearch-thu-{id}"));
    let saved = std::env::temp_dir().join(format!("QCsearch-ls-{id}")).join("history.txt");
    let (stop, catalog) = (Arc::new(Event::new().unwrap()), common::catalog());
    let mine = Permissions::parse(&format!("D:P(A;;GA;;;{})", Sid::current().unwrap().as_str())).unwrap();
    let (tell, acted) = mpsc::channel();
    let options = Options {
        pipe: pipe.clone(),
        class: class.clone(),
        hotkey: Hotkey::AltSpace,
        tray: false,
        show: false,
        folders: Vec::new(),
        apps: || vec![App::new("Khác Biệt".into(), KHAC_BIET.into())],
        history: Some(saved.clone()),
        remember: true,
        act: Arc::new(move |a| {
            tell.send(a.clone()).unwrap();
            Ok(())
        }),
    };
    std::thread::scope(|s| {
        s.spawn(|| listen(&pipe, &mine, &catalog, &stop));
        let app = s.spawn(|| run(options));
        let next = || acted.recv_timeout(Duration::from_secs(5)).expect("không mở gì");
        let w = Window::find(&class);
        // Cửa sổ có trước, phím tắt đăng ký ngay sau đó.
        std::thread::sleep(Duration::from_millis(500));
        assert!(!w.is_visible(), "phải ẩn cho đến khi bấm phím tắt");

        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        let empty = w.height();

        // Gõ không dấu, thấy cả file có dấu; Enter mở file đầu tiên (mới sửa nhất).
        write("hoa don");
        w.wait_height(|h| h > empty);
        save_picture(&w, "ket-qua");
        press(&[VK_RETURN]);
        assert_eq!(next(), Action::Open(r"D:\Hóa đơn.pdf".into()));
        w.wait_visible(false);

        // Mở lại thì ô nhập trống; gõ rất nhanh rồi Enter ngay.
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        assert_eq!(w.text(), "");
        assert_eq!(w.height(), empty);
        write("hoa don ext:txt");
        press(&[VK_CONTROL, VK_RETURN]);
        assert_eq!(next(), Action::Reveal(r"C:\hoa don.txt".into()));
        w.wait_visible(false);

        // Mũi tên xuống, chữ có dấu, và phím Backspace như bộ gõ Telex gửi.
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write("hoa");
        press(&[VK_BACK]);
        press(&[VK_BACK]);
        write("óa");
        assert!(w.eventually(|| w.text() == "hóa"), "{}", w.text());
        w.wait_height(|h| h > empty);
        write(" ");
        press(&[VK_DOWN]);
        press(&[VK_UP]);
        press(&[VK_RETURN]);
        assert_eq!(next(), Action::Open(r"D:\Hóa đơn.pdf".into()), "đúng dấu phải đứng trước");
        w.wait_visible(false);

        // Esc xóa chữ, Esc lần nữa thì ẩn. Phím tắt cũng ẩn được.
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write("khac");
        w.wait_height(|h| h > empty);
        press(&[VK_ESCAPE]);
        w.wait_height(|h| h == empty);
        assert_eq!(w.text(), "");
        assert!(w.is_visible());
        press(&[VK_ESCAPE]);
        w.wait_visible(false);
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(false);

        // Ứng dụng đứng trên file; Ctrl+Shift+Enter mở bằng quyền admin.
        let open = || {
            press(&[VK_MENU, VK_SPACE]);
            w.wait_visible(true);
            w.wait_focus();
        };
        open();
        write("khac");
        w.wait_height(|h| h > empty);
        save_picture(&w, "ung-dung");
        press(&[VK_RETURN]);
        assert_eq!(next(), Action::Open(KHAC_BIET.into()));
        w.wait_visible(false);
        open();
        write("kb");
        w.wait_height(|h| h > empty);
        press(&[VK_CONTROL, VK_SHIFT, VK_RETURN]);
        assert_eq!(next(), Action::RunAsAdmin(KHAC_BIET.into()));
        w.wait_visible(false);

        // Mũi tên lên khi ô trống: xem lại lịch sử, xóa một mục, mở lại một mục.
        open();
        press(&[VK_UP]);
        w.wait_height(|h| h > empty);
        save_picture(&w, "lich-su");
        // Mới nhất trước: Khác Biệt, "kb", "khac", rồi Hóa đơn.pdf. Cùng giây thì mục đã mở đứng trước.
        press(&[VK_DELETE]);
        press(&[VK_ESCAPE]);
        w.wait_height(|h| h == empty);
        assert!(w.is_visible(), "Esc lần đầu chỉ thôi xem lịch sử");
        press(&[VK_ESCAPE]);
        w.wait_visible(false);
        assert!(w.eventually(|| load(&saved).boost(KHAC_BIET.as_bytes(), 0) == 0), "mục đã xóa vẫn còn trong file");
        assert!(load(&saved).boost(r"D:\Hóa đơn.pdf".as_bytes(), 0) > 0);

        // Dịch vụ tắt: Enter đề nghị khởi động lại.
        stop.set();
        std::thread::sleep(Duration::from_millis(300));
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write("hoa");
        press(&[VK_RETURN]);
        assert_eq!(next(), Action::StartService);

        w.quit();
        app.join().unwrap().unwrap();
        assert!(acted.try_recv().is_err(), "mở thừa");
        std::fs::remove_dir_all(saved.parent().unwrap()).unwrap();
    });
}
