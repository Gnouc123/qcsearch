//! Giao thức giữa giao diện và dịch vụ.
//!
//! Mỗi gói: 4 byte độ dài, rồi phiên bản, loại, số thứ tự và nội dung. Số theo thứ tự byte thấp trước.

pub const VERSION: u8 = 1;
/// Giới hạn mỗi gói, không tính 4 byte độ dài.
pub const MAX_FRAME: usize = 1 << 20;
/// Giới hạn chữ trong một truy vấn.
pub const MAX_QUERY: usize = 4096;
/// Số thư mục loại trừ tối đa.
pub const MAX_EXCLUDED: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadMessage;

impl std::fmt::Display for BadMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("gói tin không hợp lệ")
    }
}

impl std::error::Error for BadMessage {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Do giao diện đặt, câu trả lời mang lại đúng số này.
    pub id: u32,
    pub body: Ask,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Hủy lượt tìm trước nếu còn đang chạy.
    Search {
        limit: u16,
        utc_offset: i32,
        text: String,
    },
    /// Lấy các file cần đọc để tìm nội dung (`nd:`). Hủy lượt tìm trước, như `Search`.
    Content {
        utc_offset: i32,
        text: String,
        /// Nơi tìm khi `text` không có `path:`.
        folders: Vec<String>,
    },
    /// Hỏi các chữ gần giống khi `text` không có kết quả. Hủy lượt tìm trước, như `Search`.
    Similar {
        utc_offset: i32,
        text: String,
    },
    /// Đường dẫn các mục hay mở kèm điểm cộng, thay cho danh sách gửi lần trước. Không có câu trả lời.
    /// Xem [`crate::rank::usage_boost`].
    Usage(Vec<(Vec<u8>, u16)>),
    Status,
    /// Hỏi phạm vi lập chỉ mục, hoặc đổi nó rồi trả lại phạm vi mới.
    Scope(Option<Scope>),
}

