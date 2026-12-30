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
use crate::format::{date, footer_parts, size, split_path};
use crate::history::Past;
pub use crate::home::scale;
use crate::home::{Layout, ROW, WIDTH as START_WIDTH};
use crate::shapes::{Area, Mark, Picture, mix};
use crate::view::{Line, Power, ROWS, Scope, Symbol};

/// Kích thước ở 96 DPI. Bề rộng của cửa sổ tìm; menu Start là [`home::WIDTH`](crate::home::WIDTH).
pub const WIDTH: i32 = 680;
pub const INPUT: i32 = 60;
/// Hàng nút chọn mục, ngay dưới ô nhập.
const CHIPS: i32 = 38;
/// Khoảng trống trên dòng đầu và dưới dòng cuối.
const AIR: i32 = 6;
/// Phần trên cùng, luôn có. Vạch ngăn nằm ngay trên khoảng trống.
pub const HEAD: i32 = INPUT + CHIPS + AIR;
pub const FOOTER: i32 = 34;
/// Hàng nút của menu Start, thay cho dòng chữ dưới cùng của cửa sổ tìm.
const BAR: i32 = 40;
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
/// Trong một nút ở hàng dưới cùng: chỗ cho ký hiệu, và khoảng trống hai đầu.
const MARK: i32 = 22;
const PAD: i32 = 8;
const CORNER: i32 = 14;
const PLACEHOLDER: &str = "Tìm file, ứng dụng, chữ trong file...";
/// Chiều cao cửa sổ khi có `rows` dòng, ở 96 DPI.
pub fn height(rows: usize) -> i32 {
    HEAD + rows.min(ROWS) as i32 * ROW + AIR + FOOTER
}

/// Chiều cao của menu Start.
pub fn start_height(rows: usize) -> i32 {
    HEAD + rows as i32 * ROW + AIR + BAR
}

/// Nút ở hàng dưới cùng của menu Start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Apps,
    Power(Power),
}

impl Button {
    /// Nút đầu nằm bên trái, các nút còn lại dồn sang phải.
    const ALL: [Self; 4] =
        [Self::Apps, Self::Power(Power::Sleep), Self::Power(Power::Restart), Self::Power(Power::ShutDown)];

    /// Nút về nguồn chỉ hiện ký hiệu; tên hiện ở dòng chữ bên cạnh khi chuột chỉ vào.
    pub fn name(self) -> &'static str {
        match self {
            Self::Apps => "Mọi ứng dụng",
            Self::Power(p) => p.name(),
        }
    }
}

/// Thứ nằm dưới con trỏ chuột.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// Dòng thứ mấy; có thể lớn hơn số dòng đang có.
    Row(usize),
    /// Tên của nhóm ghim thứ mấy.
    Group(usize),
    Scope(Scope),
    Filter,
    Menu,
    Button(Button),
}

const fn rgb(hex: u32) -> COLORREF {
    (hex & 0xFF) << 16 | hex & 0xFF00 | hex >> 16
}

/// Màu viết `0xRRGGBB`, trừ màu chữ.
pub struct Colors {
    pub back: u32,
    /// Dải dưới cùng.
    band: u32,
    pub text: COLORREF,
    dim: COLORREF,
    line: u32,
    /// Viền quanh cửa sổ.
    rim: u32,
    hover: u32,
    selected: u32,
    accent: u32,
    on_accent: COLORREF,
    sleep: u32,
    restart: u32,
    shut_down: u32,
    /// Độ đậm nền của ba nút nguồn, từ 0 đến 255.
    tint: u32,
}

const LIGHT: Colors = Colors {
    back: 0xFFFFFF,
    band: 0xF1F3F6,
    text: rgb(0x1C2024),
    dim: rgb(0x5C646E),
    line: 0xE1E5EA,
    rim: 0xAEB6C0,
    hover: 0xE6EBF1,
    selected: 0xDCE9F8,
    accent: 0x1763B6,
    on_accent: rgb(0xFFFFFF),
    sleep: 0x6B4FBB,
    restart: 0x1F7A4D,
    shut_down: 0xC4362B,
    tint: 30,
};
const DARK: Colors = Colors {
    back: 0x282C31,
    band: 0x1E2125,
    text: rgb(0xF1F3F5),
    dim: rgb(0xA9B1BB),
    line: 0x383D44,
    rim: 0x454B53,
    hover: 0x343A41,
    selected: 0x2B4562,
    accent: 0x6FB2F5,
    on_accent: rgb(0x0C1A28),
    sleep: 0xB9A6F7,
    restart: 0x7AD3A3,
    shut_down: 0xFF8F85,
    tint: 44,
};

