//! Named pipe thật: kết nối, hỏi đáp, dừng, và từ chối tài khoản khác.
#![cfg(windows)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::catalog;
use qc_core::protocol::*;
use qc_ntfs::win::Event;
use qc_service::pipe::{Client, listen};
use qc_service::security::{Permissions, Sid};

fn with_server(name: &str, permissions: Permissions, client: impl FnOnce(&str)) {
    let name = format!(r"\\.\pipe\QCsearch-test-{}-{name}", std::process::id());
    let (stop, catalog) = (Arc::new(Event::new().unwrap()), catalog());
    std::thread::scope(|s| {
        let server = s.spawn(|| listen(&name, &permissions, &catalog, &stop));
        std::thread::sleep(Duration::from_millis(300));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| client(&name)));
        let started = Instant::now();
        stop.set();
        server.join().unwrap().unwrap();
        assert!(started.elapsed() < Duration::from_secs(1), "dừng quá lâu");
        if let Err(e) = outcome {
            std::panic::resume_unwind(e);
        }
    });
}

fn mine() -> Permissions {
    Permissions::for_pipe(&Sid::current().unwrap()).unwrap()
}

fn search(c: &Client, id: u32) -> Response {
    let body = Ask::Search { limit: 50, utc_offset: 25200, text: "hoa don".into() };
    c.send(&Request { id, body }).unwrap();
    c.receive().unwrap()
}

#[test]
fn queries_are_answered_and_connections_can_be_reopened() {
    with_server("a", mine(), |name| {
        for round in 0..20 {
            let c = Client::connect(name).unwrap();
            for id in 0..20 {
                let r = search(&c, id);
                assert_eq!(r.id, id);
                assert!(matches!(r.body, Answer::Files { total: 2, .. }), "vòng {round}");
            }
        }
    });
}

#[test]
fn a_broken_client_does_not_disturb_others() {
    with_server("b", mine(), |name| {
        let good = Client::connect(name).unwrap();
        for _ in 0..10 {
            let bad = Client::connect(name).unwrap();
            bad.send_raw(&[0xFF; 100]).unwrap();
            assert!(bad.receive().is_err());
        }
        assert!(matches!(search(&good, 1).body, Answer::Files { total: 2, .. }));
    });
}

#[test]
fn a_taken_name_is_refused() {
    with_server("c", mine(), |name| {
        let stop = Arc::new(Event::new().unwrap());
        assert!(listen(name, &mine(), &catalog(), &stop).is_err());
    });
}

/// Wine không kiểm tra quyền của pipe, nên chỉ có ý nghĩa trên Windows thật.
#[test]
#[ignore = "cần Windows thật"]
fn other_accounts_are_refused() {
    // Chỉ cho SYSTEM và một tài khoản không tồn tại.
    let sddl = "D:P(A;;GA;;;SY)(A;;0x12019b;;;S-1-5-21-1-2-3-1001)";
    let name = format!(r"\\.\pipe\QCsearch-test-{}-d", std::process::id());
    let (stop, catalog) = (Arc::new(Event::new().unwrap()), catalog());
    // Mở thêm pipe cùng tên cũng bị chặn, nên `listen` báo lỗi ở pipe thứ hai; pipe đầu là đủ để thử.
    assert!(listen(&name, &Permissions::parse(sddl).unwrap(), &catalog, &stop).is_err());
    let _ = Client::connect(&name).map(|_| panic!("tài khoản lạ nối được"));
}
