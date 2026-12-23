//! Danh sách ứng dụng thật của Windows.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use qc_ui::apps::{APPS_FOLDER, App, find};
use qc_ui::icon::IconKey;
use qc_ui::icon_loader;
use qc_ui::mail::{Event, Mailbox};
use qc_ui::open::act;
use qc_ui::settings::known_folder;
use qc_ui::start_menu::{list, start};
use qc_ui::view::Action;
use windows_sys::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Programs};

fn eventually(seconds: u64, mut f: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while !f() {
        if started.elapsed() > Duration::from_secs(seconds) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn is_running(program: &str) -> bool {
    let out = Command::new("tasklist").args(["/fi", &format!("imagename eq {program}")]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).to_lowercase().contains(program)
}

fn text(app: &App) -> String {
    format!("{} = {}", app.name, String::from_utf8_lossy(&app.path))
}

#[test]
#[ignore = "cần Windows thật"]
fn every_listed_app_has_a_name_and_an_icon() {
    let started = Instant::now();
    let apps = list();
    println!("{} ứng dụng trong {} ms", apps.len(), started.elapsed().as_millis());
    apps.iter().for_each(|a| println!("  {}", text(a)));
    let from_folder = apps.iter().filter(|a| a.path.starts_with(APPS_FOLDER.as_bytes())).count();
    assert!(from_folder >= 10, "chỉ có {from_folder} ứng dụng từ AppsFolder");
    assert!(apps.iter().any(|a| a.path.ends_with(b"!App")), "không thấy ứng dụng Store nào");
    assert!(apps.iter().all(|a| !a.name.trim().is_empty()));

    let mail = Arc::new(Mailbox::new(std::ptr::null_mut()));
    let ask = icon_loader::start(Arc::clone(&mail));
    for a in &apps {
        ask.send(IconKey::of_path(&a.path, false)).unwrap();
    }
    let mut icons = Vec::new();
    assert!(eventually(60, || {
        icons.extend(mail.take());
        icons.len() == apps.len()
    }));
    for icon in &icons {
        if let Event::Icon(IconKey::File(path), None) = icon {
            println!("  không có icon: {}", String::from_utf8_lossy(path));
        }
    }
    let missing = icons.iter().filter(|e| matches!(e, Event::Icon(_, None))).count();
    assert!(missing * 10 <= apps.len(), "{missing}/{} ứng dụng không có icon", apps.len());
}

#[test]
#[ignore = "cần Windows thật"]
fn an_app_found_by_name_really_starts() {
    let apps = list();
    // Máy khác nhau có ứng dụng khác nhau; chọn cái đầu tiên có mặt.
    let known = [("character map", "charmap.exe"), ("wordpad", "wordpad.exe"), ("notepad", "notepad.exe")];
    let (app, program) = known
        .iter()
        .find_map(|(name, program)| Some((&apps[*find(&apps, name, 1, |_| 0).first()?], *program)))
        .expect("không thấy ứng dụng nào để thử");
    println!("Mở {}", text(app));
    assert!(!is_running(program), "{program} đang chạy sẵn");
    act(&Action::Open(app.path.clone())).unwrap();
    assert!(eventually(20, || is_running(program)), "{program} không chạy");
    Command::new("taskkill").args(["/f", "/im", program]).output().unwrap();
    let missing = format!("{APPS_FOLDER}Khong.Co.Ung.Dung.Nay");
    assert!(act(&Action::Open(missing.into())).is_err());
}

/// Cài thêm một ứng dụng thì danh sách tự có nó.
#[test]
#[ignore = "cần Windows thật"]
fn a_new_shortcut_appears_by_itself() {
    fn shortcut_in(folder: &std::path::Path) -> Option<std::path::PathBuf> {
        let entries: Vec<_> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).collect();
        let is_shortcut = |p: &&std::path::PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        let found = entries.iter().find(is_shortcut).cloned();
        found.or_else(|| entries.iter().filter(|p| p.is_dir()).find_map(|p| shortcut_in(p)))
    }
    let source = shortcut_in(&known_folder(&FOLDERID_CommonPrograms).unwrap()).expect("Start Menu trống");
    let folder = known_folder(&FOLDERID_Programs).unwrap();
    let new = folder.join(format!("QCsearch thử {}.lnk", std::process::id()));
    let name = new.file_stem().unwrap().to_str().unwrap().to_owned();
    let mail = Arc::new(Mailbox::new(std::ptr::null_mut()));
    start(Arc::clone(&mail), list);
    let has = |wanted: bool| {
        let check = |e: Event| matches!(e, Event::Apps(apps) if apps.iter().any(|a| a.name == name) == wanted);
        mail.take().into_iter().any(check)
    };
    assert!(eventually(20, || has(false)), "không nhận được danh sách đầu tiên");
    std::fs::copy(source, &new).unwrap();
    let seen = eventually(40, || has(true));
    std::fs::remove_file(&new).unwrap();
    assert!(seen, "ứng dụng mới không hiện");
    assert!(eventually(60, || has(false)), "ứng dụng đã gỡ vẫn còn");
}
