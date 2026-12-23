//! Phục vụ kết nối, thử bằng socket trong máy thay cho named pipe.
#![cfg(unix)]

mod common;

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use common::*;
use qc_core::protocol::*;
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
