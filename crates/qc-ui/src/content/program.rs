//! Chạy một chương trình phụ và hỏi nó qua stdin, stdout, sao cho nó sập hay treo cũng không kéo theo bên hỏi.

use std::io;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use qc_core::picture::{Ask, Reply};

/// Nhịp xem còn được chạy tiếp không trong lúc chờ.
const PACE: Duration = Duration::from_millis(100);
/// Chờ chương trình bị tắt kết thúc hẳn, để nó thôi giữ file. Kẹt lâu hơn (ổ mạng đứt) thì mặc nó.
const FAREWELL: Duration = Duration::from_secs(1);

/// Mức ưu tiên khi chạy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Người dùng đang chờ, nhưng vẫn nhường các chương trình khác.
    Waited,
    /// Chỉ dùng phần CPU không ai cần.
    Idle,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Người gọi bảo thôi.
    Asked,
    /// Không chạy được chương trình.
    Unavailable,
    /// Sập, treo, hoặc trả lời sai khuôn dạng. Lần hỏi sau sẽ chạy lại chương trình.
    Gone,
}

struct Running {
    child: Child,
    ask: ChildStdin,
    replies: mpsc::Receiver<Reply>,
}

impl Running {
    /// Chỉ đếm thời gian thật sự ngồi chờ: máy ngủ rồi thức dậy giữa chừng thì không tính là treo.
    fn wait(&self, patience: Duration, go: &mut dyn FnMut() -> bool) -> Result<Reply, Failure> {
        let mut waited = Duration::ZERO;
        while waited < patience {
            match self.replies.recv_timeout(PACE) {
                Ok(reply) => return Ok(reply),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if !go() => return Err(Failure::Asked),
                Err(RecvTimeoutError::Timeout) => waited += PACE,
            }
        }
        Err(Failure::Gone)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Nó chỉ đọc nên tắt ngang không làm hỏng gì.
        _ = self.child.kill();
        let step = Duration::from_millis(5);
        let mut waited = Duration::ZERO;
        while waited < FAREWELL && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(step);
            waited += step;
        }
    }
}

/// Chạy chương trình khi được hỏi lần đầu, và chạy lại nếu nó sập.
pub struct Program {
    path: PathBuf,
    arguments: &'static [&'static str],
    #[cfg_attr(not(windows), allow(dead_code))]
    pace: Pace,
    /// Chờ mỗi câu trả lời lâu nhất chừng này.
    patience: Duration,
    running: Option<Running>,
}

impl Program {
    pub fn new(path: PathBuf, arguments: &'static [&'static str], pace: Pace, patience: Duration) -> Self {
        Self { path, arguments, pace, patience, running: None }
    }

    /// Tắt chương trình để trả bộ nhớ.
    pub fn rest(&mut self) {
        self.running = None;
    }

    fn spawn(&self) -> io::Result<Running> {
        let mut command = Command::new(&self.path);
        command.args(self.arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        windows::prepare(&mut command, self.pace);
        let mut child = command.spawn()?;
        #[cfg(windows)]
        windows::tie(&child);
        let (ask, answers) = (child.stdin.take(), child.stdout.take());
        let (Some(ask), Some(mut from)) = (ask, answers) else { return Err(io::ErrorKind::BrokenPipe.into()) };
        let (tell, replies) = mpsc::channel();
        // Đọc ở luồng riêng để bên này chờ có giới hạn. Luồng tự hết khi chương trình kia kết thúc.
        std::thread::spawn(move || {
            while let Ok(Some(reply)) = Reply::receive(&mut from) {
                if tell.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Running { child, ask, replies })
    }

    fn start(&self, go: &mut dyn FnMut() -> bool) -> Result<Running, Failure> {
        let running = self.spawn().map_err(|_| Failure::Unavailable)?;
        match running.wait(self.patience, go) {
            Ok(Reply::Ready) => Ok(running),
            Err(Failure::Asked) => Err(Failure::Asked),
            _ => Err(Failure::Unavailable),
        }
    }

    /// `go` được hỏi đều đặn trong lúc chờ; trả về `false` thì chương trình bị tắt ngay.
    pub fn ask(&mut self, ask: &Ask, go: &mut dyn FnMut() -> bool) -> Result<Reply, Failure> {
        let mut running = match self.running.take() {
            Some(r) => r,
            None => self.start(go)?,
        };
        ask.send(&mut running.ask).map_err(|_| Failure::Gone)?;
        let reply = running.wait(self.patience, go)?;
        self.running = Some(running);
        Ok(reply)
    }

    /// Báo một điều không cần trả lời.
    pub fn tell(&mut self, ask: &Ask) {
        if self.running.as_mut().is_some_and(|r| ask.send(&mut r.ask).is_err()) {
            self.running = None;
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};
    use std::ptr::null;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS};

    use super::Pace;

    pub fn prepare(command: &mut Command, pace: Pace) {
        let class = if pace == Pace::Idle { IDLE_PRIORITY_CLASS } else { BELOW_NORMAL_PRIORITY_CLASS };
        command.creation_flags(CREATE_NO_WINDOW | class);
    }

    /// Để chương trình phụ chết theo khi chương trình này kết thúc, kể cả khi bị tắt ngang trong lúc nó đang treo.
    /// Không làm được thì nó vẫn tự thoát khi thấy stdin đóng, trừ lúc đang treo.
    pub fn tie(child: &Child) {
        // Không bao giờ đóng: Windows đóng khi chương trình này kết thúc, và đó là lúc tắt cả nhóm.
        static GROUP: OnceLock<usize> = OnceLock::new();
        let group = *GROUP.get_or_init(|| {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `limits` đúng kiểu và đúng cỡ với loại thông tin được đặt. Handle rỗng thì hai hàm chỉ báo lỗi.
            unsafe {
                let group = CreateJobObjectW(null(), null());
                let size = size_of_val(&limits) as u32;
                SetInformationJobObject(group, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
                group as usize
            }
        });
        // SAFETY: handle của `child` còn mở; handle của nhóm không bao giờ bị đóng.
        unsafe { AssignProcessToJobObject(group as _, child.as_raw_handle()) };
    }
}
