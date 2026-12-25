//! Nhờ `qcsearch-ocr.exe` nhận dạng chữ trong ảnh và PDF quét.

use std::path::PathBuf;
use std::time::Duration;

use qc_core::picture::{Ask, Reply};

pub use super::program::Pace;
use super::program::{Failure, Program};
use super::texts::Known;

/// Tên chương trình nhận dạng, nằm cạnh QCsearch.
pub const PROGRAM: &str = "qcsearch-ocr.exe";
/// Lâu hơn thế này cho một trang thì coi như file làm treo bộ nhận dạng.
const PATIENCE: Duration = Duration::from_secs(180);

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

/// Chạy chương trình khi cần, và chạy lại nếu nó sập vì một file.
pub struct Helper(Program);

impl Helper {
    pub fn new(program: PathBuf, pace: Pace) -> Self {
        Self(Program::new(program, &[], pace, PATIENCE))
    }

    /// Tắt chương trình để trả bộ nhớ. Lần nhận dạng sau sẽ chạy lại nó.
    pub fn rest(&mut self) {
        self.0.rest();
    }

    /// `Ok(None)` nếu chương trình sập hoặc treo.
    fn ask(&mut self, ask: &Ask, go: &mut dyn FnMut() -> bool) -> Result<Option<Reply>, Stop> {
        match self.0.ask(ask, go) {
            Ok(reply) => Ok(Some(reply)),
            Err(Failure::Gone) => Ok(None),
            Err(Failure::Asked) => Err(Stop::Asked),
            Err(Failure::Unavailable) => Err(Stop::Unavailable),
        }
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
