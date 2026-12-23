//! Màu, chữ và cách vẽ cửa sổ.
#![allow(unsafe_code)]

use std::ptr::null_mut;

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::EM_GETRECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, GetClientRect, HICON, SendMessageW};

use crate::content::needle::Snippet;
use crate::format::{date, size, split_path};
use crate::glass::{Area, Picture, Tint};
use crate::history::Past;
use crate::view::{Line, ROWS, Scope, Symbol};

/// Kích thước ở 96 DPI.
pub const WIDTH: i32 = 680;
pub const INPUT: i32 = 60;
/// Hàng nút chọn mục, ngay dưới ô nhập.
const CHIPS: i32 = 38;
/// Phần trên cùng, luôn có.
const HEAD: i32 = INPUT + CHIPS;
pub const ROW: i32 = 48;
pub const FOOTER: i32 = 28;
pub const EDIT_LEFT: i32 = 54;
pub const EDIT_HEIGHT: i32 = 30;
const ICON: i32 = 32;
const MARGIN: i32 = 16;
const TEXT_LEFT: i32 = 60;
const DETAILS: i32 = 96;
/// Nút lọc và nút bánh răng ở bên phải ô nhập.
const BUTTON: i32 = 38;
/// Chỗ dành cho hai nút đó.
pub const EDIT_RIGHT: i32 = MARGIN + 2 * BUTTON;
const CORNER: i32 = 14;
const PLACEHOLDER: &str = "Tìm file, ứng dụng, chữ trong file, nghĩa của từ...";
/// Độ loang của nền mờ.
const HAZE: i32 = 56;
/// Độ đậm của lớp màu phủ lên nền mờ: đủ để đọc được chữ trên hình nền bất kỳ.
const TINT: u32 = 200;
/// Ánh sáng từ mép trên phủ xuống chừng này.
const SHEEN: i32 = 190;

/// Chiều cao cửa sổ khi có `rows` dòng, ở 96 DPI.
pub fn height(rows: usize) -> i32 {
    HEAD + rows.min(ROWS) as i32 * ROW + FOOTER
}

pub fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

/// Thứ nằm dưới con trỏ chuột.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// Dòng thứ mấy; có thể lớn hơn số dòng đang có.
    Row(usize),
    Scope(Scope),
    Filter,
    Menu,
}

const fn rgb(hex: u32) -> COLORREF {
    (hex & 0xFF) << 16 | hex & 0xFF00 | hex >> 16
}

pub struct Colors {
    pub back: u32,
    pub text: COLORREF,
    dim: COLORREF,
    /// Màu phủ và độ đậm của dòng, của nút đang chọn.
    selected: (u32, u32),
    line: (u32, u32),
    /// Viền quanh cửa sổ: màu, độ đậm ở trên và ở dưới.
    rim: (u32, u32, u32),
    /// Độ sáng thêm ở mép trên.
    sheen: u32,
}

const LIGHT: Colors = Colors {
    back: 0xF8F8F8,
    text: rgb(0x1B1B1B),
    dim: rgb(0x4F4F4F),
    selected: (0x2F6FE0, 45),
    line: (0x000000, 45),
    rim: (0x000000, 40, 70),
    sheen: 90,
};
const DARK: Colors = Colors {
    back: 0x202020,
    text: rgb(0xF5F5F5),
    dim: rgb(0xC6C6C6),
    selected: (0xFFFFFF, 38),
    line: (0xFFFFFF, 50),
    rim: (0xFFFFFF, 105, 35),
    sheen: 26,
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
    /// Cọ vẽ lại đúng tấm ảnh.
    fn of(picture: &Picture) -> Option<Self> {
        let sheet = Sheet::new(picture.width as i32, picture.height as i32)?;
        sheet.put(picture);
        // SAFETY: Windows chép tấm ảnh vào cọ nên ảnh bị hủy sau đó cũng được.
        let brush = unsafe { CreatePatternBrush(sheet.bitmap) };
        (!brush.is_null()).then_some(Self(brush))
    }
}

