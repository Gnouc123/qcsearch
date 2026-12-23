//! Lấy chữ từ file Word, Excel, PowerPoint (docx, xlsx, pptx).

use std::io::{self, Read, Seek};
use std::ops::ControlFlow;

use super::Sink;
use super::zip::Archive;

/// Tổng số byte được giải nén từ một file, để tránh file bẫy.
pub const MAX_UNPACKED: u64 = 200 << 20;
/// Chữ dài hơn mức này được đưa đi từng phần.
const RUN: usize = 64 << 10;
/// Chỉ cần tên thẻ và vài thuộc tính đầu.
const TAG: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Office {
    Word,
    Excel,
    PowerPoint,
}

impl Office {
    /// Thứ tự đọc của một phần trong file nén; `None` nếu phần đó không chứa chữ của người dùng.
    fn order(self, name: &str) -> Option<u8> {
        let name = name.strip_suffix(".xml")?;
        let within = |folder: &str| name.strip_prefix(folder).is_some_and(|n| !n.contains('/'));
        match self {
            Self::Word => {
                let part = name.strip_prefix("word/")?;
                match part {
                    "document" => Some(0),
                    "footnotes" | "endnotes" | "comments" => Some(2),
                    _ if !part.contains('/') && (part.starts_with("header") || part.starts_with("footer")) => Some(1),
                    _ => None,
                }
            }
            Self::Excel if name == "xl/sharedStrings" => Some(0),
            Self::Excel => within("xl/worksheets/").then_some(1),
            Self::PowerPoint if within("ppt/slides/") => Some(0),
            Self::PowerPoint => within("ppt/notesSlides/").then_some(1),
        }
    }
}

pub fn read(file: impl Read + Seek, kind: Office, sink: Sink) -> io::Result<()> {
    let mut archive = Archive::open(file)?;
    let mut parts: Vec<_> = (0..archive.entries.len())
        .filter_map(|i| {
            let name = &archive.entries[i].name;
            // Tên ngắn trước để trang 2 đứng trước trang 10.
            Some((kind.order(name)?, name.len(), name.clone(), i))
        })
        .collect();
    if parts.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    parts.sort_unstable();
    let mut left = MAX_UNPACKED;
    for (.., i) in parts {
        let mut xml = Xml { cells: kind == Office::Excel, ..Xml::default() };
        if archive.read(i, &mut left, |bytes| xml.feed(bytes, sink))?.is_break() || sink(" ").is_break() {
            break;
        }
    }
    Ok(())
}

#[derive(Default, PartialEq)]
enum State {
    #[default]
    Text,
    Tag,
    /// Trong giá trị thuộc tính, chờ dấu nháy đóng.
    Quoted(u8),
}

/// Đọc XML từng khối, chỉ giữ chữ người dùng nhìn thấy.
#[derive(Default)]
struct Xml {
    /// Bảng tính: ô số nằm trong thẻ `v`.
    cells: bool,
    state: State,
    tag: Vec<u8>,
    run: Vec<u8>,
    /// Đang trong thẻ chứa chữ.
    keep: bool,
    /// Giá trị của ô hiện tại là số thứ tự của chữ dùng chung, không phải chữ.
    index: bool,
    /// Trong phần phiên âm.
    phonetic: bool,
}

