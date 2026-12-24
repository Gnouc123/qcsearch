//! Phục vụ một kết nối. Không phụ thuộc Windows để thử được ở mọi nơi.

use std::io;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use qc_core::engine::{CancelToken, Ticket};
use qc_core::protocol::{Answer, Ask, MAX_QUERY, Request, Response, Scope, frame_len, split_candidates};
use qc_core::query::{Clock, Input, PathFilter, content_candidates, parse};

use crate::catalog::{Catalog, Usage, locked};

/// Đã bắt đầu gửi một gói thì phải gửi xong trong thời gian này; nhận câu trả lời cũng vậy.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
const MAX_RESULTS: usize = 200;
/// Số file nhiều nhất cho một lượt tìm nội dung, mới sửa trước.
const MAX_CANDIDATES: usize = 50_000;

/// Kênh hai chiều, đọc và ghi được cùng lúc từ hai luồng.
pub trait Channel: Sync {
    /// Đọc ít nhất 1 byte. Trả về 0 khi bên kia đã đóng. `None`: chờ không giới hạn.
    fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> io::Result<usize>;
    fn write_all(&self, buf: &[u8], timeout: Duration) -> io::Result<()>;
}

enum What {
    /// Kèm số kết quả cần.
    Names(usize),
    /// File cần đọc nội dung, kèm nơi tìm mặc định.
    Content(Vec<String>),
    /// Chữ gần giống với chữ đã gõ.
    Similar,
}

struct Search {
    id: u32,
    what: What,
    utc_offset: i32,
    text: String,
    ticket: Ticket,
}

/// Việc đang chờ. Mỗi loại chỉ giữ yêu cầu mới nhất.
#[derive(Default)]
struct Waiting {
    search: Option<Search>,
    status: Option<u32>,
    usage: Option<Vec<(Vec<u8>, u16)>>,
    /// Kèm phạm vi mới nếu muốn đổi.
    scope: Option<(u32, Option<Scope>)>,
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
            let id = request.id;
            let search = |what, utc_offset, text| {
                let ticket = cancel.begin();
                inbox.put(|w| w.search = Some(Search { id, what, utc_offset, text, ticket }));
            };
            match request.body {
                Ask::Search { limit, utc_offset, text } => {
                    search(What::Names(usize::from(limit).min(MAX_RESULTS)), utc_offset, text);
                }
                Ask::Content { utc_offset, text, folders } => search(What::Content(folders), utc_offset, text),
                Ask::Similar { utc_offset, text } => search(What::Similar, utc_offset, text),
                Ask::Usage(list) => inbox.put(|w| w.usage = Some(list)),
                // Lời hỏi đến sau không được làm mất lời đổi chưa kịp làm; câu trả lời của lời đổi cũng đủ.
                Ask::Scope(new) => inbox.put(|w| {
                    if new.is_some() || w.scope.is_none() {
                        w.scope = Some((id, new));
                    }
                }),
                Ask::Status => inbox.put(|w| w.status = Some(id)),
            }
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
    let mut usage = Usage::default();
    loop {
        let idle = |w: &mut Waiting| {
            !w.closed && w.search.is_none() && w.status.is_none() && w.usage.is_none() && w.scope.is_none()
        };
        let mut w = inbox.changed.wait_while(locked(&inbox.waiting), idle).unwrap_or_else(|e| e.into_inner());
        if w.closed {
            return;
        }
        let (status, search, opened, scope) = (w.status.take(), w.search.take(), w.usage.take(), w.scope.take());
        drop(w);
        if let Some(list) = opened {
            usage = catalog.locate(&list);
        }
        // Trước trạng thái, để trạng thái trả về đã tính ổ vừa bật hay tắt.
        let scope = scope.map(|(id, new)| {
            let problem = new.and_then(|s| catalog.set_scope(s).err()).map_or(String::new(), |e| e.to_string());
            Response { id, body: Answer::Scope { scope: catalog.scope(), problem } }
        });
        let status = status.map(|id| Response { id, body: Answer::Status(catalog.status()) });
        let send = |r: Response| channel.write_all(&r.encode(), PATIENCE);
        let sent = scope.into_iter().chain(status).try_for_each(send).and_then(|()| match search {
            Some(s) => run(catalog, &usage, &s).into_iter().take_while(|_| !s.ticket.is_cancelled()).try_for_each(send),
            None => Ok(()),
        });
        if sent.is_err() {
            // Bên kia không nhận nữa. Luồng đọc sẽ tự thấy kết nối đóng.
            return;
        }
    }
}

/// Các gói trả lời. Trống nếu đã có truy vấn mới hơn.
fn run(catalog: &Catalog, usage: &Usage, s: &Search) -> Vec<Response> {
    let one = |body| vec![Response { id: s.id, body }];
    if s.text.len() > MAX_QUERY {
        return one(Answer::BadQuery("truy vấn quá dài".into()));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64);
    let query = match parse(&s.text, &Clock { now, utc_offset: s.utc_offset }) {
        Ok(Input::Files(q)) => q,
        // Web và từ điển do giao diện xử lý.
        Ok(_) => return one(Answer::Files { total: 0, updating: false, hits: Vec::new() }),
        Err(e) => return one(Answer::BadQuery(e.to_string())),
    };
    match &s.what {
        What::Names(limit) => catalog.search(&query, *limit, usage, &s.ticket).map_or(Vec::new(), |found| {
            one(Answer::Files { total: found.total, updating: found.updating, hits: found.hits })
        }),
        What::Similar => catalog.similar(&query, &s.ticket).map_or(Vec::new(), |found| one(Answer::Similar(found))),
        What::Content(folders) => {
            let folders: Vec<_> = folders.iter().filter_map(|f| PathFilter::new(f)).collect();
            let query = content_candidates(&query, &folders);
            catalog
                .search(&query, MAX_CANDIDATES, usage, &s.ticket)
                .map_or(Vec::new(), |found| split_candidates(s.id, found.total, found.updating, found.hits))
        }
    }
}