/// Ảnh của Windows mà ta đọc, ghi được từng điểm.
struct Sheet {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Sheet {
    fn new(width: i32, height: i32) -> Option<Self> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        // Chiều cao âm: hàng trên cùng đứng trước.
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (width, -height);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut pixels = null_mut();
        // SAFETY: `info` mô tả đúng ảnh 32 bit; các handle được kiểm tra và trả lại trong `drop`.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Self { dc, bitmap, old, pixels: pixels.cast(), width, height })
        }
    }

    fn len(&self) -> usize {
        (self.width * self.height) as usize
    }

    fn put(&self, picture: &Picture) {
        assert_eq!(picture.pixels.len(), self.len());
        // SAFETY: hai vùng nhớ cùng dài và không chung nhau; lệnh vẽ trước đó đã xong nhờ GdiFlush.
        unsafe {
            GdiFlush();
            std::ptr::copy_nonoverlapping(picture.pixels.as_ptr(), self.pixels, self.len());
        }
    }

    fn take(&self) -> Picture {
        // SAFETY: vùng nhớ dài đúng `len` và còn sống cùng `self`.
        let pixels = unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.pixels, self.len())
        };
        // Lệnh vẽ của Windows để lại byte cao tùy ý.
        let pixels = pixels.iter().map(|p| p & 0xFF_FFFF).collect();
        Picture { width: self.width as usize, height: self.height as usize, pixels }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: các handle do `new` tạo, trả lại đúng một lần.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Phần màn hình nằm dưới cửa sổ, chụp ngay trước khi cửa sổ hiện. Chỉ nằm trong bộ nhớ, bỏ đi khi cửa sổ ẩn.
struct Scene {
    sharp: Picture,
    hazy: Picture,
}

fn capture(x: i32, y: i32, width: i32, height: i32) -> Option<Picture> {
    let sheet = Sheet::new(width, height)?;
    // SAFETY: DC của màn hình được trả lại ngay.
    let copied = unsafe {
        let screen = GetDC(null_mut());
        let copied = BitBlt(sheet.dc, 0, 0, width, height, screen, x, y, SRCCOPY);
        ReleaseDC(null_mut(), screen);
        copied != 0
    };
    copied.then(|| sheet.take())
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
    scene: Option<Scene>,
    /// Phần nền nằm dưới ô nhập, cọ và màu trung bình của nó.
    input_back: Option<(Picture, Brush, COLORREF)>,
    /// Mép trái, mép phải của từng nút chọn mục.
    chips: Vec<(Scope, i32, i32)>,
    input: Font,
    name: Font,
    small: Font,
    symbol: Font,
}

