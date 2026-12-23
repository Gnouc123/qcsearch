//! Phục vụ một kết nối. Không phụ thuộc Windows để thử được ở mọi nơi.

use std::io;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qc_core::engine::{CancelToken, Ticket};
use qc_core::protocol::{Answer, Ask, MAX_QUERY, Request, Response, frame_len};
use qc_core::query::{Clock, Input, parse};

use crate::catalog::{Catalog, locked};

/// Đã bắt đầu gửi một gói thì phải gửi xong trong thời gian này; nhận câu trả lời cũng vậy.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
const MAX_RESULTS: usize = 200;

/// Kênh hai chiều, đọc và ghi được cùng lúc từ hai luồng.
pub trait Channel: Sync {
    /// Đọc ít nhất 1 byte. Trả về 0 khi bên kia đã đóng. `None`: chờ không giới hạn.
    fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> io::Result<usize>;
    fn write_all(&self, buf: &[u8], timeout: Duration) -> io::Result<()>;
}

struct Search {
    id: u32,
    limit: usize,
    utc_offset: i32,
    text: String,
    ticket: Ticket,
}

/// Việc đang chờ. Mỗi loại chỉ giữ yêu cầu mới nhất.
#[derive(Default)]
struct Waiting {
    search: Option<Search>,
    status: Option<u32>,
    closed: bool,
}

#[derive(Default)]
struct Inbox {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

impl Inbox {
    fn put(&self, change: impl FnOnce(&mut Waiting)) {
        change(&mut locked(&self.waiting));
        self.changed.notify_one();
    }
}

/// Trả về khi bên kia đóng kết nối hoặc gửi dữ liệu sai.
pub fn serve(channel: &impl Channel, catalog: &Catalog) {
    let inbox = Inbox::default();
    let cancel = CancelToken::default();
    std::thread::scope(|scope| {
        scope.spawn(|| answer_all(channel, catalog, &inbox));
        while let Ok(Some(request)) = read_request(channel) {
            inbox.put(|w| match request.body {
                Ask::Search { limit, utc_offset, text } => {
                    let limit = usize::from(limit).min(MAX_RESULTS);
                    w.search = Some(Search { id: request.id, limit, utc_offset, text, ticket: cancel.begin() });
                }
                Ask::Status => w.status = Some(request.id),
            });
        }
        cancel.begin();
        inbox.put(|w| w.closed = true);
    });
}

/// `None` nếu bên kia đóng kết nối đúng lúc giữa hai gói.
fn read_request(channel: &impl Channel) -> io::Result<Option<Request>> {
    let mut head = [0; 4];
    let first = channel.read(&mut head, None)?;
    if first == 0 {
        return Ok(None);
    }
    read_exact(channel, &mut head[first..])?;
    let bad = |e| io::Error::new(io::ErrorKind::InvalidData, e);
    let mut frame = vec![0; frame_len(head).map_err(bad)?];
    read_exact(channel, &mut frame)?;
    Request::decode(&frame).map(Some).map_err(bad)
}

pub fn read_exact(channel: &impl Channel, mut buf: &mut [u8]) -> io::Result<()> {
    while !buf.is_empty() {
        match channel.read(buf, Some(PATIENCE))? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => buf = &mut buf[n..],
        }
    }
    Ok(())
}

fn answer_all(channel: &impl Channel, catalog: &Catalog, inbox: &Inbox) {
    loop {
        let idle = |w: &mut Waiting| !w.closed && w.search.is_none() && w.status.is_none();
        let mut w = inbox.changed.wait_while(locked(&inbox.waiting), idle).unwrap_or_else(|e| e.into_inner());
        if w.closed {
            return;
        }
        let (status, search) = (w.status.take(), w.search.take());
        drop(w);
        let status = status.map(|id| Response { id, body: Answer::Status(catalog.status()) });
        let send = |r: Response| channel.write_all(&r.encode(), PATIENCE);
        let sent = status.map_or(Ok(()), send).and_then(|()| match search.and_then(|s| run(catalog, s)) {
            Some(r) => send(r),
            None => Ok(()),
        });
        if sent.is_err() {
            // Bên kia không nhận nữa. Luồng đọc sẽ tự thấy kết nối đóng.
            return;
        }
    }
}

/// `None` nếu đã có truy vấn mới hơn.
fn run(catalog: &Catalog, s: Search) -> Option<Response> {
    let body = if s.text.len() > MAX_QUERY {
        Answer::BadQuery("truy vấn quá dài".into())
    } else {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
        match parse(&s.text, &Clock { now, utc_offset: s.utc_offset }) {
            Ok(Input::Files(q)) => catalog.search(&q, s.limit, &s.ticket)?,
            // Web và từ điển do giao diện xử lý.
            Ok(_) => Answer::Files { total: 0, updating: false, hits: Vec::new() },
            Err(e) => Answer::BadQuery(e.to_string()),
        }
    };
    Some(Response { id: s.id, body })
}
