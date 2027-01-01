//! Một thanh trên một màn hình: cửa sổ, chỗ đứng, cách vẽ.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

use qc_look::colors::{Colors, DARK, LIGHT, rgb};
use qc_look::gdi::{Font, Sheet, width_of, write};
use qc_look::shapes::{Area, Picture, mix};
use qc_look::window::{above, can_be_clicked, fills_screen, is_dark, monitor_areas, monitor_of, owner_of, wide};
use qc_look::{BAR_CLASS, BAR_START_CLASS, scale};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Shell::{
    ABE_BOTTOM, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{APPBAR, App};
use crate::filter::has_button;
use crate::layout::{Layout, Right, Sizes, Spot, Status};
use crate::network::WIFI;
use crate::windows::facts;

/// Màu và chữ cho một mức phóng.
pub struct Look {
    pub dpi: u32,
    pub dark: bool,
    pub colors: Colors,
    pub small: Font,
    pub name: Font,
    pub symbol: Font,
    pub chevron: Font,
}

impl Look {
    pub fn new(dpi: u32) -> Self {
        let dark = is_dark();
        Self {
            dpi,
            dark,
            colors: if dark { DARK } else { LIGHT },
            small: Font::new("Segoe UI", 12, dpi),
            name: Font::new("Segoe UI", 14, dpi),
            symbol: Font::new("Segoe MDL2 Assets", 16, dpi),
            chevron: Font::new("Segoe MDL2 Assets", 10, dpi),
        }
    }

    pub fn px(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
}

pub fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn rect(a: &Area) -> RECT {
    RECT { left: a.left, top: a.top, right: a.right, bottom: a.bottom }
}

/// Vẽ ra bộ đệm rồi mới chép lên màn hình, để không nháy.
pub fn paint(window: HWND, draw: impl FnOnce(&Sheet, i32, i32)) {
    let mut client = RECT::default();
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: gọi trong WM_PAINT; mọi đối tượng tạo ra đều được trả lại trước EndPaint.
    unsafe {
        let screen = BeginPaint(window, &mut ps);
        GetClientRect(window, &mut client);
        if let Some(sheet) = Sheet::new(client.right, client.bottom) {
            let font = GetCurrentObject(sheet.dc, OBJ_FONT as u32);
            SetBkMode(sheet.dc, TRANSPARENT as i32);
            draw(&sheet, client.right, client.bottom);
            SelectObject(sheet.dc, font);
            BitBlt(screen, 0, 0, client.right, client.bottom, sheet.dc, 0, 0, SRCCOPY);
        }
        EndPaint(window, &ps);
    }
}

pub struct Bar {
    pub window: HWND,
    pub start: HWND,
    monitor: HMONITOR,
    /// Ở màn hình chính: có biểu tượng của ứng dụng, loa, mạng, pin.
    pub main: bool,
    /// Chiều cao ở 96 DPI.
    height: i32,
    pub area: Cell<Area>,
    pub look: RefCell<Look>,
    pub layout: RefCell<Layout>,
    pub hot: Cell<Option<Spot>>,
    pub start_hot: Cell<bool>,
    /// Đang nhường chỗ cho chương trình toàn màn hình.
    covered: Cell<bool>,
}

impl Bar {
    pub fn new(monitor: HMONITOR, height: i32) -> Option<Self> {
        let (mut dpi, mut same) = (96, 0);
        // SAFETY: các biến là nơi nhận; các chuỗi kết thúc bằng 0; giá trị trả về được kiểm tra.
        unsafe {
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
            let instance = GetModuleHandleW(null());
            let create = |class: &str, title: &str, ex, style, parent| {
                let (class, title) = (wide(class), wide(title));
                let (class, title) = (class.as_ptr(), title.as_ptr());
                CreateWindowExW(ex, class, title, style, 0, 0, 0, 0, parent, null_mut(), instance, null())
            };
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let window = create(BAR_CLASS, "Thanh QCsearch", ex, WS_POPUP | WS_CLIPCHILDREN, null_mut());
            if window.is_null() {
                return None;
            }
            let start = create(BAR_START_CLASS, "Start", 0, WS_CHILD | WS_VISIBLE, window);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(monitor, &mut info);
            let bar = Self {
                window,
                start,
                monitor,
                main: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                height,
                area: Cell::default(),
                look: RefCell::new(Look::new(dpi)),
                layout: RefCell::default(),
                hot: Cell::new(None),
                start_hot: Cell::new(false),
                covered: Cell::new(false),
            };
            bar.dock();
            ShowWindow(window, SW_SHOWNOACTIVATE);
            Some(bar)
        }
    }

    fn data(&self) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.window,
            uCallbackMessage: APPBAR,
            uEdge: ABE_BOTTOM,
            ..Default::default()
        }
    }

    /// Xin Windows một dải ở mép dưới, để cửa sổ phóng to không chui xuống dưới thanh. Gọi lại được nhiều lần.
    pub fn dock(&self) {
        let mut data = self.data();
        let screen = monitor_areas(self.monitor).0;
        let height = self.look.borrow().px(self.height);
        // SAFETY: `data` đã khai đúng cỡ và sống hết các lời gọi.
        let area = unsafe {
            // Đã đăng ký rồi thì lời gọi này không làm gì.
            SHAppBarMessage(ABM_NEW, &mut data);
            data.rc = RECT { top: screen.bottom - height, ..rect(&screen) };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            data.rc.top = data.rc.bottom - height;
            SHAppBarMessage(ABM_SETPOS, &mut data);
            Area::new(screen.left, data.rc.bottom - height, screen.right, data.rc.bottom)
        };
        // Không có ai trả lời thì vẫn nằm sát mép dưới.
        let sane = screen.covers(&area) && !area.is_empty();
        let area =
            if sane { area } else { Area::new(screen.left, screen.bottom - height, screen.right, screen.bottom) };
        if self.area.replace(area) != area {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            // SAFETY: cửa sổ do luồng này tạo.
            unsafe { SetWindowPos(self.window, null_mut(), area.left, area.top, area.width(), area.height(), flags) };
        }
    }

    /// Cửa sổ phóng to có dừng trên thanh không.
    pub fn has_room(&self) -> bool {
        monitor_areas(self.monitor).1.bottom <= self.area.get().top
    }

    /// Tự đặt vùng cho cửa sổ phóng to, khi Explorer không làm.
    pub fn reserve(&self) {
        let work = monitor_areas(self.monitor).1;
        let mut r = RECT { bottom: self.area.get().top, ..rect(&work) };
        // SAFETY: `r` sống hết lời gọi; Windows áp dụng cho màn hình chứa khung này.
        unsafe { SystemParametersInfoW(SPI_SETWORKAREA, 0, (&raw mut r).cast(), SPIF_SENDCHANGE) };
    }

    /// Nhường chỗ khi màn hình này đang có video hay game toàn màn hình, và trở lại khi hết.
    pub fn make_way(&self) {
        let covered = self.is_covered();
        if self.covered.replace(covered) == covered {
            return;
        }
        let after = if covered { HWND_BOTTOM } else { HWND_TOPMOST };
        // SAFETY: như trên.
        unsafe { SetWindowPos(self.window, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    fn is_covered(&self) -> bool {
        let screen = monitor_areas(self.monitor).0;
        // SAFETY: không nhận con trỏ.
        let (front, me) = unsafe { (GetForegroundWindow(), GetCurrentProcessId()) };
        if !front.is_null() && monitor_of(front) == self.monitor && owner_of(front).1 != me {
            return fills_screen(front, &screen);
        }
        // Người dùng đang ở màn hình khác: xem ứng dụng trên cùng của màn hình này.
        // SAFETY: như trên.
        let first = unsafe { GetWindow(self.window, GW_HWNDLAST) };
        let mut list: Vec<HWND> = std::iter::once(first).chain(above(first)).collect();
        list.reverse();
        for w in list {
            if monitor_of(w) != self.monitor || !can_be_clicked(w) || owner_of(w).1 == me {
                continue;
            }
            if fills_screen(w, &screen) {
                return true;
            }
            if has_button(&facts(w)) {
                return false;
            }
        }
        false
    }

    pub fn redraw(&self) {
        // SAFETY: cửa sổ do luồng này tạo; không kèm vùng nào.
        unsafe {
            InvalidateRect(self.window, null(), 0);
            InvalidateRect(self.start, null(), 0);
        }
    }

    /// Khung trên màn hình của một ô.
    pub fn on_screen(&self, a: &Area) -> Area {
        let at = self.area.get();
        Area::new(a.left + at.left, a.top + at.top, a.right + at.left, a.bottom + at.top)
    }

    /// Chia lại chỗ theo những gì đang có.
    pub fn arrange(&self, app: &App) {
        let look = self.look.borrow();
        let area = self.area.get();
        let (width, height) = (area.width(), area.height());
        let sizes = Sizes::of(height, look.dpi);
        let clock = app.clock.borrow();
        // SAFETY: DC tạo và hủy trong hàm này; font còn sống.
        let dc = unsafe { CreateCompatibleDC(null_mut()) };
        let wide = |s: &str| width_of(dc, &utf16(s), &look.small);
        let words = if sizes.one_line { wide(&one_line(&clock)) } else { wide(&clock.0).max(wide(&clock.1)) };
        // SAFETY: như trên. Hủy DC trước font nên font không còn bị giữ.
        unsafe { DeleteDC(dc) };
        let mut right = Right { clock: words + look.px(20), ..Default::default() };
        if self.main {
            right.drawer = true;
            right.icons = app.shared.shelf().list(true).len();
            right.status.push(Status::Network);
            if app.sound.borrow().is_some() {
                right.status.push(Status::Volume);
            }
            if app.battery.get().is_some() {
                right.status.push(Status::Battery);
            }
        }
        let layout = Layout::new(width, height, look.dpi, app.tasks.borrow().groups().len(), &right);
        let start = layout.start;
        *self.layout.borrow_mut() = layout;
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe { SetWindowPos(self.start, null_mut(), 0, 0, start.width(), start.height(), flags) };
    }

    pub fn paint_start(&self) {
        let look = self.look.borrow();
        let (colors, px) = (&look.colors, |n| look.px(n));
        paint(self.start, |sheet, w, h| {
            let hot = self.start_hot.get();
            let mut p = Picture::new(w as usize, h as usize, if hot { colors.hover } else { colors.band });
            p.cover(Area::new(0, 0, w, px(1)), 0, colors.line, 255);
            // Bốn ô vuông.
            let (side, gap) = (px(7), px(2).max(1));
            let (x, y) = ((w - 2 * side - gap) / 2, (h - 2 * side - gap) / 2);
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (left, top) = (x + i * (side + gap), y + j * (side + gap));
                p.cover(Area::new(left, top, left + side, top + side), px(1), colors.accent, 255);
            }
            sheet.put(&p);
        });
    }

    pub fn paint(&self, app: &App) {
        let look = self.look.borrow();
        let layout = self.layout.borrow();
        let (colors, px) = (&look.colors, |n| look.px(n));
        let groups = app.tasks.borrow().groups();
        let (icons, pinned) = (app.icons.borrow(), app.pin_icons.borrow());
        let shelf = app.shared.shelf();
        let tray = shelf.list(true);
        let hot = self.hot.get();
        paint(self.window, |sheet, w, h| {
            let sizes = Sizes::of(h, look.dpi);
            let mut p = Picture::new(w as usize, h as usize, colors.band);
            p.cover(Area::new(0, 0, w, px(1)), 0, colors.line, 255);
            for (spot, a) in &layout.spots {
                let inner = Area::new(a.left + px(1), a.top + px(3), a.right - px(1), a.bottom - px(3));
                let group = match spot {
                    Spot::Task(i) => groups.get(*i),
                    _ => None,
                };
                let open = app.panel_spot() == Some(*spot) && self.main;
                let fill = match group {
                    Some(g) if g.active => Some(colors.selected),
                    Some(g) if g.flashing => Some(mix(colors.band, colors.accent, 110)),
                    _ if open => Some(colors.selected),
                    _ if hot == Some(*spot) => Some(colors.hover),
                    _ => None,
                };
                if let Some(color) = fill {
                    p.cover(inner, px(5), color, 255);
                }
                let middle = (a.left + a.right) / 2;
                if let Some(g) = group {
                    if let Some(glyph) = g.windows.iter().find_map(|w| icons.get(w)).or_else(|| pinned.get(&g.app)) {
                        let side = px(sizes.icon).min(a.width());
                        glyph.resized(side as usize).draw(&mut p, middle - side / 2, (h - side) / 2);
                    }
                    // Ghim mà chưa mở thì không có vạch.
                    if g.windows.is_empty() {
                        continue;
                    }
                    // Vạch dưới nút: dài là đang dùng, hai vạch là có nhiều cửa sổ.
                    let (half, color) = match () {
                        () if g.active || g.flashing => (px(9), colors.accent),
                        () => (px(4), rgb(colors.text)),
                    };
                    let (top, bottom) = (h - px(3), h - px(1).max(1));
                    let many = g.windows.len() > 1;
                    let shift = if many { half + px(1) } else { 0 };
                    for x in if many { vec![middle - shift, middle + shift] } else { vec![middle] } {
                        p.cover(Area::new(x - half, top, x + half, bottom), px(1), color, 255);
                    }
                }
                if *spot == Spot::Desktop {
                    p.cover(Area::new(a.left, px(8), a.left + px(1), h - px(8)), 0, colors.line, 255);
                }
                if let Spot::Tray(i) = spot
                    && let Some(glyph) = tray.get(*i).and_then(|i| i.glyph.as_ref())
                {
                    let side = px(16);
                    glyph.resized(side as usize).draw(&mut p, middle - side / 2, (h - side) / 2);
                }
            }
            sheet.put(&p);

            let text = |t: &[u16], a: &Area, font: &Font, color| write(sheet.dc, t, rect(a), font, color, DT_CENTER);
            for (spot, a) in &layout.spots {
                match spot {
                    Spot::More => text(&[0xE712], a, &look.symbol, colors.text),
                    Spot::Drawer => text(&[0xE70E], a, &look.chevron, colors.text),
                    Spot::Status(s) => {
                        let (symbol, strong) = app.status_symbol(*s);
                        // Hình Wi-Fi trong bộ chữ của Windows 10 nằm thấp hơn loa và pin.
                        let up = if symbol == WIFI { px(2) } else { 0 };
                        let a = &Area::new(a.left, a.top - up, a.right, a.bottom - up);
                        text(&[symbol], a, &look.symbol, if strong { colors.text } else { colors.dim });
                    }
                    Spot::Clock => {
                        let clock = app.clock.borrow();
                        if sizes.one_line {
                            text(&utf16(&one_line(&clock)), a, &look.small, colors.text);
                        } else {
                            let half = h / 2;
                            let (top, bottom) = (
                                Area { bottom: half + px(1), top: px(3), ..*a },
                                Area { top: half, bottom: h - px(3), ..*a },
                            );
                            text(&utf16(&clock.0), &top, &look.small, colors.text);
                            text(&utf16(&clock.1), &bottom, &look.small, colors.text);
                        }
                    }
                    Spot::Task(_) | Spot::Tray(_) | Spot::Desktop => {}
                }
            }
        });
    }
}

/// Đồng hồ trên thanh thấp.
fn one_line(clock: &(String, String)) -> String {
    format!("{}   {}", clock.1, clock.0)
}

impl Drop for Bar {
    fn drop(&mut self) {
        let mut data = self.data();
        // SAFETY: `data` đã khai đúng cỡ; cửa sổ do luồng này tạo và chỉ hủy một lần.
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data);
            DestroyWindow(self.window);
        }
    }
}
