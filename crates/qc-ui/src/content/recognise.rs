//! Nhờ `qcsearch-ocr.exe` nhận dạng chữ trong ảnh và PDF quét.

use std::io;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use qc_core::picture::{Ask, Reply};

use super::texts::Known;

/// Tên chương trình nhận dạng, nằm cạnh QCsearch.
pub const PROGRAM: &str = "qcsearch-ocr.exe";
/// Lâu hơn thế này cho một trang thì coi như file làm treo bộ nhận dạng.
const PATIENCE: Duration = Duration::from_secs(180);
/// Nhịp xem còn được chạy tiếp không trong lúc chờ một trang.
const PACE: Duration = Duration::from_millis(100);

/// Phần đã nhận dạng của một file nhiều trang, để làm tiếp sau khi bị dừng.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Partial {
    pub next: u32,
    pub text: String,
}

#[derive(Debug)]
pub enum Stop {
    /// Người gọi bảo thôi. Phần đã xong nằm trong `Partial`.
    Asked,
    /// Không chạy được chương trình nhận dạng.
    Unavailable,
}

/// Tách ra để thử được mà không cần chương trình thật.
pub trait Recognise: Send {
    /// `letters`: số chữ đã đọc được từ PDF theo cách thường, 0 với ảnh. `go` trả về `false` thì dừng.
    fn read(
        &mut self,
        path: &[u8],
        letters: u32,
        partial: &mut Partial,
        go: &mut dyn FnMut() -> bool,
    ) -> Result<Known, Stop>;
}

/// Mức ưu tiên khi chạy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Người dùng đang chờ, nhưng vẫn nhường các chương trình khác.
    Waited,
    /// Chỉ dùng phần CPU không ai cần.
    Idle,
}

struct Running {
    child: Child,
    ask: ChildStdin,
    replies: mpsc::Receiver<Reply>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Nó chỉ đọc nên tắt ngang không làm hỏng gì.
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

/// Chạy chương trình khi cần, và chạy lại nếu nó sập vì một file.
pub struct Helper {
    program: PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    pace: Pace,
    running: Option<Running>,
}

impl Helper {
    pub fn new(program: PathBuf, pace: Pace) -> Self {
        Self { program, pace, running: None }
    }

    /// Tắt chương trình để trả bộ nhớ. Lần nhận dạng sau sẽ chạy lại nó.
    pub fn rest(&mut self) {
        self.running = None;
    }

    fn start(&self) -> io::Result<Running> {
        let mut command = Command::new(&self.program);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            use windows_sys::Win32::System::Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS,
            };
            let class = if self.pace == Pace::Idle { IDLE_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS };
            command.creation_flags(CREATE_NO_WINDOW | class);
        }
        let mut child = command.spawn()?;
        let (ask, answers) = (child.stdin.take(), child.stdout.take());
        let (tell, replies) = mpsc::channel();
        if let Some(mut from) = answers {
            // Đọc ở luồng riêng để bên này chờ có giới hạn. Luồng tự hết khi chương trình kia kết thúc.
            std::thread::spawn(move || {
                while let Ok(Some(reply)) = Reply::receive(&mut from) {
                    if tell.send(reply).is_err() {
                        break;
                    }
                }
            });
        }
        let Some(ask) = ask else { return Err(io::ErrorKind::BrokenPipe.into()) };
        let running = Running { child, ask, replies };
        match running.replies.recv_timeout(PATIENCE) {
            Ok(Reply::Ready) => Ok(running),
            _ => Err(io::ErrorKind::Unsupported.into()),
        }
    }

    /// `Ok(None)` nếu chương trình sập hoặc treo.
    fn ask(&mut self, ask: &Ask, go: &mut dyn FnMut() -> bool) -> Result<Option<Reply>, Stop> {
        if self.running.is_none() {
            self.running = Some(self.start().map_err(|_| Stop::Unavailable)?);
        }
        let Some(running) = &mut self.running else { return Err(Stop::Unavailable) };
        let started = Instant::now();
        let mut answer = None;
        if ask.send(&mut running.ask).is_ok() {
            while started.elapsed() < PATIENCE {
                match running.replies.recv_timeout(PACE) {
                    Ok(reply) => {
                        answer = Some(reply);
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) if !go() => {
                        self.running = None;
                        return Err(Stop::Asked);
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        }
        if answer.is_none() {
            self.running = None;
        }
        Ok(answer)
    }
}

impl Recognise for Helper {
    fn read(
        &mut self,
        path: &[u8],
        letters: u32,
        partial: &mut Partial,
        go: &mut dyn FnMut() -> bool,
    ) -> Result<Known, Stop> {
        let Some(Reply::Pages(pages)) = self.ask(&Ask::Open { path: path.to_vec(), letters }, go)? else {
            return Ok(Known::Bad);
        };
        while partial.next < pages {
            if !go() {
                return Err(Stop::Asked);
            }
            match self.ask(&Ask::Page(partial.next), go)? {
                Some(Reply::Text(text)) => {
                    partial.text += &text;
                    partial.text.push('\n');
                }
                // Một trang hỏng không làm mất các trang khác.
                Some(Reply::Bad) if pages > 1 => {}
                // Trang làm sập chương trình: giữ phần đã đọc, bỏ các trang sau.
                _ if partial.text.is_empty() => return Ok(Known::Bad),
                _ => break,
            }
            partial.next += 1;
        }
        Ok(Known::Text(std::mem::take(&mut partial.text)))
    }
}
