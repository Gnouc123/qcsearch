//! Đo cửa sổ với dịch vụ đã cài và dữ liệu thật (SPEC mục 3).
#![cfg(windows)]

#[path = "common/mod.rs"]
mod common;
#[path = "keys/mod.rs"]
mod keys;

use std::sync::Arc;
use std::time::{Duration, Instant};

use keys::*;
use qc_core::protocol::{Answer, Ask, DriveState, DriveStatus, Request, Scope};
use qc_service::pipe::{Client, PIPE_NAME};
use qc_ui::app::{Options, SETTINGS, run};
use qc_ui::dialog::{self, CLASS_SUFFIX, DRIVE};
use qc_ui::history::{History, Item};
use qc_ui::hotkey::Hotkey;
use qc_ui::settings::Choices;
use qc_ui::{settings, setup, start_menu, web};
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
        choices: Choices { hotkey: Hotkey::WinSpace, ..Choices::default() },
        save: Arc::new(|_| Ok(())),
        show: false,
        folders: settings::usual_folders(),
        apps: Vec::new,
        dictionary: None,
        suggest: |_, _| Vec::new(),
        history: None,
        pictures: None,
        pdf_reader: env!("CARGO_BIN_EXE_qcsearch").into(),
        act: Arc::new(|_| Ok(())),
    };
    let app = std::thread::spawn(|| run(options));
    let w = Window::find(&class);
    std::thread::sleep(Duration::from_secs(1));
    let (mut shown, mut seen) = (Vec::new(), Vec::new());
    for first in ["a", "h", "e", "1"] {
        let mut answered = Vec::new();
        for _ in 0..ROUNDS {
            let started = Instant::now();
            press(&[VK_LWIN, VK_SPACE]);
            w.wait_visible(true);
            w.wait_focus();
            shown.push(started.elapsed());
            w.wait_shown();
            seen.push(started.elapsed());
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
    report("Win+Space đến khi thấy cửa sổ", seen);
    // Phần của Windows trong các số trên: từ lúc gửi phím đến khi chữ vào ô nhập.
    let mut typed = Vec::new();
    for _ in 0..ROUNDS {
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        std::thread::sleep(Duration::from_millis(30));
        let started = Instant::now();
        write("a");
        assert!(w.eventually(|| w.text() == "a"));
        typed.push(started.elapsed());
        press(&[VK_LWIN, VK_SPACE]);
        w.wait_visible(false);
    }
    report("Gõ `a` đến khi chữ vào ô nhập", typed);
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
    with_real_apps();
}

/// Tắt, bật và loại trừ trên ổ thử của `scripts/thu-tren-windows.ps1`.
#[test]
#[ignore = "cần dịch vụ đã cài trên Windows thật"]
fn drives_can_be_switched_off_and_folders_excluded() {
    exit_on_panic();
    let letter = std::env::var("QC_TEST_DRIVE").expect("thiếu QC_TEST_DRIVE").chars().next().unwrap();
    let client = Client::connect(PIPE_NAME).unwrap();
    let ask = |body| {
        client.send(&Request { id: 7, body }).unwrap();
        client.receive().unwrap().body
    };
    let set = |scope: Scope| {
        let Answer::Scope { scope: now, problem } = ask(Ask::Scope(Some(scope.clone()))) else { panic!("sai loại") };
        assert_eq!((now, problem.as_str()), (scope, ""));
    };
    let wait = |what: &str, want: &dyn Fn(&DriveStatus) -> bool| {
        let started = Instant::now();
        loop {
            let Answer::Status(drives) = ask(Ask::Status) else { panic!("sai loại") };
            let d = drives.iter().find(|d| d.letter == letter).expect("không thấy ổ thử");
            if want(d) {
                println!("{what}: sau {} ms", started.elapsed().as_millis());
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "{what}: {d:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let count = || {
        let text = "QCSEARCH-O-THU".to_owned();
        let Answer::Files { hits, .. } = ask(Ask::Search { limit: 50, utc_offset: 0, text }) else {
            panic!("sai loại")
        };
        hits.iter().filter(|h| h.path.starts_with(format!("{letter}:").as_bytes())).count()
    };
    let inside = format!(r"{letter}:\Loại trừ");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(format!(r"{inside}\QCSEARCH-O-THU 2.txt"), "").unwrap();
    let started = Instant::now();
    while count() != 2 {
        assert!(started.elapsed() < Duration::from_secs(20), "chưa thấy file mới");
        std::thread::sleep(Duration::from_millis(50));
    }
    set(Scope { off: Vec::new(), excluded: vec![inside] });
    assert_eq!(count(), 1, "file trong thư mục loại trừ vẫn hiện");
    set(Scope { off: vec![letter], excluded: Vec::new() });
    wait("Tắt một ổ", &|d| d.state == DriveState::Off && d.entries == 0);
    assert_eq!(count(), 0);
    set(Scope::default());
    wait("Bật lại ổ đó", &|d| d.state == DriveState::Ready);
    assert_eq!(count(), 2);
}

/// Cửa sổ Cài đặt của chính bản đã cài, hỏi dịch vụ thật. Chỉ xem, không bấm Lưu.
#[test]
#[ignore = "cần dịch vụ đã cài trên Windows thật"]
fn the_installed_app_shows_its_settings() {
    exit_on_panic();
    let program = std::path::Path::new(&std::env::var("ProgramFiles").unwrap()).join(r"QCsearch\qcsearch.exe");
    let mut app = std::process::Command::new(program).arg("--startup").spawn().unwrap();
    let w = Window::find(setup::CLASS);
    w.tell(SETTINGS);
    let d = Window::find(&format!("{}{CLASS_SUFFIX}", setup::CLASS));
    let ready = || d.item(DRIVE + i32::from(b'C')).is_some() && d.item(dialog::CLOSE).is_some();
    assert!(d.eventually(ready), "chưa hiện các ổ");
    assert!(d.is_checked(DRIVE + i32::from(b'C')));
    save_picture(&d, "cai-dat");
    w.quit();
    assert!(app.wait().unwrap().success());
}

/// Ứng dụng thật của máy, và lịch sử có cả ứng dụng, file, câu đã tìm. Tách khỏi phần đo ở trên vì ứng dụng
/// hiện ngay khi gõ, che mất lúc dịch vụ trả lời.
fn with_real_apps() {
    let id = std::process::id();
    let folder = std::env::temp_dir().join(format!("QCsearch-anh-{id}"));
    let mut history = History::default();
    let hosts = br"C:\Windows\System32\drivers\etc\hosts".to_vec();
    history.add("hosts", Item { path: hosts, app: None, is_dir: false }, 1_797_000_000);
    let edge = Item { path: br"shell:AppsFolder\MSEdge".to_vec(), app: Some("Microsoft Edge".into()), is_dir: false };
    history.add("me", edge, 1_798_000_000);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("history.txt"), history.encode()).unwrap();
    let class = format!("QCsearch-anh-{id}");
    let options = Options {
        pipe: PIPE_NAME.into(),
        class: class.clone(),
        choices: Choices { hotkey: Hotkey::WinSpace, ..Choices::default() },
        save: Arc::new(|_| Ok(())),
        show: false,
        folders: settings::usual_folders(),
        apps: start_menu::list,
        dictionary: setup::dictionary(),
        suggest: web::suggest,
        history: Some(folder.join("history.txt")),
        pictures: None,
        pdf_reader: env!("CARGO_BIN_EXE_qcsearch").into(),
        act: Arc::new(|_| Ok(())),
    };
    let app = std::thread::spawn(|| run(options));
    let w = Window::find(&class);
    std::thread::sleep(Duration::from_secs(3));
    press(&[VK_LWIN, VK_SPACE]);
    w.wait_visible(true);
    w.wait_focus();
    let empty = w.height();
    press(&[VK_UP]);
    w.wait_height(|h| h > empty);
    save_picture(&w, "lich-su");
    for (text, name) in [("vs", "ung-dung-vs"), ("term", "ung-dung-store"), ("host", "file-hay-mo")] {
        press(&[VK_ESCAPE]);
        w.wait_height(|h| h == empty);
        write(text);
        w.wait_height(|h| h > empty);
        save_picture(&w, name);
    }
    let again = || {
        press(&[VK_ESCAPE]);
        w.wait_height(|h| h == empty);
    };
    for (text, name) in [("15% * 200", "may-tinh"), ("100 F sang C", "don-vi")] {
        again();
        write(text);
        w.wait_height(|h| h > empty);
        save_picture(&w, name);
    }
    // File từ điển thật nằm cạnh file chạy thử này.
    for (text, name) in [("td warehouse", "tu-dien-anh-viet"), ("td hoa don", "tu-dien-viet-anh")] {
        again();
        let started = Instant::now();
        write(text);
        w.wait_height(|h| h > empty);
        println!("Gõ `{text}` đến khi có nghĩa: {} ms", started.elapsed().as_millis());
        save_picture(&w, name);
    }
    // Gợi ý thật cần mạng nên chỉ chụp lại, không bắt buộc phải có.
    again();
    write("g thời tiết");
    std::thread::sleep(Duration::from_secs(3));
    save_picture(&w, "web-that");
    w.quit();
    app.join().unwrap().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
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
