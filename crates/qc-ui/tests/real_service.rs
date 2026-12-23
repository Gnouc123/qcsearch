//! Đo cửa sổ với dịch vụ đã cài và dữ liệu thật (SPEC mục 3).
#![cfg(windows)]

#[path = "common/mod.rs"]
mod common;
#[path = "keys/mod.rs"]
mod keys;

use std::sync::Arc;
use std::time::{Duration, Instant};

use keys::*;
use qc_service::pipe::PIPE_NAME;
use qc_ui::app::{Options, run};
use qc_ui::hotkey::Hotkey;
use qc_ui::settings;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

const ROUNDS: usize = 40;

fn report(what: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    println!(
        "{what}: p50 {:.1} ms, p95 {:.1} ms, chậm nhất {:.1} ms ({} lần)",
        ms(times[times.len() / 2]),
        ms(p95),
        ms(times[times.len() - 1]),
        times.len()
    );
}

#[test]
#[ignore = "cần dịch vụ đã cài trên Windows thật"]
fn measure() {
    exit_on_panic();
    let class = format!("QCsearch-do-{}", std::process::id());
    let options = Options {
        pipe: PIPE_NAME.into(),
        class: class.clone(),
        hotkey: Hotkey::WinSpace,
        tray: false,
        show: false,
        folders: settings::usual_folders(),
        apps: Vec::new,
        history: None,
        remember: true,
        act: Arc::new(|_| Ok(())),
    };
    let app = std::thread::spawn(|| run(options));
    let w = Window::find(&class);
    std::thread::sleep(Duration::from_secs(1));
    let mut shown = Vec::new();
    for first in ["a", "h", "e", "1"] {
        let mut answered = Vec::new();
        for _ in 0..ROUNDS {
            let started = Instant::now();
            press(&[VK_LWIN, VK_SPACE]);
            w.wait_visible(true);
            w.wait_focus();
            shown.push(started.elapsed());
            let empty = w.height();
            std::thread::sleep(Duration::from_millis(30));
            let started = Instant::now();
            write(first);
            w.wait_height(|h| h > empty);
            answered.push(started.elapsed());
            press(&[VK_LWIN, VK_SPACE]);
            w.wait_visible(false);
        }
        report(&format!("Gõ `{first}` đến khi danh sách hiện"), answered);
    }
    report("Win+Space đến khi gõ được", shown);
    for (text, name) in [("windows update", "tim"), ("loai:anh size:>100kb", "loc"), ("size:abc", "loi"), ("", "trong")]
    {
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write(text);
        save_picture(&w, name);
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(false);
    }
    content(&w);
    w.quit();
    app.join().unwrap().unwrap();
}

/// Tìm nội dung trên file thật trong Documents, rồi xem nó có làm chậm việc tìm tên file không.
fn content(w: &Window) {
    const EACH: usize = 200;
    let folder = std::path::Path::new(&settings::usual_folders()[1]).join("QCsearch-thu");
    std::fs::create_dir_all(&folder).unwrap();
    let filler = "Công ty giao nhận hàng hóa theo biên bản. ".repeat(500);
    for i in 0..EACH {
        std::fs::write(folder.join(format!("ghi chu {i}.txt")), &filler).unwrap();
        std::fs::write(folder.join(format!("hop dong {i}.docx")), common::docx(&filler)).unwrap();
        std::fs::write(folder.join(format!("phieu {i}.pdf")), common::pdf("Phiếu xuất kho thông thường")).unwrap();
    }
    std::fs::write(folder.join("Biên bản.txt"), format!("{filler} số lô QC42 {filler}")).unwrap();
    std::fs::write(folder.join("Hợp đồng.docx"), common::docx(&format!("{filler} số lô QC42 {filler}"))).unwrap();
    std::fs::write(folder.join("Phiếu.pdf"), common::pdf("Phiếu xuất kho, số lô QC42")).unwrap();
    // Chờ dịch vụ biết các file mới.
    std::thread::sleep(Duration::from_secs(2));

    let open = || {
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
    };
    let close = || {
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(false);
    };
    for kind in ["txt", "docx", "pdf"] {
        open();
        let empty = w.height();
        let started = Instant::now();
        write(&format!("nd:\"số lô QC42\" ext:{kind}"));
        w.wait_height(|h| h > empty);
        println!("Tìm nội dung {} file {kind}: thấy sau {} ms", EACH + 1, started.elapsed().as_millis());
        close();
    }
    open();
    let empty = w.height();
    write("nd:\"số lô QC42\"");
    w.wait_height(|h| h > empty);
    std::thread::sleep(Duration::from_secs(4));
    save_picture(w, "noi-dung-that");
    close();

    let mut answered = Vec::new();
    for i in 0..ROUNDS / 2 {
        open();
        let empty = w.height();
        // Chữ không có ở đâu, nên việc đọc vẫn đang chạy khi gõ tiếp.
        write("nd:khongcochunaynhe path:C:\\");
        std::thread::sleep(Duration::from_millis(800));
        if i == 0 {
            save_picture(w, "dang-doc");
        }
        press(&[VK_ESCAPE]);
        w.wait_height(|h| h == empty);
        let started = Instant::now();
        write("h");
        w.wait_height(|h| h > empty);
        answered.push(started.elapsed());
        close();
    }
    report("Gõ `h` ngay sau khi đang đọc nội dung cả ổ C", answered);
    std::fs::remove_dir_all(&folder).unwrap();
}
