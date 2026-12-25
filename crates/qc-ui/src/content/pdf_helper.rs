//! Đọc chữ có sẵn trong PDF ở một tiến trình phụ, để PDF hỏng chỉ làm sập hoặc treo tiến trình đó.
//!
//! Bên hỏi là [`Reader`]; bên trả lời là chính `qcsearch.exe` chạy với [`ARGUMENT`], dùng [`serve`].

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use qc_core::picture::{Ask, Reply};

use super::Sink;
use super::program::{Failure, Pace, Program};
use super::texts::Stamp;

pub const ARGUMENT: &str = "--read-pdf";
/// Không ra thêm chữ nào trong chừng này thì bỏ qua file.
const PATIENCE: Duration = Duration::from_secs(20);
/// Mỗi lần đưa khoảng chừng này byte chữ.
const CHUNK: usize = 64 << 10;
/// Chưa đủ `CHUNK` nhưng đã lâu thế này thì đưa luôn, để PDF đọc chậm không bị coi là treo.
const HURRY: Duration = Duration::from_secs(1);

/// File đã làm tiến trình phụ sập hoặc treo.
type Broken = Arc<Mutex<HashMap<Vec<u8>, Stamp>>>;

/// Cách đọc PDF, dùng chung cho mọi lượt tìm đến khi thoát.
pub struct Pdfs {
    program: PathBuf,
    patience: Duration,
    broken: Broken,
}

impl Pdfs {
    pub fn new(program: PathBuf) -> Self {
        Self::with_patience(program, PATIENCE)
    }

    /// Để thử mà không phải chờ lâu.
    pub fn with_patience(program: PathBuf, patience: Duration) -> Self {
        Self { program, patience, broken: Broken::default() }
    }

    /// Mỗi luồng cần một cái. Tiến trình phụ chỉ chạy khi có file cần đọc, và tắt khi `Reader` bị hủy.
    pub fn reader(&self, pace: Pace) -> Reader {
        Reader {
            program: Program::new(self.program.clone(), &[ARGUMENT], pace, self.patience),
            works: true,
            broken: Arc::clone(&self.broken),
        }
    }
}

pub struct Reader {
    program: Program,
    /// `false` khi không chạy được tiến trình phụ: đừng thử lại với từng file.
    works: bool,
    broken: Broken,
}

impl Reader {
    /// Tắt tiến trình phụ để trả bộ nhớ. Lần đọc sau sẽ chạy lại nó.
    pub fn rest(&mut self) {
        self.program.rest();
        self.works = true;
    }

    /// PDF không có chữ nào thì lỗi là `InvalidData`; mọi lỗi khác nghĩa là không đọc được.
    /// `go` trả về `false` thì thôi, và lỗi là `Interrupted`.
    pub fn read(&mut self, path: &[u8], stamp: Stamp, sink: Sink, go: &mut dyn FnMut() -> bool) -> io::Result<()> {
        if !self.works || locked(&self.broken).get(path) == Some(&stamp) {
            return Err(io::ErrorKind::Other.into());
        }
        let mut ask = Ask::Words(path.to_vec());
        loop {
            match self.program.ask(&ask, go) {
                Ok(Reply::Text(text)) => {
                    if sink(&text).is_break() {
                        // Để nó đóng file ngay.
                        self.program.tell(&Ask::Enough);
                        return Ok(());
                    }
                    ask = Ask::More;
                }
                Ok(Reply::End) => return Ok(()),
                Ok(Reply::Empty) => return Err(io::ErrorKind::InvalidData.into()),
                Ok(Reply::Bad) => return Err(io::ErrorKind::Other.into()),
                Err(Failure::Asked) => return Err(io::ErrorKind::Interrupted.into()),
                Err(Failure::Unavailable) => {
                    self.works = false;
                    return Err(io::ErrorKind::Unsupported.into());
                }
                Ok(Reply::Ready | Reply::Pages(_)) | Err(Failure::Gone) => {
                    self.program.rest();
                    locked(&self.broken).insert(path.to_vec(), stamp);
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
        }
    }
}

fn locked(broken: &Broken) -> MutexGuard<'_, HashMap<Vec<u8>, Stamp>> {
    broken.lock().unwrap_or_else(|e| e.into_inner())
}

/// Trả lời từng câu hỏi cho đến khi bên hỏi đóng. `read` đọc một file, và báo lỗi `InvalidData` nếu file không có chữ.
pub fn serve(
    from: &mut impl Read,
    to: &mut impl Write,
    read: &mut dyn FnMut(&[u8], Sink) -> io::Result<()>,
) -> io::Result<()> {
    Reply::Ready.send(to)?;
    while let Some(ask) = Ask::receive(from)? {
        let Ask::Words(path) = ask else { return Err(io::ErrorKind::InvalidData.into()) };
        // Đưa một đoạn rồi chờ bên kia muốn đọc tiếp hay thôi.
        let mut give = |text: String| {
            Reply::Text(text).send(to)?;
            match Ask::receive(from)? {
                Some(Ask::More) => Ok(true),
                Some(Ask::Enough) => Ok(false),
                _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
            }
        };
        let (mut pending, mut told, mut wanted) = (String::new(), Instant::now(), Ok(true));
        let result = read(&path, &mut |text| {
            pending += text;
            if pending.len() < CHUNK && told.elapsed() < HURRY {
                return ControlFlow::Continue(());
            }
            wanted = give(std::mem::take(&mut pending));
            told = Instant::now();
            if matches!(wanted, Ok(true)) { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
        });
        if !wanted? || (!pending.is_empty() && !give(pending)?) {
            continue;
        }
        let reply = match result {
            Ok(()) => Reply::End,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => Reply::Empty,
            Err(_) => Reply::Bad,
        };
        reply.send(to)?;
    }
    Ok(())
}