impl Xml {
    fn feed(&mut self, bytes: &[u8], sink: Sink) -> ControlFlow<()> {
        let mut rest = bytes;
        while !rest.is_empty() {
            match self.state {
                State::Text => {
                    let end = memchr::memchr(b'<', rest);
                    let text = &rest[..end.unwrap_or(rest.len())];
                    if self.keep && !self.phonetic {
                        self.run.extend(text);
                    }
                    if end.is_some() {
                        self.flush(sink)?;
                        self.state = State::Tag;
                    } else if self.run.len() > RUN {
                        self.flush_part(sink)?;
                    }
                    rest = &rest[(text.len() + 1).min(rest.len())..];
                }
                State::Tag => {
                    let end = memchr::memchr3(b'>', b'"', b'\'', rest);
                    let upto = end.map_or(rest.len(), |i| i + 1);
                    self.remember(&rest[..upto]);
                    match end.map(|i| rest[i]) {
                        Some(b'>') => {
                            self.state = State::Text;
                            self.tag(sink)?;
                            self.tag.clear();
                        }
                        Some(quote) => self.state = State::Quoted(quote),
                        None => {}
                    }
                    rest = &rest[upto..];
                }
                State::Quoted(quote) => {
                    let end = memchr::memchr(quote, rest);
                    let upto = end.map_or(rest.len(), |i| i + 1);
                    self.remember(&rest[..upto]);
                    if end.is_some() {
                        self.state = State::Tag;
                    }
                    rest = &rest[upto..];
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn remember(&mut self, bytes: &[u8]) {
        let room = TAG.saturating_sub(self.tag.len());
        // Luôn biết thẻ có tự đóng (`/>`) hay không, kể cả khi thẻ dài.
        if bytes.len() > room {
            self.tag.truncate(TAG);
            self.tag.extend(&bytes[..room]);
            self.tag.extend(&bytes[bytes.len().saturating_sub(2).max(room)..]);
        } else {
            self.tag.extend(bytes);
        }
    }

    /// Xử lý một thẻ vừa đọc xong, gồm cả dấu `>`.
    fn tag(&mut self, sink: Sink) -> ControlFlow<()> {
        let tag = self.tag.as_slice();
        let (close, tag) = tag.strip_prefix(b"/").map_or((false, tag), |t| (true, t));
        let single = tag.ends_with(b"/>");
        let end = tag.iter().position(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>')).unwrap_or(tag.len());
        let name = &tag[..end];
        // Bỏ tiền tố như `w:`, `a:`.
        let name = memchr::memchr(b':', name).map_or(name, |i| &name[i + 1..]);
        let open = !close && !single;
        match name {
            b"t" => self.keep = open,
            b"v" if self.cells => self.keep = open && !self.index,
            b"rPh" => self.phonetic = open,
            b"c" if self.cells && !close => {
                let has = |kind: &[u8]| memchr::memmem::find(tag, kind).is_some();
                self.index = has(b" t=\"s\"") || has(b" t=\"b\"") || has(b" t=\"e\"");
            }
            _ => {}
        }
        let space = match name {
            b"p" | b"si" | b"c" | b"tc" => close,
            b"tab" | b"br" | b"cr" => !close,
            _ => false,
        };
        if space { sink(" ") } else { ControlFlow::Continue(()) }
    }

    fn flush(&mut self, sink: Sink) -> ControlFlow<()> {
        if self.run.is_empty() {
            return ControlFlow::Continue(());
        }
        let run = std::mem::take(&mut self.run);
        sink(&unescape(&String::from_utf8_lossy(&run)))
    }

    /// Đưa đi phần chữ đã đủ, giữ lại đuôi có thể đang dở một chữ hoặc một mã `&...;`.
    fn flush_part(&mut self, sink: Sink) -> ControlFlow<()> {
        let mut cut = self.run.len() - 32;
        while cut > 0 && !self.run[cut].is_ascii_whitespace() {
            cut -= 1;
        }
        if cut == 0 {
            // Không có dấu cách nào trong cả đoạn dài: không phải chữ bình thường.
            cut = self.run.len();
        }
        let later = self.run.split_off(cut);
        self.flush(sink)?;
        self.run = later;
        ControlFlow::Continue(())
    }
}

fn unescape(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains('&') {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut parts = s.split('&');
    out += parts.next().unwrap_or_default();
    for part in parts {
        let decoded = part.split_once(';').and_then(|(code, rest)| {
            let c = match code {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = code.strip_prefix('#')?;
                    let n = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(n.ok()?)?
                }
            };
            Some((c, rest))
        });
        match decoded {
            Some((c, rest)) => {
                out.push(c);
                out += rest;
            }
            None => {
                out.push('&');
                out += part;
            }
        }
    }
    out.into()
}
