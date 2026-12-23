//! Màu, chữ và cách vẽ cửa sổ.
#![allow(unsafe_code)]

use std::ptr::null_mut;

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, GetClientRect, HICON};

use crate::content::needle::Snippet;
use crate::format::{date, size, split_path};
use crate::history::Past;
use crate::view::{Line, ROWS, Symbol};

/// Kích thước ở 96 DPI.
pub const WIDTH: i32 = 680;
pub const INPUT: i32 = 60;
pub const ROW: i32 = 48;
pub const FOOTER: i32 = 28;
pub const EDIT_LEFT: i32 = 54;
pub const EDIT_HEIGHT: i32 = 30;
const ICON: i32 = 32;
const MARGIN: i32 = 16;
const TEXT_LEFT: i32 = 60;
const DETAILS: i32 = 96;

/// Chiều cao cửa sổ khi có `rows` dòng, ở 96 DPI.
pub fn height(rows: usize) -> i32 {
    INPUT + rows.min(ROWS) as i32 * ROW + FOOTER
}

pub fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

/// Dòng kết quả ở độ cao `y` (điểm ảnh); có thể lớn hơn số dòng đang có.
pub fn row_at(y: i32, dpi: u32) -> Option<usize> {
    usize::try_from((y - scale(INPUT, dpi)).div_euclid(scale(ROW, dpi))).ok()
}

const fn rgb(hex: u32) -> COLORREF {
    (hex & 0xFF) << 16 | hex & 0xFF00 | hex >> 16
}

pub struct Colors {
    pub back: COLORREF,
    pub text: COLORREF,
    dim: COLORREF,
    selected: COLORREF,
    line: COLORREF,
}

const LIGHT: Colors = Colors {
    back: rgb(0xFFFFFF),
    text: rgb(0x1B1B1B),
    dim: rgb(0x666666),
    selected: rgb(0xE5EDF9),
    line: rgb(0xCCCCCC),
};
const DARK: Colors = Colors {
    back: rgb(0x202020),
    text: rgb(0xF3F3F3),
    dim: rgb(0xA6A6A6),
    selected: rgb(0x34404F),
    line: rgb(0x4A4A4A),
};

pub struct Font(HFONT);

impl Font {
    pub fn raw(&self) -> HFONT {
        self.0
    }

    pub fn new(name: &str, height: i32, dpi: u32) -> Self {
        let (height, name) = (-scale(height, dpi), wide(name));
        let (charset, quality) = (u32::from(DEFAULT_CHARSET), u32::from(CLEARTYPE_QUALITY));
        // SAFETY: tên font kết thúc bằng 0.
        Self(unsafe {
            CreateFontW(height, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, charset, 0, 0, quality, 0, name.as_ptr())
        })
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: font do ta tạo; cửa sổ và DC đã thôi dùng.
        unsafe { DeleteObject(self.0) };
    }
}

pub struct Brush(pub HBRUSH);

impl Brush {
    fn new(color: COLORREF) -> Self {
        // SAFETY: không nhận con trỏ.
        Self(unsafe { CreateSolidBrush(color) })
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: cọ do ta tạo; DC đã thôi dùng.
        unsafe { DeleteObject(self.0) };
    }
}

/// Mọi thứ cần để vẽ, ứng với một DPI và một giao diện sáng/tối.
pub struct Look {
    pub dpi: u32,
    pub colors: Colors,
    pub back: Brush,
    selected: Brush,
    line: Brush,
    input: Font,
    name: Font,
    small: Font,
    symbol: Font,
}

impl Look {
    pub fn new(dpi: u32, dark: bool) -> Self {
        let colors = if dark { DARK } else { LIGHT };
        Self {
            dpi,
            back: Brush::new(colors.back),
            selected: Brush::new(colors.selected),
            line: Brush::new(colors.line),
            colors,
            input: Font::new("Segoe UI", 21, dpi),
            name: Font::new("Segoe UI", 15, dpi),
            small: Font::new("Segoe UI", 12, dpi),
            // Có sẵn trên Windows 10 và 11.
            symbol: Font::new("Segoe MDL2 Assets", 18, dpi),
        }
    }

    pub fn input_font(&self) -> HFONT {
        self.input.0
    }

    fn px(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
}

pub struct Row<'a> {
    pub line: Line<'a>,
    pub icon: Option<HICON>,
    pub selected: bool,
}

pub struct Frame<'a> {
    pub rows: Vec<Row<'a>>,
    pub footer: String,
    pub utc_offset: i32,
}

