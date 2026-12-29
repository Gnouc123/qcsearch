//! Phục vụ kết nối, thử bằng socket trong máy thay cho named pipe.
#![cfg(unix)]

mod common;

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use qc_core::index::{Index, NewEntry};
use qc_core::protocol::*;
use qc_ntfs::live::VolumeIndex;
use qc_ntfs::map::FileMap;
use qc_service::catalog::Catalog;
use qc_service::session::{Channel, read_exact, serve};

struct Socket(UnixStream);

impl Channel for Socket {
    fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> io::Result<usize> {
        self.0.set_read_timeout(timeout)?;
        (&self.0).read(buf)
    }

    fn write_all(&self, buf: &[u8], _: Duration) -> io::Result<()> {
        (&self.0).write_all(buf)
    }
}

/// Chạy `client` với một kết nối đang được phục vụ; phiên phải kết thúc khi `client` xong.
fn with_session(client: impl FnOnce(&Socket)) {
    let (a, b) = UnixStream::pair().unwrap();
    let catalog = catalog();
    std::thread::scope(|s| {
        s.spawn(|| serve(&Socket(b), &catalog));
        client(&Socket(a));
    });
}

fn receive(c: &impl Channel) -> Response {
    let mut head = [0; 4];
    read_exact(c, &mut head).unwrap();
    let mut frame = vec![0; frame_len(head).unwrap()];
    read_exact(c, &mut frame).unwrap();
    Response::decode(&frame).unwrap()
}

fn send(c: &Socket, id: u32, text: &str) {
    let body = Ask::Search { limit: 50, utc_offset: 25200, text: text.into() };
    c.write_all(&Request { id, body }.encode(), Duration::ZERO).unwrap();
}

#[test]
fn results_from_every_drive_are_merged() {
    with_session(|c| {
        send(c, 1, "hoa don");
        let Response { id: 1, body: Answer::Files { total: 2, updating: true, hits } } = receive(c) else { panic!() };
        let paths: Vec<_> = hits.iter().map(|h| String::from_utf8_lossy(&h.path)).collect();
        assert_eq!(paths, [r"D:\Hóa đơn.pdf", r"C:\hoa don.txt"]);
        send(c, 2, "hoa don ext:txt");
        let Response { id: 2, body: Answer::Files { total: 1, .. } } = receive(c) else { panic!() };
    });
}

#[test]
fn a_mistyped_word_is_corrected_with_names_from_every_drive() {
    with_session(|c| {
        for (id, text, want) in [(1, "hoa dno", vec![vec![("dno", "don")]]), (2, "khongcogigiong", vec![])] {
            let body = Ask::Similar { utc_offset: 25200, text: text.into() };
            c.write_all(&Request { id, body }.encode(), Duration::ZERO).unwrap();
            let want = want.iter().map(|w| w.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()).collect();
            assert_eq!(receive(c), Response { id, body: Answer::Similar(want) });
        }
    });
}

#[test]
fn status_lists_every_drive() {
    with_session(|c| {
        c.write_all(&Request { id: 3, body: Ask::Status }.encode(), Duration::ZERO).unwrap();
        let Response { id: 3, body: Answer::Status(d) } = receive(c) else { panic!() };
        let got: Vec<_> = d.iter().map(|d| (d.letter, d.state, d.entries)).collect();
        assert_eq!(got, [('C', DriveState::Ready, 3), ('D', DriveState::Ready, 2), ('E', DriveState::Scanning, 0)]);
    });
}

#[test]
fn bad_queries_are_explained_and_the_connection_stays_open() {
    with_session(|c| {
        send(c, 1, "size:abc");
        assert!(matches!(receive(c).body, Answer::BadQuery(m) if !m.is_empty()));
        send(c, 2, &"a".repeat(5000));
        assert!(matches!(receive(c).body, Answer::BadQuery(_)));
        send(c, 3, "khac");
        assert!(matches!(receive(c).body, Answer::Files { total: 1, .. }));
    });
}

#[test]
fn only_the_newest_query_must_be_answered() {
    with_session(|c| {
        for id in 0..500 {
            send(c, id, "hoa don");
        }
        while receive(c).id != 499 {}
    });
}

#[test]
fn garbage_closes_the_connection() {
    for bytes in [&[0xFF; 64][..], &[0; 4], &[2, 0, 0, 0, 1, 99], &[1, 0, 0, 0, 200]] {
        with_session(|c| {
            c.write_all(bytes, Duration::ZERO).unwrap();
            let mut b = [0; 1];
            assert!(matches!(c.read(&mut b, Some(Duration::from_secs(2))), Ok(0) | Err(_)));
        });
    }
}

