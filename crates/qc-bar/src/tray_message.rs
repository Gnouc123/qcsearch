//! Đọc các gói `WM_COPYDATA` mà ứng dụng gửi tới `Shell_TrayWnd`, và soạn tin báo chuột gửi lại.
//!
//! Dữ liệu đến từ chương trình lạ: sai độ dài hay sai dấu hiệu thì bỏ cả gói, không đoán.

/// `dwData` của các loại gói.
pub const APPBAR: usize = 0;
pub const ICON: usize = 1;
pub const ICON_PLACE: usize = 3;

const MARK: u32 = 0x3475_3423;
/// Gói biểu tượng có bố cục 32 bit, kể cả trên Windows 64 bit.
const ICON_BYTES: usize = 960;
/// Windows 10 gửi 1484 byte: sau phần ta đọc còn đường dẫn chương trình. Dài hơn nhiều thì không phải gói này.
const ICON_MOST: usize = 4096;
const PLACE_BYTES: usize = 40;

const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_INFO: u32 = 16;
const NIF_GUID: u32 = 32;
const NIS_HIDDEN: u32 = 1;

/// Biểu tượng nào. Có GUID thì GUID quyết định, không thì cửa sổ và số.
#[derive(Debug, Clone, Copy, Default, Eq)]
pub struct Id {
    pub window: u32,
    pub number: u32,
    pub guid: u128,
}

impl PartialEq for Id {
    fn eq(&self, other: &Self) -> bool {
        if self.guid != 0 || other.guid != 0 {
            self.guid == other.guid
        } else {
            (self.window, self.number) == (other.window, other.number)
        }
    }
}

/// Phần có trong gói; `None` là giữ như cũ.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub callback: Option<u32>,
    /// Mã `HICON`; 0 là bỏ hình.
    pub icon: Option<u32>,
    pub tip: Option<String>,
    pub hidden: Option<bool>,
    /// Tiêu đề và lời của bong bóng.
    pub balloon: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Add(Id, Change),
    Modify(Id, Change),
    Delete(Id),
    Focus(Id),
    Version(Id, u32),
}

fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// Chuỗi UTF-16 trong ô cố định; không có số 0 kết thúc thì lấy hết ô.
fn text(data: &[u8], at: usize, units: usize) -> Option<String> {
    let units: Vec<u16> =
        data.get(at..at + units * 2)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
    Some(String::from_utf16_lossy(&units[..end]))
}

fn guid(data: &[u8], at: usize) -> Option<u128> {
    Some(u128::from_le_bytes(data.get(at..at + 16)?.try_into().ok()?))
}

/// Gói loại [`ICON`].
pub fn parse(data: &[u8]) -> Option<Message> {
    if !(ICON_BYTES..=ICON_MOST).contains(&data.len()) || number(data, 0)? != MARK {
        return None;
    }
    let what = number(data, 4)?;
    let flags = number(data, 20)?;
    let has = |flag| flags & flag != 0;
    let id = Id {
        window: number(data, 12)?,
        number: number(data, 16)?,
        guid: if has(NIF_GUID) { guid(data, 944)? } else { 0 },
    };
    let change = || {
        // `dwState` chỉ có nghĩa ở những bit `dwStateMask` cho phép.
        let (state, mask) = (number(data, 288)?, number(data, 292)?);
        Some(Change {
            callback: if has(NIF_MESSAGE) { Some(number(data, 24)?) } else { None },
            icon: if has(NIF_ICON) { Some(number(data, 28)?) } else { None },
            tip: if has(NIF_TIP) { Some(text(data, 32, 128)?) } else { None },
            hidden: (has(NIF_STATE) && mask & NIS_HIDDEN != 0).then_some(state & NIS_HIDDEN != 0),
            balloon: if has(NIF_INFO) { Some((text(data, 812, 64)?, text(data, 296, 256)?)) } else { None },
        })
    };
    Some(match what {
        0 => Message::Add(id, change()?),
        1 => Message::Modify(id, change()?),
        2 => Message::Delete(id),
        3 => Message::Focus(id),
        4 => Message::Version(id, number(data, 808)?),
        _ => return None,
    })
}

/// Gói loại [`ICON_PLACE`]: ứng dụng hỏi biểu tượng của nó ở đâu. Trả về biểu tượng, và đúng nếu hỏi góc trên
/// bên trái, sai nếu hỏi góc dưới bên phải.
pub fn parse_place(data: &[u8]) -> Option<(Id, bool)> {
    if data.len() < PLACE_BYTES || data.len() > ICON_MOST || number(data, 0)? != MARK {
        return None;
    }
    let first = match number(data, 4)? {
        1 => true,
        2 => false,
        _ => return None,
    };
    let id = Id { window: number(data, 16)?, number: number(data, 20)?, guid: guid(data, 24)? };
    Some((id, first))
}

/// Chuột làm gì trên biểu tượng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Move,
    LeftDown,
    LeftUp,
    LeftDouble,
    RightDown,
    RightUp,
    MiddleDown,
    MiddleUp,
}

/// Các tin phải gửi cho ứng dụng, mỗi tin là `(wParam, lParam)`, tùy bản mà nó đã khai.
pub fn mouse_messages(version: u32, number: u32, mouse: Mouse, (x, y): (i32, i32)) -> Vec<(usize, isize)> {
    const CONTEXT: u32 = 0x7B;
    /// `NIN_SELECT`.
    const SELECT: u32 = 0x400;
    let codes: &[u32] = match mouse {
        Mouse::Move => &[0x200],
        Mouse::LeftDown => &[0x201],
        Mouse::LeftUp if version >= 3 => &[0x202, SELECT],
        Mouse::LeftUp => &[0x202],
        Mouse::LeftDouble => &[0x203],
        Mouse::RightDown => &[0x204],
        Mouse::RightUp if version >= 3 => &[0x205, CONTEXT],
        Mouse::RightUp => &[0x205],
        Mouse::MiddleDown => &[0x207],
        Mouse::MiddleUp => &[0x208],
    };
    let pair = |low: u32, high: u32| (high & 0xFFFF) << 16 | low & 0xFFFF;
    let send = |code: &u32| match version {
        4 => (pair(x as u32, y as u32) as usize, pair(*code, number) as isize),
        _ => (number as usize, *code as isize),
    };
    codes.iter().map(send).collect()
}
