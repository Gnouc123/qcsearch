//! Ổ bị tắt và thư mục bị loại trừ.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::catalog;
use qc_core::engine::CancelToken;
use qc_core::protocol::{DriveState, Scope};
use qc_core::query::{Clock, Input, parse};
use qc_service::catalog::{Catalog, Usage};

fn found(c: &Catalog, text: &str) -> Vec<String> {
    let Ok(Input::Files(q)) = parse(text, &Clock { now: 0, utc_offset: 0 }) else { panic!() };
    let r = c.search(&q, 50, &Usage::default(), &CancelToken::default().begin()).unwrap();
    assert_eq!(r.total as usize, r.hits.len());
    r.hits.iter().map(|h| String::from_utf8_lossy(&h.path).into_owned()).collect()
}

fn scope(off: &[char], excluded: &[&str]) -> Scope {
    Scope { off: off.to_vec(), excluded: excluded.iter().map(|s| (*s).to_owned()).collect() }
}

#[test]
fn excluded_folders_hide_what_is_inside() {
    let c = catalog();
    assert_eq!(found(&c, "hoa don").len(), 2);
    c.set_scope(scope(&[], &[r"C:\"])).unwrap();
    assert_eq!(found(&c, "hoa don"), [r"D:\Hóa đơn.pdf"]);
    assert_eq!(found(&c, "hoa | khac"), [r"D:\Hóa đơn.pdf"], "mọi vế của phép hoặc");
    assert_eq!(found(&c, "ext:txt"), [""; 0]);
    c.set_scope(scope(&[], &[r"c:\khong co", "D:/"])).unwrap();
    assert_eq!(found(&c, "hoa don"), [r"C:\hoa don.txt"]);
}

#[test]
fn a_drive_that_is_off_is_dropped_and_its_worker_is_told() {
    let c = catalog();
    let told = Arc::new(AtomicUsize::new(0));
    let t = Arc::clone(&told);
    c.drives[1].on_switch(move || _ = t.fetch_add(1, Ordering::Relaxed));
    c.set_scope(scope(&['D', 'E'], &[])).unwrap();
    assert_eq!(told.load(Ordering::Relaxed), 1);
    assert_eq!(found(&c, "hoa don"), [r"C:\hoa don.txt"]);
    let states: Vec<_> = c.status().iter().map(|d| (d.state, d.entries > 0)).collect();
    assert_eq!(states, [(DriveState::Ready, true), (DriveState::Off, false), (DriveState::Off, false)]);
    assert!(!c.drives[1].is_on());
    // Lượt quét đang dở của ổ vừa tắt không được đưa vào dùng.
    let index = catalog().drives[1].index().unwrap();
    c.drives[1].publish(index);
    assert_eq!(found(&c, "hoa don").len(), 1);
    // Không còn ổ nào đang quét thì kết quả là đủ.
    let Ok(Input::Files(q)) = parse("a", &Clock { now: 0, utc_offset: 0 }) else { panic!() };
    assert!(!c.search(&q, 1, &Usage::default(), &CancelToken::default().begin()).unwrap().updating);
    c.set_scope(scope(&['E'], &[])).unwrap();
    assert_eq!(told.load(Ordering::Relaxed), 2);
    assert_eq!(c.status()[1].state, DriveState::Scanning);
    c.set_scope(scope(&['E'], &["C:"])).unwrap();
    assert_eq!(told.load(Ordering::Relaxed), 2, "ổ không đổi thì không báo");
}

#[test]
fn the_scope_survives_a_restart_and_a_damaged_file() {
    let folder = std::env::temp_dir().join(format!("QCsearch-pham-vi-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("scope.qccfg");
    let wanted = scope(&['D'], &[r"C:\Tạm"]);
    let c = Catalog::with_scope(['C', 'D'], file.clone());
    assert_eq!(c.scope(), Scope::default());
    c.set_scope(wanted.clone()).unwrap();
    let again = Catalog::with_scope(['C', 'D'], file.clone());
    assert_eq!(again.scope(), wanted);
    assert!(!again.drives[1].is_on());
    std::fs::write(&file, b"hong").unwrap();
    assert_eq!(Catalog::with_scope(['C'], file).scope(), Scope::default());
    // Không ghi được thì vẫn áp dụng đến khi khởi động lại, và báo lỗi.
    let c = Catalog::with_scope(['C'], folder.join("khong co").join("x"));
    assert!(c.set_scope(wanted.clone()).is_err());
    assert_eq!(c.scope(), wanted);
    std::fs::remove_dir_all(folder).unwrap();
}