/// Phần nào của máy được tìm. Giống nhau cho mọi kết nối và được dịch vụ ghi lại.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    /// Các ổ không lập chỉ mục.
    pub off: Vec<char>,
    /// Đường dẫn đầy đủ của các thư mục không hiện trong kết quả.
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub id: u32,
    pub body: Answer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Files {
        total: u64,
        /// Có ổ chưa quét xong nên kết quả có thể thiếu hoặc cũ.
        updating: bool,
        hits: Vec<FileHit>,
    },
    /// Danh sách dài được chia thành nhiều gói cùng số; gói cuối có `more` là `false`.
    Candidates {
        /// Tổng số file, kể cả phần bị bỏ bớt vì quá nhiều.
        total: u64,
        more: bool,
        /// Như ở `Files`.
        updating: bool,
        files: Vec<FileHit>,
    },
    /// Các cách sửa, tốt nhất trước. Mỗi cách gồm các cặp (chữ đã bỏ dấu, chữ thay vào),
    /// xem [`crate::query::with_words`].
    Similar(Vec<Vec<(String, String)>>),
    BadQuery(String),
    Status(Vec<DriveStatus>),
    /// `problem` khác rỗng: đã áp dụng nhưng không ghi lại được.
    Scope {
        scope: Scope,
        problem: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHit {
    /// WTF-8, xem [`crate::text::wtf8_to_utf16`].
    pub path: Vec<u8>,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveStatus {
    pub letter: char,
    pub state: DriveState,
    pub entries: u32,
    /// Lỗi gần nhất, rỗng nếu không có.
    pub problem: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DriveState {
    /// Đang quét lần đầu, chưa tìm được.
    Scanning = 0,
    Ready = 1,
    /// Đang quét lại; vẫn tìm được trên chỉ mục cũ.
    Updating = 2,
    Failed = 3,
    /// Người dùng không cho lập chỉ mục ổ này.
    Off = 4,
}

impl DriveState {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::Scanning, Self::Ready, Self::Updating, Self::Failed, Self::Off].into_iter().find(|s| *s as u8 == n)
    }
}

/// Độ dài phần còn lại của gói.
pub fn frame_len(head: [u8; 4]) -> Result<usize, BadMessage> {
    Some(u32::from_le_bytes(head) as usize).filter(|n| (1..=MAX_FRAME).contains(n)).ok_or(BadMessage)
}

struct Writer(Vec<u8>);

impl Writer {
    fn new(kind: u8, id: u32) -> Self {
        let mut w = Self(vec![0; 4]);
        w.0.extend([VERSION, kind]);
        w.0.extend(id.to_le_bytes());
        w
    }

    /// Độ dài 4 byte rồi nội dung.
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend((b.len() as u32).to_le_bytes());
        self.0.extend(b);
    }

    /// Danh sách file, bỏ bớt phần cuối nếu không vừa gói.
    fn files(&mut self, files: &[FileHit]) {
        for f in files {
            if self.0.len() + f.path.len() + FILE_OVERHEAD > MAX_FRAME {
                break;
            }
            self.0.push(u8::from(f.is_dir));
            self.0.extend(f.size.to_le_bytes());
            self.0.extend(f.mtime.to_le_bytes());
            self.bytes(&f.path);
        }
        // Byte kết thúc, để gói bị cắt giữa hai mục cũng bị phát hiện.
        self.0.push(END);
    }

    fn scope(&mut self, s: &Scope) {
        let off = &s.off[..s.off.len().min(26)];
        self.0.push(off.len() as u8);
        self.0.extend(off.iter().map(|c| *c as u8));
        let excluded = &s.excluded[..s.excluded.len().min(MAX_EXCLUDED)];
        self.0.push(excluded.len() as u8);
        excluded.iter().for_each(|e| self.bytes(e.as_bytes()));
    }

    fn finish(mut self) -> Vec<u8> {
        let len = (self.0.len() - 4) as u32;
        self.0[..4].copy_from_slice(&len.to_le_bytes());
        self.0
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], BadMessage> {
        let (now, later) = self.0.split_at_checked(n).ok_or(BadMessage)?;
        self.0 = later;
        Ok(now)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], BadMessage> {
        self.take(N)?.try_into().map_err(|_| BadMessage)
    }

    fn u8(&mut self) -> Result<u8, BadMessage> {
        Ok(self.array::<1>()?[0])
    }

    fn flag(&mut self) -> Result<bool, BadMessage> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(BadMessage),
        }
    }

    fn u32(&mut self) -> Result<u32, BadMessage> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, BadMessage> {
        self.array().map(u64::from_le_bytes)
    }

    fn bytes(&mut self) -> Result<&'a [u8], BadMessage> {
        let n = self.u32()?;
        self.take(n as usize)
    }

    fn text(&mut self) -> Result<String, BadMessage> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| BadMessage)
    }

    fn files(&mut self) -> Result<Vec<FileHit>, BadMessage> {
        let mut files = Vec::new();
        loop {
            let is_dir = match self.u8()? {
                END => return Ok(files),
                0 => false,
                1 => true,
                _ => return Err(BadMessage),
            };
            let (size, mtime) = (self.u64()?, self.u32()?);
            files.push(FileHit { path: self.bytes()?.to_vec(), is_dir, size, mtime });
        }
    }

    fn letter(&mut self) -> Result<char, BadMessage> {
        Some(self.u8()? as char).filter(char::is_ascii_uppercase).ok_or(BadMessage)
    }

    fn scope(&mut self) -> Result<Scope, BadMessage> {
        let off = (0..self.u8()?).map(|_| self.letter()).collect::<Result<_, _>>()?;
        let excluded = (0..self.u8()?).map(|_| self.text()).collect::<Result<_, _>>()?;
        Ok(Scope { off, excluded })
    }

    /// Kiểm tra phiên bản; trả về loại và số thứ tự.
    fn head(&mut self) -> Result<(u8, u32), BadMessage> {
        if self.u8()? != VERSION {
            return Err(BadMessage);
        }
        Ok((self.u8()?, self.u32()?))
    }

    fn end<T>(self, value: T) -> Result<T, BadMessage> {
        if self.0.is_empty() { Ok(value) } else { Err(BadMessage) }
    }
}