/// Vẽ ra bộ đệm rồi mới chép lên màn hình, để không nháy.
pub fn paint(window: HWND, look: &Look, frame: &Frame) {
    let mut client = RECT::default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: gọi trong WM_PAINT; mọi đối tượng tạo ra đều được trả lại trước EndPaint.
    unsafe {
        let screen = BeginPaint(window, &mut ps);
        GetClientRect(window, &mut client);
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
        let old = SelectObject(memory, bitmap);
        let font = GetCurrentObject(memory, OBJ_FONT as u32);
        SetBkMode(memory, TRANSPARENT as i32);
        Canvas { dc: memory, look }.draw(client, frame);
        BitBlt(screen, 0, 0, client.right, client.bottom, memory, 0, 0, SRCCOPY);
        SelectObject(memory, font);
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(window, &ps);
    }
}

struct Canvas<'a> {
    dc: HDC,
    look: &'a Look,
}

impl Canvas<'_> {
    fn fill(&self, area: RECT, brush: &Brush) {
        // SAFETY: DC và cọ còn sống.
        unsafe { FillRect(self.dc, &area, brush.0) };
    }

    fn text(&self, text: &[u16], mut area: RECT, font: &Font, color: COLORREF, style: DRAW_TEXT_FORMAT) {
        if text.is_empty() {
            return;
        }
        let style = style | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER;
        // SAFETY: độ dài chữ khớp với mảng; DC và font còn sống.
        unsafe {
            SelectObject(self.dc, font.0);
            SetTextColor(self.dc, color);
            DrawTextW(self.dc, text.as_ptr(), text.len() as i32, &mut area, style);
        }
    }

    fn draw(&self, client: RECT, frame: &Frame) {
        let (look, colors) = (self.look, &self.look.colors);
        let px = |n| look.px(n);
        self.fill(client, &look.back);
        let glass = RECT { left: px(18), top: 0, right: px(EDIT_LEFT), bottom: px(INPUT) };
        self.text(&[0xE721], glass, &look.symbol, colors.dim, DT_LEFT);
        if !frame.rows.is_empty() {
            self.fill(RECT { top: px(INPUT) - 1, bottom: px(INPUT), ..client }, &look.line);
        }
        for (i, row) in frame.rows.iter().enumerate() {
            let top = px(INPUT) + i as i32 * px(ROW);
            self.row(RECT { top, bottom: top + px(ROW), ..client }, row, frame.utc_offset);
        }
        let foot =
            RECT { left: px(MARGIN), top: client.bottom - px(FOOTER), right: client.right - px(MARGIN), ..client };
        self.text(&utf16(&frame.footer), foot, &look.small, colors.dim, DT_LEFT | DT_END_ELLIPSIS);
        // SAFETY: DC và cọ còn sống.
        unsafe { FrameRect(self.dc, &client, look.line.0) };
    }

    fn width(&self, text: &[u16], font: &Font) -> i32 {
        let mut size = SIZE::default();
        // SAFETY: độ dài chữ khớp với mảng; `size` là nơi nhận; DC và font còn sống.
        unsafe {
            SelectObject(self.dc, font.0);
            GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32, &mut size);
        }
        size.cx
    }

    /// Đoạn chữ mờ, riêng phần khớp thì rõ.
    fn snippet(&self, s: &Snippet, mut area: RECT) {
        let (font, colors) = (&self.look.small, &self.look.colors);
        let parts = [
            (&s.text[..s.hit.start], colors.dim),
            (&s.text[s.hit.clone()], colors.text),
            (&s.text[s.hit.end..], colors.dim),
        ];
        for (part, color) in parts {
            if area.left >= area.right {
                return;
            }
            let part = utf16(part);
            self.text(&part, area, font, color, DT_LEFT | DT_END_ELLIPSIS);
            area.left += self.width(&part, font);
        }
    }

    fn row(&self, area: RECT, row: &Row, utc_offset: i32) {
        let (look, colors) = (self.look, &self.look.colors);
        let px = |n| look.px(n);
        if row.selected {
            self.fill(area, &look.selected);
        }
        if let Some(icon) = row.icon {
            let (x, y, side) = (area.left + px(MARGIN), area.top + (px(ROW) - px(ICON)) / 2, px(ICON));
            // SAFETY: icon còn nằm trong bộ nhớ đệm suốt lời gọi.
            unsafe { DrawIconEx(self.dc, x, y, icon, side, side, 0, null_mut(), DI_NORMAL) };
        }
        let right = area.right - px(MARGIN);
        let split = right - px(DETAILS);
        let upper = RECT { top: area.top + px(5), bottom: area.top + px(26), ..area };
        let lower = RECT { top: area.top + px(25), bottom: area.top + px(43), ..area };
        let words = |r: RECT| RECT { left: area.left + px(TEXT_LEFT), right: split - px(8), ..r };
        let details = |r: RECT| RECT { left: split, right, ..r };
        // Dòng chỉ có một câu, kèm ký hiệu thay cho icon.
        let sentence = |symbol: u16, label: &str| {
            let glass = RECT { left: area.left + px(MARGIN), right: area.left + px(MARGIN + ICON), ..area };
            self.text(&[symbol], glass, &look.symbol, colors.dim, DT_CENTER);
            let words = RECT { left: area.left + px(TEXT_LEFT), right, ..area };
            self.text(&utf16(label), words, &look.name, colors.text, DT_LEFT | DT_END_ELLIPSIS);
        };
        let app = |name: &str| {
            self.text(&utf16(name), words(upper), &look.name, colors.text, DT_LEFT | DT_END_ELLIPSIS);
            self.text(&utf16("Ứng dụng"), words(lower), &look.small, colors.dim, DT_LEFT);
        };
        let (path, hit, snippet) = match row.line {
            Line::App(a) => return app(&a.name),
            Line::Offer(c) | Line::Card(c) if c.note.is_empty() => return sentence(symbol(c.symbol), &c.main),
            Line::Offer(c) | Line::Card(c) => {
                let side = RECT { left: area.left + px(MARGIN), right: area.left + px(MARGIN + ICON), ..area };
                self.text(&[symbol(c.symbol)], side, &look.symbol, colors.dim, DT_CENTER);
                let wide = |r: RECT| RECT { right, ..words(r) };
                self.text(&utf16(&c.main), wide(upper), &look.name, colors.text, DT_LEFT | DT_END_ELLIPSIS);
                return self.text(&utf16(&c.note), wide(lower), &look.small, colors.dim, DT_LEFT | DT_END_ELLIPSIS);
            }
            // Ký hiệu đồng hồ quay ngược.
            Line::Past(Past::Query(text)) => return sentence(0xE81C, text),
            Line::Past(Past::Opened(item, last)) => {
                let last = u32::try_from(*last).unwrap_or(u32::MAX);
                self.text(&utf16("Đã mở"), details(upper), &look.small, colors.dim, DT_RIGHT);
                self.text(&utf16(&date(last, utc_offset)), details(lower), &look.small, colors.dim, DT_RIGHT);
                if let Some(name) = &item.app {
                    return app(name);
                }
                (&item.path, None, None)
            }
            Line::File(hit, snippet) => (&hit.path, Some(hit), snippet),
        };
        let (name, folder) = split_path(path);
        let (name, folder) = (wtf8_to_utf16(name), wtf8_to_utf16(folder));
        self.text(&name, words(upper), &look.name, colors.text, DT_LEFT | DT_END_ELLIPSIS);
        if let Some(snippet) = snippet {
            // Thư mục đứng sau tên, nhường dòng dưới cho đoạn chữ khớp.
            let after = words(upper).left + self.width(&name, &look.name) + px(10);
            let beside = RECT { left: after, ..words(upper) };
            if beside.right - beside.left > px(60) {
                self.text(&folder, beside, &look.small, colors.dim, DT_LEFT | DT_PATH_ELLIPSIS);
            }
            self.snippet(snippet, words(lower));
        } else {
            self.text(&folder, words(lower), &look.small, colors.dim, DT_LEFT | DT_PATH_ELLIPSIS);
        }
        let Some(hit) = hit else { return };
        let what = if hit.is_dir { "Thư mục".into() } else { size(hit.size) };
        self.text(&utf16(&what), details(upper), &look.small, colors.dim, DT_RIGHT);
        if hit.mtime > 0 {
            self.text(&utf16(&date(hit.mtime, utc_offset)), details(lower), &look.small, colors.dim, DT_RIGHT);
        }
    }
}

/// Mã trong font Segoe MDL2 Assets.
fn symbol(s: Symbol) -> u16 {
    match s {
        Symbol::Search => 0xE721,
        Symbol::Web => 0xE774,
        Symbol::Calculator => 0xE8EF,
        Symbol::Dictionary => 0xE82D,
    }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