impl Look {
    pub fn new(dpi: u32, dark: bool) -> Self {
        let colors = if dark { DARK } else { LIGHT };
        let small = Font::new("Segoe UI", 12, dpi);
        Self {
            dpi,
            scene: None,
            input_back: None,
            chips: chips(&small, dpi),
            colors,
            input: Font::new("Segoe UI", 21, dpi),
            name: Font::new("Segoe UI", 15, dpi),
            small,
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

    /// Chụp và làm mờ phần màn hình sắp bị cửa sổ che. Chỉ gọi khi cửa sổ đang ẩn.
    pub fn look_through(&mut self, x: i32, y: i32, width: i32, height: i32) {
        let tint =
            Tint { color: self.colors.back, alpha: TINT, sheen: self.colors.sheen, fade: self.px(SHEEN) as usize };
        self.scene = capture(x, y, width, height).map(|sharp| {
            let hazy = sharp.blurred(self.px(HAZE) as usize, tint);
            Scene { sharp, hazy }
        });
    }

    /// Dùng lại cảnh nền đã chụp cho cỡ chữ, màu mới. Cửa sổ đang hiện thì không chụp lại được.
    pub fn keep_scene(&mut self, old: &mut Self) {
        if old.colors.back == self.colors.back && old.dpi == self.dpi {
            self.scene = old.scene.take();
        }
    }

    pub fn forget_scene(&mut self) {
        self.scene = None;
        self.input_back = None;
    }

    /// Nền của cả cửa sổ.
    fn ground(&self, width: i32, height: i32) -> Picture {
        match &self.scene {
            Some(s) if s.hazy.width == width as usize && s.hazy.height >= height as usize => {
                let pixels = s.hazy.pixels[..(width * height) as usize].to_vec();
                Picture { width: width as usize, height: height as usize, pixels }
            }
            _ => Picture::new(width as usize, height as usize, self.colors.back),
        }
    }

    /// Chuẩn bị nền cho ô nhập ở `area` trong cửa sổ rộng `width`.
    pub fn place_input(&mut self, area: Area, width: i32) {
        let part = self.ground(width, area.bottom).cut(area);
        let average = rgb(part.average());
        self.input_back = Brush::of(&part).map(|brush| (part, brush, average));
    }

    /// Cọ và màu nền cho ô nhập.
    pub fn input_brush(&self) -> Option<(HBRUSH, COLORREF)> {
        self.input_back.as_ref().map(|(_, brush, average)| (brush.0, *average))
    }

    /// Cắt cửa sổ thành hình bo góc.
    pub fn shape(&self, window: HWND, width: i32, height: i32) {
        // Có cảnh nền thì mép cong đã được vẽ mịn; chỉ cần cắt bớt phần chắc chắn nằm ngoài.
        let radius = self.px(CORNER) - if self.scene.is_some() { self.px(3) } else { 0 };
        // SAFETY: Windows giữ và tự hủy vùng này.
        unsafe { SetWindowRgn(window, CreateRoundRectRgn(0, 0, width + 1, height + 1, 2 * radius, 2 * radius), 0) };
    }

    pub fn spot(&self, x: i32, y: i32, width: i32) -> Option<Spot> {
        let px = |n| self.px(n);
        if y >= px(HEAD) {
            return usize::try_from((y - px(HEAD)) / px(ROW)).ok().map(Spot::Row);
        }
        if y >= px(INPUT) {
            return self.chips.iter().find(|(_, left, right)| (*left..*right).contains(&x)).map(|c| Spot::Scope(c.0));
        }
        let (menu, filter) = (buttons(self, width, 0), buttons(self, width, 1));
        match x {
            _ if y < 0 => None,
            x if (menu.left..menu.right).contains(&x) => Some(Spot::Menu),
            x if (filter.left..filter.right).contains(&x) => Some(Spot::Filter),
            _ => None,
        }
    }
}

/// Làm cửa sổ hoàn toàn không nhìn thấy, cho đến khi gọi [`Look::shape`].
pub fn veil(window: HWND) {
    // SAFETY: Windows giữ và tự hủy vùng này.
    unsafe { SetWindowRgn(window, CreateRectRgn(0, 0, 0, 0), 0) };
}

/// Nút thứ `i` tính từ bên phải.
fn buttons(look: &Look, width: i32, i: i32) -> RECT {
    let px = |n| look.px(n);
    let right = width - px(MARGIN - 4) - i * px(BUTTON);
    let top = (px(INPUT) - px(BUTTON)) / 2;
    RECT { left: right - px(BUTTON), top, right, bottom: top + px(BUTTON) }
}

/// Xếp các nút chọn mục theo bề rộng thật của chữ.
fn chips(font: &Font, dpi: u32) -> Vec<(Scope, i32, i32)> {
    let mut left = scale(MARGIN - 4, dpi);
    // SAFETY: DC tạo và hủy trong hàm này; font còn sống.
    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    let list = Scope::ALL.map(|scope| {
        let right = left + width_of(dc, &utf16(scope.name()), font) + 2 * scale(9, dpi);
        let chip = (scope, left, right);
        left = right + scale(2, dpi);
        chip
    });
    // SAFETY: như trên. Hủy DC trước font nên font không còn bị giữ.
    unsafe { DeleteDC(dc) };
    list.into()
}

fn width_of(dc: HDC, text: &[u16], font: &Font) -> i32 {
    let mut size = SIZE::default();
    // SAFETY: độ dài chữ khớp với mảng; `size` là nơi nhận; DC và font còn sống.
    unsafe {
        SelectObject(dc, font.0);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    }
    size.cx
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
    pub scope: Scope,
    /// Nút chuột đang chỉ vào.
    pub hot: Option<Spot>,
}

/// Vẽ ra bộ đệm rồi mới chép lên màn hình, để không nháy.
pub fn paint(window: HWND, look: &Look, frame: &Frame) {
    let mut client = RECT::default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: gọi trong WM_PAINT; mọi đối tượng tạo ra đều được trả lại trước EndPaint.
    unsafe {
        let screen = BeginPaint(window, &mut ps);
        GetClientRect(window, &mut client);
        if let Some(sheet) = Sheet::new(client.right, client.bottom) {
            let font = GetCurrentObject(sheet.dc, OBJ_FONT as u32);
            SetBkMode(sheet.dc, TRANSPARENT as i32);
            let canvas = Canvas { dc: sheet.dc, look };
            sheet.put(&canvas.ground(client, frame));
            canvas.draw(client, frame);
            SelectObject(sheet.dc, font);
            BitBlt(screen, 0, 0, client.right, client.bottom, sheet.dc, 0, 0, SRCCOPY);
        }
        EndPaint(window, &ps);
    }
}

/// Vẽ ô nhập lên đúng phần nền của nó. `print` nhờ chính ô nhập vẽ chữ vào DC đưa cho nó.
pub fn paint_input(edit: HWND, look: &Look, is_empty: bool, print: impl FnOnce(HDC)) {
    let mut client = RECT::default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: gọi trong WM_PAINT của ô nhập; mọi đối tượng tạo ra đều được trả lại trước EndPaint.
    unsafe {
        let screen = BeginPaint(edit, &mut ps);
        GetClientRect(edit, &mut client);
        if let Some(sheet) = Sheet::new(client.right, client.bottom) {
            match &look.input_back {
                Some((part, ..)) if part.pixels.len() == sheet.len() => sheet.put(part),
                _ => sheet.put(&Picture::new(client.right as usize, client.bottom as usize, look.colors.back)),
            }
            let font = GetCurrentObject(sheet.dc, OBJ_FONT as u32);
            print(sheet.dc);
            if is_empty {
                let mut area = client;
                SendMessageW(edit, EM_GETRECT, 0, (&raw mut area) as isize);
                SetBkMode(sheet.dc, TRANSPARENT as i32);
                SelectObject(sheet.dc, look.input.0);
                SetTextColor(sheet.dc, look.colors.dim);
                let text = utf16(PLACEHOLDER);
                let style = DT_SINGLELINE | DT_NOPREFIX | DT_LEFT | DT_TOP | DT_END_ELLIPSIS;
                DrawTextW(sheet.dc, text.as_ptr(), text.len() as i32, &mut area, style);
            }
            SelectObject(sheet.dc, font);
            BitBlt(screen, 0, 0, client.right, client.bottom, sheet.dc, 0, 0, SRCCOPY);
        }
        EndPaint(edit, &ps);
    }
}

struct Canvas<'a> {
    dc: HDC,
    look: &'a Look,
}

impl Canvas<'_> {
    /// Nền, các ô được tô sáng và viền; chữ và icon được vẽ lên sau.
    fn ground(&self, client: RECT, frame: &Frame) -> Picture {
        let (look, colors) = (self.look, &self.look.colors);
        let px = |n| look.px(n);
        let mut p = look.ground(client.right, client.bottom);
        let (color, alpha) = colors.selected;
        for (scope, left, right) in &look.chips {
            let hot = frame.hot == Some(Spot::Scope(*scope));
            if *scope == frame.scope || hot {
                let area = Area { left: *left, top: px(INPUT), right: *right, bottom: px(INPUT + 26) };
                p.cover(area, px(13), color, if *scope == frame.scope { alpha * 3 / 2 } else { alpha / 2 });
            }
        }
        for (i, spot) in [Spot::Menu, Spot::Filter].into_iter().enumerate() {
            if frame.hot == Some(spot) {
                p.cover(area(buttons(look, client.right, i as i32)), px(8), color, alpha);
            }
        }
        if let Some(i) = frame.rows.iter().position(|r| r.selected) {
            let top = px(HEAD) + i as i32 * px(ROW);
            let inner = Area { left: px(8), top: top + px(1), right: client.right - px(8), bottom: top + px(ROW - 1) };
            p.cover(inner, px(8), color, alpha);
        }
        if !frame.rows.is_empty() {
            let line = Area { left: px(MARGIN), top: px(HEAD) - px(5), right: client.right - px(MARGIN), bottom: 0 };
            p.cover(Area { bottom: line.top + 1, ..line }, 0, colors.line.0, colors.line.1 / 2);
        }
        p.round(px(CORNER), colors.rim, look.scene.as_ref().map(|s| &s.sharp));
        p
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
        let glass = RECT { left: px(18), top: 0, right: px(EDIT_LEFT), bottom: px(INPUT) };
        self.text(&[0xE721], glass, &look.symbol, colors.dim, DT_LEFT);
        self.text(&[0xE713], buttons(look, client.right, 0), &look.symbol, colors.dim, DT_CENTER);
        self.text(&[0xE71C], buttons(look, client.right, 1), &look.symbol, colors.dim, DT_CENTER);
        for (scope, left, right) in &look.chips {
            let area = RECT { left: *left, top: px(INPUT), right: *right, bottom: px(INPUT + 26) };
            let color = if *scope == frame.scope { colors.text } else { colors.dim };
            self.text(&utf16(scope.name()), area, &look.small, color, DT_CENTER);
        }
        for (i, row) in frame.rows.iter().enumerate() {
            let top = px(HEAD) + i as i32 * px(ROW);
            self.row(RECT { top, bottom: top + px(ROW), ..client }, row, frame.utc_offset);
        }
        let foot =
            RECT { left: px(MARGIN), top: client.bottom - px(FOOTER), right: client.right - px(MARGIN), ..client };
        self.text(&utf16(&frame.footer), foot, &look.small, colors.dim, DT_LEFT | DT_END_ELLIPSIS);
    }

    fn width(&self, text: &[u16], font: &Font) -> i32 {
        width_of(self.dc, text, font)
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

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
