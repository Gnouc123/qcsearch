//! Đo cửa sổ với dịch vụ đã cài và dữ liệu thật (SPEC mục 3).
#![cfg(windows)]

#[path = "keys/mod.rs"]
mod keys;

use std::sync::Arc;
use std::time::{Duration, Instant};

use keys::*;
use qc_service::pipe::PIPE_NAME;
use qc_ui::app::{Options, run};
use qc_ui::hotkey::Hotkey;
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
        hotkey: Hotkey::AltSpace,
        tray: false,
        show: false,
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
            press(&[VK_MENU, VK_SPACE]);
            w.wait_visible(true);
            w.wait_focus();
            shown.push(started.elapsed());
            let empty = w.height();
            std::thread::sleep(Duration::from_millis(30));
            let started = Instant::now();
            write(first);
            w.wait_height(|h| h > empty);
            answered.push(started.elapsed());
            press(&[VK_MENU, VK_SPACE]);
            w.wait_visible(false);
        }
        report(&format!("Gõ `{first}` đến khi danh sách hiện"), answered);
    }
    report("Alt+Space đến khi gõ được", shown);
    for (text, name) in [("windows update", "tim"), ("loai:anh size:>100kb", "loc"), ("size:abc", "loi"), ("", "trong")]
    {
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(true);
        w.wait_focus();
        write(text);
        save_picture(&w, name);
        press(&[VK_MENU, VK_SPACE]);
        w.wait_visible(false);
    }
    w.quit();
    app.join().unwrap().unwrap();
}