pub struct Font(HFONT);

impl Font {
    pub fn raw(&self) -> HFONT {
        self.0
    }

    pub fn new(name: &str, height: i32, dpi: u32) -> Self {
        Self::with_weight(name, height, FW_NORMAL, dpi)
    }

    fn with_weight(name: &str, height: i32, weight: u32, dpi: u32) -> Self {
        let (height, name) = (-scale(height, dpi), wide(name));
        let (charset, quality) = (u32::from(DEFAULT_CHARSET), u32::from(CLEARTYPE_QUALITY));
        // SAFETY: tên font kết thúc bằng 0.
        Self(unsafe { CreateFontW(height, 0, 0, 0, weight as i32, 0, 0, 0, charset, 0, 0, quality, 0, name.as_ptr()) })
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
    fn new(color: u32) -> Self {
        // SAFETY: không nhận con trỏ.
        Self(unsafe { CreateSolidBrush(rgb(color)) })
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

impl Drop for Brush {
    fn drop(&mut self) {
        // SAFETY: cọ do ta tạo; DC đã thôi dùng.
        unsafe { DeleteObject(self.0) };
    }
}

/// Mọi thứ cần để vẽ, ứng với một DPI và một giao diện sáng/tối.
pub struct Look {
    pub dpi: u32,
    pub dark: bool,
    pub colors: Colors,
    /// Nền của ô nhập.
    back: Brush,
    /// Mép trái, mép phải của từng nút chọn mục.
    chips: Vec<(Scope, i32, i32)>,
    /// Bề rộng các nút ở hàng dưới cùng, theo thứ tự trong [`Button::ALL`].
    bar: [i32; 4],
    input: Font,
    name: Font,
    small: Font,
    /// Nút chọn mục đang mở, và tên phím ở dải dưới cùng.
    strong: Font,
    symbol: Font,
    /// Ký hiệu nhỏ, đứng cạnh chữ nhỏ.
    mark: Font,
}

impl Look {
    pub fn new(dpi: u32, dark: bool) -> Self {
        let colors = if dark { DARK } else { LIGHT };
        let small = Font::new("Segoe UI", 12, dpi);
        let strong = Font::with_weight("Segoe UI", 12, FW_SEMIBOLD, dpi);
        Self {
            dpi,
            dark,
            back: Brush::new(colors.back),
            chips: chips(&strong, dpi),
            bar: bar(&small, dpi),
            colors,
            input: Font::new("Segoe UI", 21, dpi),
            name: Font::new("Segoe UI", 15, dpi),
            small,
            strong,
            // Có sẵn trên Windows 10 và 11.
            symbol: Font::new("Segoe MDL2 Assets", 18, dpi),
            mark: Font::new("Segoe MDL2 Assets", 14, dpi),
        }
    }

    pub fn input_font(&self) -> HFONT {
        self.input.0
    }

    fn px(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }

    /// Cọ và màu nền cho ô nhập.
    pub fn input_back(&self) -> (HBRUSH, COLORREF) {
        (self.back.0, rgb(self.colors.back))
    }

    /// Cắt cửa sổ thành hình bo góc.
    pub fn shape(&self, window: HWND, width: i32, height: i32) {
        let radius = self.px(CORNER);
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

impl Look {
    /// Chỗ của các nút ở hàng dưới cùng, trong cửa sổ cỡ này.
    fn buttons(&self, width: i32, height: i32) -> [(Button, Area); 4] {
        let px = |n| self.px(n);
        let (top, bottom) = (height - px(BAR - 5), height - px(5));
        let mut right = width - px(MARGIN - 6);
        let mut out = Button::ALL.map(|b| (b, Area { left: px(MARGIN - 6), top, right: 0, bottom }));
        out[0].1.right = out[0].1.left + self.bar[0];
        for i in (1..out.len()).rev() {
            (out[i].1.left, out[i].1.right) = (right - self.bar[i], right);
            right -= self.bar[i] + px(2);
        }
        out
    }

    /// Nút ở điểm này của menu Start, trong cửa sổ cỡ này.
    pub fn button(&self, x: i32, y: i32, width: i32, height: i32) -> Option<Button> {
        self.buttons(width, height).into_iter().find(|(_, a)| a.contains(x, y)).map(|(b, _)| b)
    }

    /// Hàng nút của menu Start bắt đầu từ đâu.
    pub fn bar_top(&self, height: i32) -> i32 {
        height - self.px(BAR)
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

/// Xếp các nút chọn mục theo bề rộng thật của chữ, chung cho hai cửa. Font rộng hơn Segoe UI thì bớt
/// khoảng trống hai đầu chữ để vẫn vừa menu Start.
fn chips(font: &Font, dpi: u32) -> Vec<(Scope, i32, i32)> {
    let mut left = scale(MARGIN - 4, dpi);
    // SAFETY: DC tạo và hủy trong hàm này; font còn sống.
    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    let widths = Scope::ALL.map(|scope| (scope, width_of(dc, &utf16(scope.name()), font)));
    let count = widths.len() as i32;
    let words: i32 = widths.iter().map(|w| w.1).sum();
    let room = scale(START_WIDTH, dpi) - 2 * left - words - (count - 1) * scale(2, dpi);
    let pad = (room / (2 * count)).clamp(scale(3, dpi), scale(9, dpi));
    let list = widths.map(|(scope, width)| {
        let right = left + width + 2 * pad;
        let chip = (scope, left, right);
        left = right + scale(2, dpi);
        chip
    });
    // SAFETY: như trên. Hủy DC trước font nên font không còn bị giữ.
    unsafe { DeleteDC(dc) };
    list.into()
}

/// Bề rộng các nút ở hàng dưới cùng, theo bề rộng thật của chữ.
fn bar(font: &Font, dpi: u32) -> [i32; 4] {
    // SAFETY: DC tạo và hủy trong hàm này; font còn sống.
    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    let widths = Button::ALL.map(|b| match b {
        Button::Apps => width_of(dc, &utf16(b.name()), font) + scale(MARK + 2 * PAD, dpi),
        Button::Power(_) => scale(BUTTON, dpi),
    });
    // SAFETY: như trên. Hủy DC trước font nên font không còn bị giữ.
    unsafe { DeleteDC(dc) };
    widths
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

pub struct Tile<'a> {
    pub name: &'a str,
    pub icon: Option<HICON>,
    /// Ứng dụng không còn trong máy.
    pub missing: bool,
}

/// Bảng ghim. Các dòng mở gần đây nằm trong [`Frame::rows`].
pub struct Home<'a> {
    pub layout: Layout,
    pub offset: i32,
    /// Chiều cao phần nhìn thấy, ở 96 DPI.
    pub room: i32,
    pub titles: Vec<&'a str>,
    pub tiles: Vec<Tile<'a>>,
    /// Ô đang chọn.
    pub selected: Option<usize>,
    /// Đang kéo một ô: vạch chỉ chỗ sẽ thả, và ô đó đi theo con trỏ ở điểm này của cửa sổ.
    pub drag: Option<(Option<Area>, usize, (i32, i32))>,
}

pub struct Frame<'a> {
    pub home: Option<Home<'a>>,
    pub rows: Vec<Row<'a>>,
    pub footer: String,
    pub utc_offset: i32,
    pub scope: Scope,
    /// Nút chuột đang chỉ vào.
    pub hot: Option<Spot>,
    /// Hàng nút của menu Start, kèm nút của trang đang mở. `None` ở cửa sổ tìm.
    pub bar: Option<Option<Button>>,
    /// Việc đang chờ bấm nút lần nữa.
    pub armed: Option<Power>,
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

/// Vẽ ô nhập. `print` nhờ chính ô nhập vẽ chữ vào DC đưa cho nó.
pub fn paint_input(edit: HWND, look: &Look, is_empty: bool, print: impl FnOnce(HDC)) {
    let mut client = RECT::default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: gọi trong WM_PAINT của ô nhập; mọi đối tượng tạo ra đều được trả lại trước EndPaint.
    unsafe {
        let screen = BeginPaint(edit, &mut ps);
        GetClientRect(edit, &mut client);
        if let Some(sheet) = Sheet::new(client.right, client.bottom) {
            sheet.put(&Picture::new(client.right as usize, client.bottom as usize, look.colors.back));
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
        let mut p = Picture::new(client.right as usize, client.bottom as usize, colors.back);
        for (scope, left, right) in &look.chips {
            let area = Area { left: *left, top: px(INPUT), right: *right, bottom: px(INPUT + 26) };
            if *scope == frame.scope {
                p.cover(area, px(13), colors.accent, 255);
            } else if frame.hot == Some(Spot::Scope(*scope)) {
                p.cover(area, px(13), colors.hover, 255);
            }
        }
        for (i, spot) in [Spot::Menu, Spot::Filter].into_iter().enumerate() {
            if frame.hot == Some(spot) {
                p.cover(area(buttons(look, client.right, i as i32)), px(8), colors.hover, 255);
            }
        }
        if let Some(i) = frame.rows.iter().position(|r| r.selected) {
            let top = self.row_top(frame, i);
            let inner = Area { left: px(8), top, right: client.right - px(8), bottom: top + px(ROW) };
            p.cover(inner, px(8), colors.selected, 255);
        }
        if let Some(h) = &frame.home
            && let Some(tile) = h.selected.and_then(|i| h.layout.tiles.get(i))
        {
            let r = self.on_home(h, tile);
            let (top, bottom) = ((r.top + px(1)).max(px(HEAD)), (r.bottom - px(1)).min(px(HEAD + h.room)));
            if top < bottom {
                p.cover(
                    Area { left: r.left + px(1), top, right: r.right - px(1), bottom },
                    px(8),
                    colors.selected,
                    255,
                );
            }
        }
        if let Some(h) = &frame.home
            && let Some((Some(mark), ..)) = h.drag
        {
            let r = self.on_home(h, &mark);
            let (top, bottom) = (r.top.max(px(HEAD)), r.bottom.min(px(HEAD + h.room)));
            if top < bottom {
                p.cover(Area { left: r.left, top, right: r.right, bottom }, 0, colors.accent, 255);
            }
        }
        let line = |top: i32| Area { left: 0, top, right: client.right, bottom: top + px(1) };
        p.cover(line(px(HEAD - AIR - 1)), 0, colors.line, 255);
        let band = client.bottom - px(if frame.bar.is_some() { BAR } else { FOOTER });
        p.cover(Area { bottom: client.bottom, ..line(band) }, 0, colors.band, 255);
        p.cover(line(band), 0, colors.line, 255);
        if let Some(open) = frame.bar {
            for (button, a) in look.buttons(client.right, client.bottom) {
                let hot = frame.hot == Some(Spot::Button(button));
                if let Button::Power(power) = button {
                    self.power(&mut p, power, a, hot, frame.armed == Some(power));
                } else if open == Some(button) {
                    p.cover(a, px(8), colors.selected, 255);
                } else if hot {
                    p.cover(a, px(8), colors.hover, 255);
                }
            }
        } else {
            for key in self.foot(client, &frame.footer).keys {
                let (a, one) = (key.cap, px(1));
                p.cover(a, px(4), colors.line, 255);
                let inside =
                    Area { left: a.left + one, top: a.top + one, right: a.right - one, bottom: a.bottom - one };
                p.cover(inside, px(3), colors.back, 255);
            }
        }
        p.outline(px(CORNER), colors.rim, 255);
        p
    }

    /// Nút nguồn: ký hiệu màu trên nền tròn nhạt. Đang chờ bấm lần nữa thì nền đậm.
    fn power(&self, p: &mut Picture, power: Power, a: Area, hot: bool, armed: bool) {
        let (px, colors) = (|n| self.look.px(n), &self.look.colors);
        let (mark, color) = match power {
            Power::Sleep => (Mark::Moon, colors.sleep),
            Power::Restart => (Mark::Turn, colors.restart),
            Power::ShutDown => (Mark::Power, colors.shut_down),
        };
        let (radius, x, y) = (px(14), (a.left + a.right) / 2, (a.top + a.bottom) / 2);
        let disc = Area { left: x - radius, top: y - radius, right: x + radius, bottom: y + radius };
        let (back, front) = match (armed, hot) {
            (true, _) => (color, colors.back),
            (_, true) => (mix(colors.band, color, 2 * colors.tint), color),
            _ => (mix(colors.band, color, colors.tint), color),
        };
        p.cover(disc, radius, back, 255);
        p.mark(mark, disc, px(18), 1.9, front);
    }

    /// Mép trên của dòng thứ `i`.
    fn row_top(&self, frame: &Frame, i: usize) -> i32 {
        match &frame.home {
            Some(h) => self.on_home(h, &h.layout.recents[i]).top,
            None => self.look.px(HEAD) + i as i32 * self.look.px(ROW),
        }
    }

    /// Chỗ trên cửa sổ của một phần bảng ghim.
    fn on_home(&self, h: &Home, a: &Area) -> RECT {
        let px = |n| self.look.px(n);
        let y = |n| px(HEAD) + px(n - h.offset);
        RECT { left: px(a.left), top: y(a.top), right: px(a.right), bottom: y(a.bottom) }
    }

    fn home(&self, h: &Home) {
        let (look, colors) = (self.look, &self.look.colors);
        let px = |n| look.px(n);
        let title = |a: &Area, text: &str| {
            let r = self.on_home(h, a);
            let r = RECT { left: px(MARGIN), right: r.right - px(MARGIN), ..r };
            self.text(&utf16(text), r, &look.small, colors.dim, DT_LEFT | DT_END_ELLIPSIS);
        };
        for (a, name) in h.layout.titles.iter().zip(&h.titles) {
            title(a, name);
        }
        if let Some(a) = &h.layout.recent_title {
            title(a, "Mở gần đây");
        }
        for (a, tile) in h.layout.tiles.iter().zip(&h.tiles) {
            let r = self.on_home(h, a);
            if r.bottom <= px(HEAD) || r.top >= px(HEAD + h.room) {
                continue;
            }
            let side = px(ICON);
            let (x, y) = ((r.left + r.right - side) / 2, r.top + px(9));
            match tile.icon {
                // SAFETY: icon còn nằm trong bộ nhớ đệm suốt lời gọi.
                Some(icon) if !tile.missing => unsafe {
                    DrawIconEx(self.dc, x, y, icon, side, side, 0, null_mut(), DI_NORMAL);
                },
                // Vòng tròn có dấu hỏi.
                _ if tile.missing => {
                    let area = RECT { left: x, top: y, right: x + side, bottom: y + side };
                    self.text(&[0xE9CE], area, &look.symbol, colors.dim, DT_CENTER);
                }
                _ => {}
            }
            let below =
                RECT { left: r.left + px(4), top: y + side + px(3), right: r.right - px(4), bottom: r.bottom - px(6) };
            let color = if tile.missing { colors.dim } else { colors.text };
            self.text(&utf16(tile.name), below, &look.small, color, DT_CENTER | DT_END_ELLIPSIS);
        }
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
            let (font, color) = match *scope == frame.scope {
                true => (&look.strong, colors.on_accent),
                false => (&look.small, colors.dim),
            };
            self.text(&utf16(scope.name()), area, font, color, DT_CENTER);
        }
        if let Some(h) = &frame.home {
            // Bảng dài hơn chỗ trống không được vẽ lên các nút và dòng chữ dưới cùng.
            // SAFETY: DC còn sống.
            unsafe { IntersectClipRect(self.dc, 0, px(HEAD), client.right, px(HEAD + h.room)) };
            self.home(h);
            if let Some((_, i, (x, y))) = h.drag
                && let Some(icon) = h.tiles.get(i).and_then(|t| t.icon)
            {
                let side = px(ICON);
                // SAFETY: icon còn nằm trong bộ nhớ đệm suốt lời gọi.
                unsafe { DrawIconEx(self.dc, x - side / 2, y - side / 2, icon, side, side, 0, null_mut(), DI_NORMAL) };
            }
            // SAFETY: như trên; vùng rỗng nghĩa là bỏ giới hạn.
            unsafe { SelectClipRgn(self.dc, null_mut()) };
        }
        for (i, row) in frame.rows.iter().enumerate() {
            let top = self.row_top(frame, i);
            self.row(RECT { top, bottom: top + px(ROW), ..client }, row, frame.utc_offset);
        }
        if frame.bar.is_some() {
            let buttons = look.buttons(client.right, client.bottom);
            let (button, a) = buttons[0];
            let place = RECT { left: a.left, top: a.top, right: a.right, bottom: a.bottom };
            let mark = RECT { left: a.left + px(PAD), right: a.left + px(PAD + MARK), ..place };
            self.text(&[0xE71D], mark, &look.mark, colors.dim, DT_LEFT);
            let name = RECT { left: mark.right, ..place };
            self.text(&utf16(button.name()), name, &look.small, colors.text, DT_LEFT);
            // Dòng chữ nằm giữa hai bên.
            let foot = RECT {
                left: buttons[0].1.right + px(10),
                top: look.bar_top(client.bottom),
                right: buttons[1].1.left - px(10),
                ..client
            };
            let color = if frame.armed.is_some() { colors.text } else { colors.dim };
            return self.text(&utf16(&frame.footer), foot, &look.small, color, DT_LEFT | DT_END_ELLIPSIS);
        }
        let foot = self.foot(client, &frame.footer);
        for key in &foot.keys {
            let cap = RECT { left: key.cap.left, top: key.cap.top, right: key.cap.right, bottom: key.cap.bottom };
            self.text(&utf16(key.name), cap, &look.strong, colors.text, DT_CENTER);
            self.text(&utf16(key.action), key.words, &look.small, colors.dim, DT_LEFT);
        }
        let side = if foot.keys.is_empty() { DT_LEFT } else { DT_RIGHT };
        self.text(&utf16(&foot.note), foot.place, &look.small, colors.dim, side | DT_END_ELLIPSIS);
    }

    /// Xếp dòng chữ dưới cùng: phím bên trái, phần còn lại bên phải. Không có phím thì cả câu nằm bên
    /// trái. Phím nào không đủ chỗ thì bỏ.
    fn foot<'a>(&self, client: RECT, text: &'a str) -> Foot<'a> {
        let px = |n| self.look.px(n);
        let (small, strong) = (&self.look.small, &self.look.strong);
        let (keys, notes) = footer_parts(text);
        let note = notes.join("   ");
        let (top, bottom) = (client.bottom - px(FOOTER - 1), client.bottom);
        let mut place = RECT { left: px(MARGIN), top, right: client.right - px(MARGIN), bottom };
        let room = place.right - if note.is_empty() { 0 } else { self.width(&utf16(&note), small) + px(14) };
        let (mut out, mut left) = (Vec::new(), place.left);
        for (name, action) in keys {
            let right = left + self.width(&utf16(name), strong) + px(12);
            let start = right + px(6);
            let end = start + self.width(&utf16(action), small);
            if end > room {
                continue;
            }
            let middle = (top + bottom) / 2;
            let cap = Area { left, top: middle - px(9), right, bottom: middle + px(10) };
            out.push(Key { name, action, cap, words: RECT { left: start, right: end, ..place } });
            left = end + px(14);
        }
        place.left = left;
        Foot { keys: out, note, place }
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
        Symbol::Calculator => 0xE8EF,
        Symbol::Pin => 0xE718,
    }
}

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Dòng chữ dưới cùng, đã xếp chỗ.
struct Foot<'a> {
    keys: Vec<Key<'a>>,
    note: String,
    place: RECT,
}

struct Key<'a> {
    name: &'a str,
    action: &'a str,
    /// Ô bo góc quanh tên phím.
    cap: Area,
    words: RECT,
}