const SEARCH: u8 = 1;
const STATUS: u8 = 2;
const FILES: u8 = 1;
const BAD_QUERY: u8 = 2;
const DRIVES: u8 = 3;
const CONTENT: u8 = 3;
const CANDIDATES: u8 = 4;
const USAGE: u8 = 4;
const SCOPE: u8 = 5;
const SIMILAR: u8 = 6;
/// Số byte của một file trong gói, chưa kể đường dẫn.
const FILE_OVERHEAD: usize = 17;
/// Số byte của một mục hay mở trong gói, chưa kể đường dẫn.
const USAGE_OVERHEAD: usize = 7;

/// Chia danh sách thành các câu trả lời vừa một gói.
pub fn split_candidates(id: u32, total: u64, updating: bool, files: Vec<FileHit>) -> Vec<Response> {
    // Chừa chỗ cho phần đầu gói.
    let room = MAX_FRAME - 64;
    let mut parts = vec![Vec::new()];
    let mut used = 0;
    for f in files {
        let size = f.path.len() + FILE_OVERHEAD;
        if used + size > room {
            parts.push(Vec::new());
            used = 0;
        }
        used += size;
        if let Some(last) = parts.last_mut() {
            last.push(f);
        }
    }
    let last = parts.len() - 1;
    let answer = |(i, files)| Response { id, body: Answer::Candidates { total, more: i < last, updating, files } };
    parts.into_iter().enumerate().map(answer).collect()
}

impl Request {
    /// Cả gói, gồm 4 byte độ dài.
    pub fn encode(&self) -> Vec<u8> {
        match &self.body {
            Ask::Search { limit, utc_offset, text } => {
                let mut w = Writer::new(SEARCH, self.id);
                w.0.extend(limit.to_le_bytes());
                w.0.extend(utc_offset.to_le_bytes());
                w.bytes(text.as_bytes());
                w.finish()
            }
            Ask::Content { utc_offset, text, folders } => {
                let mut w = Writer::new(CONTENT, self.id);
                w.0.extend(utc_offset.to_le_bytes());
                w.bytes(text.as_bytes());
                let folders = &folders[..folders.len().min(usize::from(u8::MAX))];
                w.0.push(folders.len() as u8);
                folders.iter().for_each(|f| w.bytes(f.as_bytes()));
                w.finish()
            }
            Ask::Similar { utc_offset, text } => {
                let mut w = Writer::new(SIMILAR, self.id);
                w.0.extend(utc_offset.to_le_bytes());
                w.bytes(text.as_bytes());
                w.finish()
            }
            Ask::Usage(list) => {
                let mut w = Writer::new(USAGE, self.id);
                for (path, boost) in list {
                    // Phần cuối không vừa gói thì bỏ: mục hay mở nhất đứng trước.
                    if w.0.len() + path.len() + USAGE_OVERHEAD > MAX_FRAME {
                        break;
                    }
                    w.0.push(1);
                    w.0.extend(boost.to_le_bytes());
                    w.bytes(path);
                }
                w.0.push(END);
                w.finish()
            }
            Ask::Status => Writer::new(STATUS, self.id).finish(),
            Ask::Scope(new) => {
                let mut w = Writer::new(SCOPE, self.id);
                w.0.push(u8::from(new.is_some()));
                new.iter().for_each(|s| w.scope(s));
                w.finish()
            }
        }
    }

    /// `frame` không gồm 4 byte độ dài.
    pub fn decode(frame: &[u8]) -> Result<Self, BadMessage> {
        let mut r = Reader(frame);
        let (kind, id) = r.head()?;
        let body = match kind {
            SEARCH => Ask::Search {
                limit: u16::from_le_bytes(r.array()?),
                utc_offset: i32::from_le_bytes(r.array()?),
                text: r.text()?,
            },
            CONTENT => {
                let (utc_offset, text) = (i32::from_le_bytes(r.array()?), r.text()?);
                let folders = (0..r.u8()?).map(|_| r.text()).collect::<Result<_, _>>()?;
                Ask::Content { utc_offset, text, folders }
            }
            SIMILAR => Ask::Similar { utc_offset: i32::from_le_bytes(r.array()?), text: r.text()? },
            USAGE => {
                let mut list = Vec::new();
                loop {
                    match r.u8()? {
                        END => break Ask::Usage(list),
                        1 => {
                            let boost = u16::from_le_bytes(r.array()?);
                            list.push((r.bytes()?.to_vec(), boost));
                        }
                        _ => return Err(BadMessage),
                    }
                }
            }
            STATUS => Ask::Status,
            SCOPE => Ask::Scope(if r.flag()? { Some(r.scope()?) } else { None }),
            _ => return Err(BadMessage),
        };
        r.end(Self { id, body })
    }
}