#[test]
fn a_client_that_stops_mid_message_is_dropped() {
    with_session(|c| {
        c.write_all(&[50, 0, 0, 0, 1], Duration::ZERO).unwrap();
        let started = Instant::now();
        let mut b = [0; 1];
        assert!(matches!(c.read(&mut b, Some(Duration::from_secs(9))), Ok(0)));
        assert!(started.elapsed() < Duration::from_secs(8));
    });
}

fn candidates(c: &Socket, id: u32, text: &str, folders: &[&str]) -> Vec<String> {
    let folders = folders.iter().map(|f| f.to_string()).collect();
    let body = Ask::Content { utc_offset: 25200, text: text.into(), folders };
    c.write_all(&Request { id, body }.encode(), Duration::ZERO).unwrap();
    let mut all = Vec::new();
    loop {
        let r = receive(c);
        assert_eq!(r.id, id);
        let Answer::Candidates { total, more, updating: true, files } = r.body else { panic!("{r:?}") };
        all.extend(files.iter().map(|f| String::from_utf8_lossy(&f.path).into_owned()));
        if !more {
            assert_eq!(total as usize, all.len());
            return all;
        }
    }
}

#[test]
fn a_content_search_gets_the_files_worth_reading() {
    with_session(|c| {
        assert_eq!(candidates(c, 1, "nd:abc", &["C:\\"]), [r"C:\khac.txt", r"C:\hoa don.txt"], "mới sửa trước");
        assert_eq!(candidates(c, 2, "hoa nd:\"abc\"", &["C:\\", "D:\\"]), [r"D:\Hóa đơn.pdf", r"C:\hoa don.txt"]);
        assert_eq!(candidates(c, 3, "nd:abc path:D:\\", &["C:\\"]), [r"D:\Hóa đơn.pdf"]);
        assert!(candidates(c, 4, "nd:abc ext:exe", &["C:\\"]).is_empty());
    });
}

#[test]
fn a_long_candidate_list_arrives_in_several_messages() {
    let file =
        |i: u32| FileHit { path: format!("D:\\{}{i}", "x".repeat(500)).into(), is_dir: false, size: 1, mtime: i };
    let all: Vec<_> = (0..5000).map(file).collect();
    let parts = split_candidates(9, 6000, false, all.clone());
    assert!(parts.len() > 1);
    let mut got = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let frame = p.encode();
        assert!(frame.len() <= MAX_FRAME);
        let Ok(Response { id: 9, body: Answer::Candidates { total: 6000, more, updating: false, files } }) =
            Response::decode(&frame[4..])
        else {
            panic!()
        };
        assert_eq!(more, i + 1 < parts.len());
        got.extend(files);
    }
    assert_eq!(got, all);
    assert_eq!(split_candidates(1, 0, false, Vec::new()).len(), 1, "danh sách trống vẫn phải trả lời");
}

#[test]
fn often_opened_files_come_first() {
    with_session(|c| {
        let first = |id| {
            send(c, id, "hoa don");
            let Answer::Files { hits, .. } = receive(c).body else { panic!() };
            String::from_utf8(hits[0].path.clone()).unwrap()
        };
        let usage = |list: &[(&str, u16)]| {
            let list = list.iter().map(|(p, b)| (p.as_bytes().to_vec(), *b)).collect();
            c.write_all(&Request { id: 0, body: Ask::Usage(list) }.encode(), Duration::ZERO).unwrap();
        };
        assert_eq!(first(1), r"D:\Hóa đơn.pdf");
        usage(&[(r"C:\hoa don.txt", 900), (r"C:\khong con.txt", 900), (r"X:\la.txt", 900)]);
        assert_eq!(first(2), r"C:\hoa don.txt");
        usage(&[]);
        assert_eq!(first(3), r"D:\Hóa đơn.pdf");
    });
}

fn set_scope(c: &Socket, scope: Option<Scope>) -> (Scope, String) {
    c.write_all(&Request { id: 9, body: Ask::Scope(scope) }.encode(), Duration::ZERO).unwrap();
    let Response { id: 9, body: Answer::Scope { scope, problem } } = receive(c) else { panic!() };
    (scope, problem)
}

