//! Lời trao đổi giữa giao diện và hai chương trình phụ của nó (nhận dạng chữ trong ảnh, đọc PDF), qua stdin và
//! stdout của chúng.
//!
//! Mỗi gói: 1 byte loại, 4 byte độ dài (byte thấp trước), rồi nội dung.

use std::io::{self, Read, Write};

/// Giới hạn mỗi gói; chữ của một trang dài hơn thế này là vô lý.
const MAX: u32 = 4 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Mở một file. `letters` là số chữ đã đọc được từ PDF theo cách thường; 0 với ảnh.
    Open { path: Vec<u8>, letters: u32 },
    /// Nhận dạng một trang của file vừa mở, đếm từ 0.
    Page(u32),
    /// Đọc chữ có sẵn trong một PDF, từng đoạn một.
    Words(Vec<u8>),
    /// Đoạn chữ tiếp theo.
    More,
    /// Không cần đọc tiếp file này. Không có trả lời.
    Enough,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Đã sẵn sàng. Gửi đúng một lần, lúc mới chạy.
    Ready,
    /// Số trang cần nhận dạng. 0 nếu file không cần: ảnh quá nhỏ, hoặc PDF đã có chữ.
    Pages(u32),
    Text(String),
    /// File hỏng, có mật khẩu, hoặc máy không đọc được loại này.
    Bad,
    /// Đã đưa hết chữ của PDF.
    End,
    /// PDF đọc được nhưng không có chữ nào, có thể là bản quét.
    Empty,
}

fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn send(to: &mut impl Write, kind: u8, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len()).ok().filter(|n| *n <= MAX).ok_or_else(bad)?;
    to.write_all(&[&[kind], &len.to_le_bytes()[..], body].concat())?;
    to.flush()
}

/// `None` nếu bên kia đã đóng.
fn receive(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut kind = [0];
    if from.read(&mut kind)? == 0 {
        return Ok(None);
    }
    let mut len = [0; 4];
    from.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX {
        return Err(bad());
    }
    let mut body = vec![0; len as usize];
    from.read_exact(&mut body)?;
    Ok(Some((kind[0], body)))
}

fn number(body: &[u8]) -> io::Result<u32> {
    body.try_into().map(u32::from_le_bytes).map_err(|_| bad())
}

impl Ask {
    pub fn send(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Open { path, letters } => send(to, 1, &[&letters.to_le_bytes()[..], path].concat()),
            Self::Page(n) => send(to, 2, &n.to_le_bytes()),
            Self::Words(path) => send(to, 3, path),
            Self::More => send(to, 4, &[]),
            Self::Enough => send(to, 5, &[]),
        }
    }

    pub fn receive(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((kind, body)) = receive(from)? else { return Ok(None) };
        Ok(Some(match kind {
            1 => {
                let (letters, path) = body.split_at_checked(4).ok_or_else(bad)?;
                Self::Open { path: path.to_vec(), letters: number(letters)? }
            }
            2 => Self::Page(number(&body)?),
            3 => Self::Words(body),
            4 => Self::More,
            5 => Self::Enough,
            _ => return Err(bad()),
        }))
    }
}

impl Reply {
    pub fn send(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Ready => send(to, 1, &[]),
            Self::Pages(n) => send(to, 2, &n.to_le_bytes()),
            Self::Text(text) => send(to, 3, text.as_bytes()),
            Self::Bad => send(to, 4, &[]),
            Self::End => send(to, 5, &[]),
            Self::Empty => send(to, 6, &[]),
        }
    }

    pub fn receive(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((kind, body)) = receive(from)? else { return Ok(None) };
        Ok(Some(match kind {
            1 => Self::Ready,
            2 => Self::Pages(number(&body)?),
            3 => Self::Text(String::from_utf8(body).map_err(|_| bad())?),
            4 => Self::Bad,
            5 => Self::End,
            6 => Self::Empty,
            _ => return Err(bad()),
        }))
    }
}