impl Response {
    /// Cả gói, gồm 4 byte độ dài. Danh sách file quá dài thì bỏ bớt phần cuối cho vừa một gói.
    pub fn encode(&self) -> Vec<u8> {
        match &self.body {
            Answer::Files { total, updating, hits } => {
                let mut w = Writer::new(FILES, self.id);
                w.0.extend(total.to_le_bytes());
                w.0.push(u8::from(*updating));
                w.files(hits);
                w.finish()
            }
            Answer::Candidates { total, more, updating, files } => {
                let mut w = Writer::new(CANDIDATES, self.id);
                w.0.extend(total.to_le_bytes());
                w.0.extend([u8::from(*more), u8::from(*updating)]);
                w.files(files);
                w.finish()
            }
            Answer::Similar(list) => {
                let mut w = Writer::new(SIMILAR, self.id);
                let list = &list[..list.len().min(usize::from(u8::MAX))];
                w.0.push(list.len() as u8);
                for words in list {
                    let words = &words[..words.len().min(usize::from(u8::MAX))];
                    w.0.push(words.len() as u8);
                    for (old, new) in words {
                        w.bytes(old.as_bytes());
                        w.bytes(new.as_bytes());
                    }
                }
                w.finish()
            }
            Answer::BadQuery(why) => {
                let mut w = Writer::new(BAD_QUERY, self.id);
                w.bytes(why.as_bytes());
                w.finish()
            }
            Answer::Scope { scope, problem } => {
                let mut w = Writer::new(SCOPE, self.id);
                w.scope(scope);
                w.bytes(problem.as_bytes());
                w.finish()
            }
            Answer::Status(drives) => {
                let mut w = Writer::new(DRIVES, self.id);
                w.0.push(drives.len() as u8);
                for d in drives {
                    w.0.extend([d.letter as u8, d.state as u8]);
                    w.0.extend(d.entries.to_le_bytes());
                    w.bytes(d.problem.as_bytes());
                }
                w.finish()
            }
        }
    }

    /// `frame` không gồm 4 byte độ dài.
    pub fn decode(frame: &[u8]) -> Result<Self, BadMessage> {
        let mut r = Reader(frame);
        let (kind, id) = r.head()?;
        let body = match kind {
            FILES => {
                let (total, updating) = (r.u64()?, r.flag()?);
                Answer::Files { total, updating, hits: r.files()? }
            }
            CANDIDATES => {
                Answer::Candidates { total: r.u64()?, more: r.flag()?, updating: r.flag()?, files: r.files()? }
            }
            SIMILAR => {
                let mut list = Vec::new();
                for _ in 0..r.u8()? {
                    let mut words = Vec::new();
                    for _ in 0..r.u8()? {
                        words.push((r.text()?, r.text()?));
                    }
                    list.push(words);
                }
                Answer::Similar(list)
            }
            BAD_QUERY => Answer::BadQuery(r.text()?),
            SCOPE => Answer::Scope { scope: r.scope()?, problem: r.text()? },
            DRIVES => {
                let count = r.u8()?;
                let mut drives = Vec::new();
                for _ in 0..count {
                    let letter = r.letter()?;
                    let state = DriveState::from_u8(r.u8()?).ok_or(BadMessage)?;
                    drives.push(DriveStatus { letter, state, entries: r.u32()?, problem: r.text()? });
                }
                Answer::Status(drives)
            }
            _ => return Err(BadMessage),
        };
        r.end(Self { id, body })
    }
}

const END: u8 = 0xFF;
