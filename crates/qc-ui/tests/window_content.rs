//! Tìm trong nội dung từ cửa sổ thật, với file thật trong thư mục tạm.
#![cfg(windows)]
#![allow(unsafe_code)]

#[path = "common/mod.rs"]
mod common;
#[path = "keys/mod.rs"]
mod keys;

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use keys::*;
use qc_core::index::{Index, NewEntry};
use qc_ntfs::live::VolumeIndex;
use qc_ntfs::map::FileMap;
use qc_ntfs::win::Event;
use qc_service::catalog::Catalog;
use qc_service::pipe::listen;
use qc_service::security::{Permissions, Sid};
use qc_ui::app::{Options, run};
use qc_ui::hotkey::Hotkey;
use qc_ui::settings::Choices;
use qc_ui::view::Action;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

/// Chiều cao một dòng ở 96 DPI.
const ROW: i32 = 48;

/// Chỉ mục chỉ có `folder` và các file trong đó.
fn catalog(folder: &Path, files: &[&str]) -> Catalog {
    let text = folder.to_str().unwrap();
    let mut parts = text.split('\\');
    let drive = parts.next().unwrap();
    let c = Catalog::new(drive.chars().next());
    let mut ix = Index::new();
    let mut at = ix.add_root(drive).unwrap();
    for part in parts {
        let entry = NewEntry { parent: Some(at), name: part.as_bytes(), is_dir: true, size: 0, mtime: 0 };
        at = ix.add(entry).unwrap();
    }
    for (i, name) in files.iter().enumerate() {
        let mtime = 1_790_000_000 - i as u32;
        ix.add(NewEntry { parent: Some(at), name: name.as_bytes(), is_dir: false, size: 5, mtime }).unwrap();
    }
    c.drives[0].publish(Arc::new(Mutex::new(VolumeIndex::new(ix, FileMap::default()))));
    c
}

#[test]
fn words_inside_files_are_found_from_the_keyboard() {
    exit_on_panic();
    let id = std::process::id();
    let folder = std::env::temp_dir().canonicalize().unwrap().join(format!("QCsearch-nd-{id}"));
    // Bỏ tiền tố `\\\\?\\` cho giống đường dẫn trong chỉ mục.
    let folder = Path::new(folder.to_str().unwrap().trim_start_matches(r"\\?\")).to_owned();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("Biên bản.txt"), "Phiếu xuất kho ngày 12, số lô 42, hết hạn cuối năm").unwrap();
    std::fs::write(folder.join("Hợp đồng.docx"), common::docx("Điều 3. Giao nhận theo số lô 42 đã ghi")).unwrap();
    std::fs::write(folder.join("Ghi chú.txt"), "Kiểm lại số lô 42").unwrap();
    std::fs::write(folder.join("khac.txt"), "không liên quan").unwrap();

    let (pipe, class) = (format!(r"\\.\pipe\QCsearch-nd-{id}"), format!("QCsearch-nd-{id}"));
    let stop = Arc::new(Event::new().unwrap());
    let catalog = catalog(&folder, &["Biên bản.txt", "Hợp đồng.docx", "Ghi chú.txt", "khac.txt"]);
    let mine = Permissions::parse(&format!("D:P(A;;GA;;;{})", Sid::current().unwrap().as_str())).unwrap();
    let (tell, acted) = mpsc::channel();
    let options = Options {
        pipe: pipe.clone(),
        class: class.clone(),
        choices: Choices { hotkey: Hotkey::AltSpace, ..Choices::default() },
        save: Arc::new(|_| Ok(())),
        show: false,
        folders: vec![folder.to_str().unwrap().into()],
        apps: Vec::new,
        dictionary: None,
        suggest: |_, _| Vec::new(),
        history: None,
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
        std::thread::sleep(Duration::from_millis(500));
        let open = || {
            press(&[VK_MENU, VK_SPACE]);
            w.wait_visible(true);
            w.wait_focus();
        };
        let expected = ["Biên bản.txt", "Hợp đồng.docx", "Ghi chú.txt"]
            .map(|n| folder.join(n).to_str().unwrap().as_bytes().to_vec());
        open();
        let empty = w.height();

        // Mục Tất cả: không có tên file nào khớp, nhưng ba file có chữ này bên trong tự hiện ra.
        write("số lô 42");
        w.wait_height(|h| h >= empty + 4 * ROW);
        save_picture(&w, "tat-ca");
        press(&[VK_RETURN]);
        let Action::Open(path) = next() else { panic!() };
        assert!(expected.contains(&path));
        w.wait_visible(false);

        // Chọn mục Trong file bằng phím Tab; chữ trong ô nhập giữ nguyên.
        open();
        write("số lô 42");
        for _ in 0..7 {
            press(&[VK_TAB]);
        }
        w.wait_height(|h| h == empty + 3 * ROW);
        assert_eq!(w.text(), "số lô 42");
        save_picture(&w, "noi-dung");
        press(&[VK_DOWN]);
        press(&[VK_CONTROL, VK_RETURN]);
        let Action::Reveal(path) = next() else { panic!() };
        assert!(expected.contains(&path));
        w.wait_visible(false);

        // Gõ thẳng, không dấu, không ngoặc kép, kèm bộ lọc.
        open();
        assert_eq!(w.text(), "");
        write("nd:so lo ext:docx");
        w.wait_height(|h| h > empty);
        press(&[VK_RETURN]);
        assert_eq!(next(), Action::Open(expected[1].clone()));
        w.wait_visible(false);

        stop.set();
        w.quit();
        app.join().unwrap().unwrap();
    });
    std::fs::remove_dir_all(&folder).unwrap();
}