#[test]
fn the_scope_can_be_read_and_changed() {
    with_session(|c| {
        assert_eq!(set_scope(c, None), (Scope::default(), String::new()));
        let wanted = Scope { off: vec!['D'], excluded: vec![r"C:\".into()] };
        assert_eq!(set_scope(c, Some(wanted.clone())).0, wanted);
        send(c, 1, "hoa don");
        let Answer::Files { total, .. } = receive(c).body else { panic!() };
        assert_eq!(total, 0);
        set_scope(c, Some(Scope::default()));
        send(c, 2, "hoa don ext:txt");
        let Answer::Files { total, .. } = receive(c).body else { panic!() };
        assert_eq!(total, 1);
    });
}

/// Ổ D với các thư mục dễ nhầm nhau và nhiều hơn 200 file, để thử cách QCfile hỏi.
fn with_qcfile_drive(client: impl FnOnce(&Socket)) {
    let c = Catalog::new(['D']);
    let mut ix = Index::new();
    let root = ix.add_root("D:").unwrap();
    let mut add = |parent, name: &str, is_dir| {
        ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir, size: 1, mtime: 1 }).unwrap()
    };
    let (kho, kho2) = (add(root, "Kho", true), add(root, "Khổ", true));
    let deep = add(kho, "Năm 2026", true);
    for (folder, name) in [
        (kho, "Hóa đơn 1.pdf"),
        (deep, "don hang hoa.txt"),
        (kho, "Hóa học.pdf"),
        (kho2, "Hóa đơn 2.pdf"),
        (root, "Hóa đơn 3.pdf"),
        (root, "a|b!c*d.txt"),
        (root, "a b c d.txt"),
        (root, "abcd.txt"),
        (root, "a|b!cxd.txt"),
    ] {
        add(folder, name, false);
    }
    for i in 0..250 {
        add(root, &format!("nhieu {i}.txt"), false);
    }
    c.drives[0].publish(Arc::new(Mutex::new(VolumeIndex::new(ix, FileMap::default()))));
    let (a, b) = UnixStream::pair().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| serve(&Socket(b), &c));
        client(&Socket(a));
    });
}

fn ask_like_qcfile(c: &Socket, text: &str) -> (u64, Vec<String>) {
    let body = Ask::Search { limit: 200, utc_offset: 25200, text: text.into() };
    c.write_all(&Request { id: 1, body }.encode(), Duration::ZERO).unwrap();
    let Response { id: 1, body: Answer::Files { total, updating: false, hits } } = receive(c) else { panic!() };
    (total, hits.into_iter().map(|h| String::from_utf8(h.path).unwrap()).collect())
}

#[test]
fn qcfile_gets_an_answer_to_each_of_three_questions_sent_at_once() {
    with_session(|c| {
        let search = Ask::Search { limit: 200, utc_offset: 25200, text: "hoa".into() };
        let asks = [(9, Ask::Scope(None)), (8, Ask::Status), (7, search)];
        let together: Vec<u8> = asks.into_iter().flat_map(|(id, body)| Request { id, body }.encode()).collect();
        c.write_all(&together, Duration::ZERO).unwrap();
        assert!(matches!(receive(c), Response { id: 9, body: Answer::Scope { .. } }));
        assert!(matches!(receive(c), Response { id: 8, body: Answer::Status(_) }));
        assert!(matches!(receive(c), Response { id: 7, body: Answer::Files { total: 2, .. } }));
    });
}

#[test]
fn qcfile_misses_no_file_in_a_folder() {
    with_qcfile_drive(|c| {
        let (total, paths) = ask_like_qcfile(c, r#""hoa" "don" path:"D:\Kho""#);
        // Kèm cả `D:\Khổ` vì tìm không dấu; QCfile tự bỏ phần thừa.
        for want in [r"D:\Kho\Hóa đơn 1.pdf", r"D:\Kho\Năm 2026\don hang hoa.txt"] {
            assert!(paths.iter().any(|p| p == want), "thiếu {want}: {paths:?}");
        }
        assert!(paths.iter().all(|p| p.starts_with(r"D:\Kho\") || p.starts_with(r"D:\Khổ\")), "{paths:?}");
        assert_eq!(total, paths.len() as u64);
        // Trong ngoặc kép không có ký tự nào mang nghĩa riêng.
        assert_eq!(ask_like_qcfile(c, r#""a|b!c*d""#), (1, vec![r"D:\a|b!c*d.txt".to_owned()]));
    });
}

#[test]
fn qcfile_is_told_the_real_total_when_there_are_too_many() {
    with_qcfile_drive(|c| {
        let (total, paths) = ask_like_qcfile(c, r#""nhieu""#);
        assert_eq!((total, paths.len()), (250, 200));
    });
}
