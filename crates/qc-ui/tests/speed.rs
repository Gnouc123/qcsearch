//! Từ lúc Windows báo có phím đến lúc cửa sổ lộ ra và vẽ xong. Chạy trên hai bản để so, xen kẽ nhau trên cùng một máy:
//! `cargo test --release -p qc-ui --test speed -- --ignored --nocapture`
#![cfg(windows)]
#![allow(unsafe_code)]

#[path = "keys/mod.rs"]
mod keys;

use std::sync::Arc;
use std::time::{Duration, Instant};

use keys::*;
use qc_ui::app::{Options, run};
use qc_ui::apps::App;
use qc_ui::hotkey::Hotkey;
use qc_ui::settings::Choices;
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject};
use windows_sys::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};
use windows_sys::Win32::UI::WindowsAndMessaging::WM_HOTKEY;

const ROUNDS: usize = 200;

#[test]
#[ignore = "chỉ để đo"]
fn opening_speed() {
    exit_on_panic();
    let id = std::process::id();
    let class = format!("QCsearch-do-{id}");
    let folder = std::env::temp_dir().join(format!("QCsearch-do-{id}"));
    std::fs::create_dir_all(&folder).unwrap();
    let pins: String = (0..21).map(|i| format!("app\tshell:AppsFolder\\\\A{i}\tỨng dụng {i}\n")).collect();
    std::fs::write(folder.join("ghim.txt"), format!("phien-ban\t1\nnhom\tCông việc\n{pins}het\n")).unwrap();
    let options = Options {
        pipe: format!(r"\\.\pipe\QCsearch-do-{id}"),
        class: class.clone(),
        choices: Choices { hotkey: Hotkey::AltSpace, win: false, win_s: false, ..Choices::default() },
        save: Arc::new(|_| Ok(())),
        show: false,
        folders: Vec::new(),
        apps: || {
            (0..200).map(|i| App::new(format!("Ứng dụng {i}"), format!(r"shell:AppsFolder\A{i}").into())).collect()
        },
        dictionary: None,
        suggest: |_, _| Vec::new(),
        history: Some(folder.join("history.txt")),
        pictures: None,
        pdf_reader: env!("CARGO_BIN_EXE_qcsearch").into(),
        act: Arc::new(|_| Ok(())),
    };
    std::thread::scope(|s| {
        s.spawn(|| run(options).unwrap());
        let w = Window::find(&class);
        std::thread::sleep(Duration::from_millis(800));
        (0..10).for_each(|i| _ = open(&w, 1 + i % 2));
        let before = handles();
        for (name, id) in [("Cửa tìm", 1), ("Menu Start, 21 mục ghim", 2)] {
            // Lần đầu còn phải tạo font, không tính.
            let mut all: Vec<f64> = (0..=ROUNDS).map(|_| open(&w, id)).skip(1).collect();
            all.sort_by(f64::total_cmp);
            println!("{name}: p50 {:.1} ms, p95 {:.1} ms", all[ROUNDS / 2], all[ROUNDS * 95 / 100]);
        }
        let after = handles();
        println!("GDI, USER: {before:?} -> {after:?}");
        assert!(after.0 <= before.0 + 5 && after.1 <= before.1 + 5, "rò rỉ sau {} lần mở", 2 * ROUNDS);
        w.quit();
    });
    _ = std::fs::remove_dir_all(folder);
}

/// Số đối tượng vẽ và cửa sổ đang giữ. Wine không đếm hộ nên xem thêm số thứ tự của một cọ mới tạo:
/// chỗ trống được dùng lại, chỉ khi rò rỉ thì số này mới tăng mãi.
fn handles() -> (u32, u32) {
    // SAFETY: cọ được hủy ngay; các hàm khác không nhận con trỏ.
    unsafe {
        let brush = CreateSolidBrush(0);
        DeleteObject(brush);
        let count = |what| GetGuiResources(GetCurrentProcess(), what);
        (count(GR_GDIOBJECTS).max(brush as usize as u32 & 0xFFFF), count(GR_USEROBJECTS))
    }
}

fn open(w: &Window, id: usize) -> f64 {
    let started = Instant::now();
    w.post(WM_HOTKEY, id);
    w.wait_visible(true);
    w.wait_shown();
    w.settle();
    let took = started.elapsed().as_secs_f64() * 1000.0;
    std::thread::sleep(Duration::from_millis(20));
    w.post(WM_HOTKEY, id);
    w.wait_visible(false);
    std::thread::sleep(Duration::from_millis(20));
    took
}
