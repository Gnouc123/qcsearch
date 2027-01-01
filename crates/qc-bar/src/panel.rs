//! Bảng bật lên từ thanh: loa, lịch, ngăn biểu tượng ẩn. Và dòng chú thích khi chỉ chuột.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

use qc_look::colors::rgb;
use qc_look::gdi::{Font, Sheet, write};
use qc_look::prompt::ask_secret;
use qc_look::shapes::{Area, Picture};
use qc_look::window::{monitor_areas, monitor_of, wide};
use windows_sys::Win32::Foundation::{HWND, RECT, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{App, long_date};
use crate::bar::{Bar, Look, paint, rect, utf16};
use crate::battery::Battery;
use crate::calendar::Month;
use crate::layout::{Spot, Status};
use crate::network::{Ask, ask};
use crate::note::Words;
use crate::power::Modes;
use crate::sound::Order;
use crate::tray::window_of;
use crate::tray_message::Id;
use crate::wifi::{Lock, is_password};
use crate::windows::run;

pub const PANEL_CLASS: &str = "QCsearch.Thanh.Bang";
pub const HINT_CLASS: &str = "QCsearch.Thanh.ChuThich";

const CORNER: i32 = 10;
/// Bảng loa.
const SOUND_WIDTH: i32 = 320;
const ROW: i32 = 34;
const SLIDER: i32 = 54;
/// Lịch.
const DAY: i32 = 38;
const DAY_TALL: i32 = 34;
const EDGE: i32 = 12;
/// Ngăn biểu tượng ẩn.
const CELL: i32 = 42;
const COLUMNS: usize = 5;
/// Bảng Wi-Fi.
const WAVES: usize = 8;

/// Chỗ bấm được trên bảng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Device(usize),
    Mute,
    Slider,
    Back,
    Next,
    Today,
    Icon(usize),
    Wave(usize),
    /// Mở trang mạng của Windows.
    NetworkPage,
    /// Mức hiệu năng.
    Mode(usize),
    /// Mở trang nguồn của Windows.
    PowerPage,
}

pub struct Panel {
    window: Cell<HWND>,
    /// Bảng của ô nào đang mở.
    pub kind: Cell<Option<Spot>>,
    look: RefCell<Option<Look>>,
    month: Cell<Month>,
    hot: Cell<Option<Part>>,
    sliding: Cell<bool>,
    /// Vừa bấm vào mạng đang nối: bấm lần nữa mới ngắt.
    leaving: Cell<bool>,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            window: Cell::new(null_mut()),
            kind: Cell::new(None),
            look: RefCell::new(None),
            month: Cell::new(Month { year: 2027, month: 1 }),
            hot: Cell::new(None),
            sliding: Cell::new(false),
            leaving: Cell::new(false),
        }
    }
}

pub fn create(class: &str, ex: WINDOW_EX_STYLE) -> HWND {
    let class = wide(class);
    // SAFETY: tên lớp kết thúc bằng 0; lớp đã đăng ký lúc thanh khởi động.
    unsafe {
        let instance = GetModuleHandleW(null());
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null())
    }
}

pub fn round(window: HWND, w: i32, h: i32, radius: i32) {
    // SAFETY: Windows giữ và tự hủy vùng này.
    unsafe { SetWindowRgn(window, CreateRoundRectRgn(0, 0, w + 1, h + 1, 2 * radius, 2 * radius), 1) };
}

fn today() -> SYSTEMTIME {
    let mut t = SYSTEMTIME::default();
    // SAFETY: `t` là nơi nhận.
    unsafe { GetLocalTime(&mut t) };
    t
}

impl App {
    /// Ô nào đang có bảng mở.
    pub fn panel_spot(&self) -> Option<Spot> {
        self.panel.kind.get()
    }

    /// Mở bảng của ô này, hoặc đóng nếu đang mở.
    pub fn toggle_panel(&self, bar: &Bar, spot: Spot) {
        let was = self.panel_spot();
        self.close_panel();
        if was == Some(spot) {
            return;
        }
        let Some(anchor) = bar.layout.borrow().area(spot).map(|a| bar.on_screen(&a)) else { return };
        if self.panel.window.get().is_null() {
            self.panel.window.set(create(PANEL_CLASS, 0));
        }
        let now = today();
        self.panel.month.set(Month { year: i32::from(now.wYear), month: u32::from(now.wMonth) });
        *self.panel.look.borrow_mut() = Some(Look::new(bar.look.borrow().dpi));
        self.panel.kind.set(Some(spot));
        self.panel.hot.set(None);
        self.hide_hint();
        self.fit_panel(&anchor, bar.area.get().top);
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe {
            ShowWindow(self.panel.window.get(), SW_SHOW);
            SetForegroundWindow(self.panel.window.get());
        }
        bar.redraw();
    }

    pub fn close_panel(&self) {
        if self.panel.kind.take().is_some() {
            self.panel.sliding.set(false);
            self.panel.leaving.set(false);
            // SAFETY: như trên.
            unsafe { ShowWindow(self.panel.window.get(), SW_HIDE) };
            self.redraw();
        }
    }

    /// Nội dung bảng vừa đổi.
    pub fn refresh_panel(&self, spot: Spot) {
        if self.panel_spot() != Some(spot) {
            return;
        }
        if let Some(bar) = self.main_bar() {
            let anchor = bar.layout.borrow().area(spot).map(|a| bar.on_screen(&a));
            if let Some(anchor) = anchor {
                self.fit_panel(&anchor, bar.area.get().top);
            }
        }
        self.redraw_panel();
    }

    pub fn redraw_panel(&self) {
        // SAFETY: handle rỗng thì không được gọi, vì nó có nghĩa là mọi cửa sổ.
        if !self.panel.window.get().is_null() {
            unsafe { InvalidateRect(self.panel.window.get(), null(), 0) };
        }
    }

    /// Cỡ của bảng, ở 96 DPI.
    fn panel_size(&self) -> (i32, i32) {
        match self.panel_spot() {
            Some(Spot::Status(Status::Volume)) => {
                let rows = self.sound.borrow().as_ref().map_or(1, |s| s.devices.len().max(1)) as i32;
                (SOUND_WIDTH, EDGE + rows * ROW + SLIDER + 4)
            }
            Some(Spot::Status(Status::Network)) => {
                let rows = self.waves.borrow().len().clamp(1, WAVES) as i32;
                (SOUND_WIDTH, 2 * EDGE - 8 + (rows + 1) * ROW)
            }
            Some(Spot::Status(Status::Battery)) => {
                let rows = self.power.borrow().list.len() as i32 + 2;
                (260, 2 * EDGE - 8 + rows * ROW)
            }
            Some(Spot::Drawer) => {
                let count = self.shared.shelf().list(false).len();
                if count == 0 {
                    return (300, 44);
                }
                let columns = count.min(COLUMNS) as i32;
                (columns * CELL + 2 * 6, count.div_ceil(COLUMNS) as i32 * CELL + 2 * 6)
            }
            _ => (7 * DAY + 2 * EDGE, 44 + 40 + 24 + 6 * DAY_TALL + EDGE),
        }
    }

    fn fit_panel(&self, anchor: &Area, above: i32) {
        let look = self.panel.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let (w, h) = self.panel_size();
        let (w, h) = (look.px(w), look.px(h));
        let window = self.panel.window.get();
        let screen = self.main_bar().map_or(*anchor, |b| monitor_areas(monitor_of(b.window)).0);
        let gap = look.px(8);
        let middle = (anchor.left + anchor.right) / 2;
        let x = (middle - w / 2).min(screen.right - w - gap).max(screen.left + gap);
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe { SetWindowPos(window, HWND_TOPMOST, x, above - h - gap, w, h, SWP_NOACTIVATE) };
        round(window, w, h, look.px(CORNER));
    }

    /// Các chỗ bấm được, theo toạ độ của bảng.
    fn parts(&self, look: &Look) -> Vec<(Part, Area)> {
        let px = |n| look.px(n);
        let (w, _) = self.panel_size();
        let area = |x: i32, y: i32, w: i32, h: i32| Area::new(px(x), px(y), px(x + w), px(y + h));
        match self.panel_spot() {
            Some(Spot::Status(Status::Volume)) => {
                let rows = self.sound.borrow().as_ref().map_or(1, |s| s.devices.len().max(1));
                let top = EDGE - 4 + rows as i32 * ROW;
                let mut out: Vec<_> =
                    (0..rows).map(|i| (Part::Device(i), area(6, EDGE - 4 + i as i32 * ROW, w - 12, ROW))).collect();
                out.push((Part::Mute, area(8, top + 8, 38, 38)));
                out.push((Part::Slider, area(56, top + 8, w - 56 - 60, 38)));
                out
            }
            Some(Spot::Status(Status::Network)) => {
                let count = self.waves.borrow().len().min(WAVES);
                let row = |i: usize| area(6, EDGE - 4 + i as i32 * ROW, w - 12, ROW);
                let mut out: Vec<_> = (0..count).map(|i| (Part::Wave(i), row(i))).collect();
                out.push((Part::NetworkPage, row(count.max(1))));
                out
            }
            Some(Spot::Status(Status::Battery)) => {
                let count = self.power.borrow().list.len();
                // Hàng đầu là lượng pin.
                let row = |i: usize| area(6, EDGE - 4 + (i as i32 + 1) * ROW, w - 12, ROW);
                let mut out: Vec<_> = (0..count).map(|i| (Part::Mode(i), row(i))).collect();
                out.push((Part::PowerPage, row(count)));
                out
            }
            Some(Spot::Drawer) => {
                let count = self.shared.shelf().list(false).len();
                let at = |i: usize| ((i % COLUMNS) as i32 * CELL + 6, (i / COLUMNS) as i32 * CELL + 6);
                (0..count).map(|i| (Part::Icon(i), area(at(i).0, at(i).1, CELL, CELL))).collect()
            }
            Some(Spot::Clock) => vec![
                (Part::Today, area(EDGE - 4, 8, w - 2 * EDGE + 8, 34)),
                (Part::Back, area(w - EDGE - 68, 48, 34, 32)),
                (Part::Next, area(w - EDGE - 34, 48, 34, 32)),
            ],
            _ => Vec::new(),
        }
    }

    fn part_at(&self, (x, y): (i32, i32)) -> Option<Part> {
        let look = self.panel.look.borrow();
        self.parts(look.as_ref()?).into_iter().find(|(_, a)| a.contains(x, y)).map(|(p, _)| p)
    }

    /// Mức ứng với chỗ con trỏ trên thanh kéo.
    fn slide(&self, x: i32) {
        let look = self.panel.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let Some((_, a)) = self.parts(look).into_iter().find(|(p, _)| *p == Part::Slider) else { return };
        let percent = ((x - a.left) * 100 / a.width().max(1)).clamp(0, 100) as u32;
        self.set_volume(percent);
    }

    pub fn set_volume(&self, percent: u32) {
        // Vẽ ngay theo tay người dùng; Windows báo lại sau, nếu khác thì vẽ lại.
        if let Some(s) = self.sound.borrow_mut().as_mut() {
            (s.percent, s.muted) = (percent, false);
        }
        _ = self.speaker.send(Order::Set(percent));
        _ = self.speaker.send(Order::Mute(false));
        self.redraw_panel();
        self.redraw();
    }

    pub fn toggle_mute(&self) {
        let muted = self.sound.borrow().as_ref().is_some_and(|s| s.muted);
        _ = self.speaker.send(Order::Mute(!muted));
    }

    /// Biểu tượng nào trong ngăn nằm ở điểm này của màn hình: số thứ tự để thả vào.
    pub fn drawer_place(&self, x: i32, y: i32) -> Option<usize> {
        if self.panel_spot() != Some(Spot::Drawer) {
            return None;
        }
        let at = qc_look::window::area_of(self.panel.window.get());
        if !at.contains(x, y) {
            return None;
        }
        let count = self.shared.shelf().list(false).len();
        Some(match self.part_at((x - at.left, y - at.top)) {
            Some(Part::Icon(i)) => i,
            _ => count,
        })
    }

    /// Chỗ trên màn hình của các biểu tượng trong ngăn đang mở.
    pub fn drawer_places(&self) -> Vec<(Id, Area)> {
        let look = self.panel.look.borrow();
        let Some(look) = look.as_ref().filter(|_| self.panel_spot() == Some(Spot::Drawer)) else { return Vec::new() };
        let at = qc_look::window::area_of(self.panel.window.get());
        let parts = self.parts(look);
        let shelf = self.shared.shelf();
        let icons = shelf.list(false).into_iter().map(|i| i.id);
        icons
            .zip(parts)
            .map(|(id, (_, a))| (id, Area::new(a.left + at.left, a.top + at.top, a.right + at.left, a.bottom + at.top)))
            .collect()
    }

    fn drawer_icon(&self, i: usize) -> Option<Id> {
        self.shared.shelf().list(false).get(i).map(|i| i.id)
    }

    /// `None`: để Windows xử lý theo mặc định.
    pub fn panel_message(&self, message: u32, w: WPARAM, l: isize) -> Option<isize> {
        let window = self.panel.window.get();
        let at = (i32::from(l as i16), i32::from((l >> 16) as i16));
        match message {
            WM_ACTIVATE if w & 0xFFFF == WA_INACTIVE as usize => self.close_panel(),
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => self.paint_panel(),
            WM_KEYDOWN => self.panel_key(w as u16),
            WM_MOUSEMOVE => {
                if self.panel.sliding.get() {
                    self.slide(at.0);
                } else if !self.drag_icon() {
                    let part = self.part_at(at);
                    if self.panel.hot.replace(part) != part {
                        self.redraw_panel();
                        match part {
                            Some(Part::Icon(i)) => self.hint_for_icon(self.drawer_icon(i)),
                            _ => self.hide_hint(),
                        }
                    }
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => match self.part_at(at) {
                Some(Part::Slider) => {
                    self.panel.sliding.set(true);
                    // SAFETY: cửa sổ do luồng này tạo.
                    unsafe { SetCapture(window) };
                    self.slide(at.0);
                }
                Some(Part::Mute) => self.toggle_mute(),
                Some(Part::Device(i)) => {
                    let id = self.sound.borrow().as_ref().and_then(|s| s.devices.get(i).map(|d| d.0.clone()));
                    if let Some(id) = id {
                        _ = self.speaker.send(Order::Use(id));
                    }
                }
                Some(Part::Wave(i)) => self.pick_wave(i),
                Some(Part::NetworkPage) => {
                    self.close_panel();
                    run("ms-settings:network", "");
                }
                Some(Part::Mode(i)) => {
                    let chosen = self.power.borrow().choose(i);
                    *self.power.borrow_mut() = Modes::read();
                    self.redraw_panel();
                    if !chosen {
                        let text = "Windows không cho đổi mức hiệu năng trên máy này.".into();
                        self.notify(Words { from: None, title: "Chưa đổi được".into(), text });
                    }
                }
                Some(Part::PowerPage) => {
                    self.close_panel();
                    run("ms-settings:powersleep", "");
                }
                Some(Part::Back) => self.turn(-1),
                Some(Part::Next) => self.turn(1),
                Some(Part::Today) => {
                    let now = today();
                    self.panel.month.set(Month { year: i32::from(now.wYear), month: u32::from(now.wMonth) });
                    self.redraw_panel();
                }
                Some(Part::Icon(i)) => {
                    if let Some(id) = self.drawer_icon(i) {
                        self.icon_down(window, id, message == WM_LBUTTONDBLCLK);
                    }
                }
                None => {}
            },
            WM_LBUTTONUP => {
                if self.panel.sliding.replace(false) {
                    // SAFETY: không nhận con trỏ.
                    unsafe { ReleaseCapture() };
                } else {
                    self.icon_up();
                }
            }
            WM_RBUTTONDOWN | WM_RBUTTONUP => {
                if let Some(Part::Icon(i)) = self.part_at(at)
                    && let Some(id) = self.drawer_icon(i)
                {
                    self.icon_right(id, message == WM_RBUTTONUP);
                }
            }
            WM_MOUSEWHEEL => {
                let up = (w >> 16) as i16 > 0;
                match self.panel_spot() {
                    Some(Spot::Clock) => self.turn(if up { -1 } else { 1 }),
                    Some(Spot::Status(Status::Volume)) => self.nudge_volume(up),
                    _ => {}
                }
            }
            _ => return None,
        }
        Some(0)
    }

    fn turn(&self, by: i32) {
        self.panel.month.set(self.panel.month.get().moved(by));
        self.redraw_panel();
    }

    fn panel_key(&self, key: u16) {
        let clock = self.panel_spot() == Some(Spot::Clock);
        let sound = self.panel_spot() == Some(Spot::Status(Status::Volume));
        match key {
            VK_ESCAPE => self.close_panel(),
            VK_LEFT | VK_UP if clock => self.turn(-1),
            VK_RIGHT | VK_DOWN if clock => self.turn(1),
            VK_LEFT | VK_DOWN if sound => self.nudge_volume(false),
            VK_RIGHT | VK_UP if sound => self.nudge_volume(true),
            VK_SPACE if sound => self.toggle_mute(),
            _ => {}
        }
    }

    // ----- Vẽ -----

    fn paint_panel(&self) {
        let look = self.panel.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let colors = &look.colors;
        let parts = self.parts(look);
        let hot = self.panel.hot.get();
        paint(self.panel.window.get(), |sheet, w, h| {
            let mut p = Picture::new(w as usize, h as usize, colors.back);
            if let Some((_, a)) = parts.iter().find(|(p, _)| Some(*p) == hot && *p != Part::Slider) {
                p.cover(*a, look.px(6), colors.hover, 255);
            }
            match self.panel_spot() {
                Some(Spot::Status(Status::Volume)) => self.paint_sound(sheet, p, look, &parts),
                Some(Spot::Status(Status::Network)) => self.paint_waves(sheet, p, look, &parts),
                Some(Spot::Status(Status::Battery)) => self.paint_power(sheet, p, look, &parts),
                Some(Spot::Drawer) => self.paint_drawer(sheet, p, look, &parts),
                _ => self.paint_calendar(sheet, p, look, &parts),
            }
        });
    }

    fn paint_sound(&self, sheet: &Sheet, mut p: Picture, look: &Look, parts: &[(Part, Area)]) {
        let (colors, px) = (&look.colors, |n| look.px(n));
        let sound = self.sound.borrow().clone().unwrap_or_default();
        for (part, a) in parts {
            match part {
                Part::Device(i) if sound.devices.get(*i).is_some_and(|d| d.0 == sound.current) => {
                    p.cover(*a, px(6), colors.selected, 255);
                }
                Part::Slider => {
                    let middle = (a.top + a.bottom) / 2;
                    let at = a.left + a.width() * sound.percent as i32 / 100;
                    let fill = if sound.muted { rgb(colors.dim) } else { colors.accent };
                    let line = |left, right| Area::new(left, middle - px(2), right, middle + px(2));
                    p.cover(line(a.left, a.right), px(2), colors.line, 255);
                    p.cover(line(a.left, at), px(2), fill, 255);
                    let knob = Area::new(at - px(7), middle - px(7), at + px(7), middle + px(7));
                    p.cover(knob, px(7), fill, 255);
                }
                _ => {}
            }
        }
        p.outline(px(CORNER), colors.rim, 255);
        sheet.put(&p);
        let text = |t: &str, r: RECT, font: &Font, color, style| write(sheet.dc, &utf16(t), r, font, color, style);
        for (part, a) in parts {
            match part {
                Part::Device(i) => {
                    let name = sound.devices.get(*i).map_or("Không có loa", |d| &d.1);
                    let r = RECT { left: a.left + px(10), right: a.right - px(10), ..rect(a) };
                    text(name, r, &look.small, colors.text, DT_LEFT | DT_END_ELLIPSIS);
                }
                Part::Mute => write(sheet.dc, &[sound.symbol()], rect(a), &look.symbol, colors.text, DT_CENTER),
                Part::Slider => {
                    let r = RECT { left: a.right + px(6), right: a.right + px(52), ..rect(a) };
                    text(&format!("{}%", sound.percent), r, &look.name, colors.text, DT_RIGHT);
                }
                _ => {}
            }
        }
    }

    /// Bấm vào một mạng: đang nối thì ngắt, đã biết thì nối, chưa biết thì hỏi mật khẩu.
    fn pick_wave(&self, i: usize) {
        let Some(wave) = self.waves.borrow().get(i).cloned() else { return };
        if wave.joined && !self.panel.leaving.replace(true) {
            return self.redraw_panel();
        }
        self.close_panel();
        let say = |text: &str| {
            self.notify(Words { from: None, title: wave.name(), text: text.into() });
        };
        if wave.joined {
            return ask(Ask::Leave);
        }
        if !wave.profile.is_empty() {
            return ask(Ask::Known(wave));
        }
        match wave.lock {
            Lock::Other => say("Mạng này cần cách đăng nhập riêng, QCsearch chưa nối được."),
            Lock::Open => ask(Ask::New(wave, String::new())),
            _ => {
                let Some(password) = ask_secret(&format!("Mật khẩu Wi-Fi {}", wave.name()), "Nối") else {
                    return;
                };
                if is_password(&password) {
                    ask(Ask::New(wave, password))
                } else {
                    say("Mật khẩu Wi-Fi có từ 8 đến 63 ký tự.")
                }
            }
        }
    }

    fn paint_waves(&self, sheet: &Sheet, mut p: Picture, look: &Look, parts: &[(Part, Area)]) {
        let (colors, px) = (&look.colors, |n| look.px(n));
        let waves = self.waves.borrow();
        if let Some((_, a)) = parts.iter().find(|(p, _)| matches!(p, Part::Wave(0))).filter(|_| waves[0].joined) {
            p.cover(*a, px(6), colors.selected, 255);
        }
        p.outline(px(CORNER), colors.rim, 255);
        sheet.put(&p);
        let text = |t: &str, r: RECT, color, style| write(sheet.dc, &utf16(t), r, &look.small, color, style);
        if waves.is_empty() {
            let r = RECT { left: px(16), top: px(EDGE - 4), right: px(SOUND_WIDTH - 16), bottom: px(EDGE - 4 + ROW) };
            text("Chưa thấy mạng Wi-Fi nào", r, colors.dim, DT_LEFT);
        }
        for (part, a) in parts {
            let r = RECT { left: a.left + px(10), right: a.right - px(10), ..rect(a) };
            match part {
                Part::Wave(i) => {
                    let Some(w) = waves.get(*i) else { continue };
                    let about = match () {
                        () if w.joined && self.panel.leaving.get() => "bấm lại để ngắt".into(),
                        () if w.joined => "đang nối".into(),
                        () if !w.profile.is_empty() => format!("đã lưu, {}%", w.quality),
                        () if w.lock == Lock::Open => format!("không khóa, {}%", w.quality),
                        () => format!("{}%", w.quality),
                    };
                    text(&w.name(), RECT { right: r.right - px(104), ..r }, colors.text, DT_LEFT | DT_END_ELLIPSIS);
                    text(&about, RECT { left: r.right - px(100), ..r }, colors.dim, DT_RIGHT);
                }
                Part::NetworkPage => text("Cài đặt mạng của Windows", r, colors.dim, DT_LEFT),
                _ => {}
            }
        }
    }

    fn paint_power(&self, sheet: &Sheet, mut p: Picture, look: &Look, parts: &[(Part, Area)]) {
        let (colors, px) = (&look.colors, |n| look.px(n));
        let modes = self.power.borrow();
        let is_current = |part: &Part| matches!(part, Part::Mode(i) if Some(*i) == modes.current);
        if let Some((_, a)) = parts.iter().find(|(p, _)| is_current(p)) {
            p.cover(*a, px(6), colors.selected, 255);
        }
        p.outline(px(CORNER), colors.rim, 255);
        let width = p.width as i32;
        sheet.put(&p);
        let text = |t: &str, r: RECT, color| {
            write(sheet.dc, &utf16(t), r, &look.small, color, DT_LEFT | DT_END_ELLIPSIS);
        };
        let top = RECT { left: px(16), top: px(EDGE - 4), right: width - px(16), bottom: px(EDGE - 4 + ROW) };
        text(&self.battery.get().map(Battery::words).unwrap_or_default(), top, colors.dim);
        for (part, a) in parts {
            let r = RECT { left: a.left + px(10), right: a.right - px(10), ..rect(a) };
            match part {
                Part::Mode(i) => text(modes.list.get(*i).map_or("", |m| &m.0), r, colors.text),
                Part::PowerPage => text("Cài đặt nguồn của Windows", r, colors.dim),
                _ => {}
            }
        }
    }

    fn paint_drawer(&self, sheet: &Sheet, mut p: Picture, look: &Look, parts: &[(Part, Area)]) {
        let (colors, px) = (&look.colors, |n| look.px(n));
        let shelf = self.shared.shelf();
        let icons = shelf.list(false);
        for (icon, (_, a)) in icons.iter().zip(parts) {
            if let Some(g) = &icon.glyph {
                let side = px(20);
                let (x, y) = ((a.left + a.right - side) / 2, (a.top + a.bottom - side) / 2);
                g.resized(side as usize).draw(&mut p, x, y);
            }
        }
        p.outline(px(CORNER), colors.rim, 255);
        let whole = RECT { left: 0, top: 0, right: p.width as i32, bottom: p.height as i32 };
        sheet.put(&p);
        if icons.is_empty() {
            let text = utf16("Kéo biểu tượng cạnh đồng hồ vào đây để ẩn");
            write(sheet.dc, &text, whole, &look.small, colors.dim, DT_CENTER);
        }
    }

    fn paint_calendar(&self, sheet: &Sheet, mut p: Picture, look: &Look, parts: &[(Part, Area)]) {
        let (colors, px) = (&look.colors, |n| look.px(n));
        let (month, now) = (self.panel.month.get(), today());
        let this = month.year == i32::from(now.wYear) && month.month == u32::from(now.wMonth);
        let cell = |i: i32| {
            let (x, y) = (EDGE + i % 7 * DAY, 44 + 40 + 24 + i / 7 * DAY_TALL);
            Area::new(px(x), px(y), px(x + DAY), px(y + DAY_TALL))
        };
        let grid = month.grid();
        let is_today = |(day, inside): (u32, bool)| this && inside && day == u32::from(now.wDay);
        if let Some(i) = grid.iter().position(|d| is_today(*d)) {
            let a = cell(i as i32);
            let (x, y, r) = ((a.left + a.right) / 2, (a.top + a.bottom) / 2, px(15));
            p.cover(Area::new(x - r, y - r, x + r, y + r), r, colors.accent, 255);
        }
        p.cover(Area::new(0, px(44), p.width as i32, px(44) + px(1)), 0, colors.line, 255);
        p.outline(px(CORNER), colors.rim, 255);
        sheet.put(&p);
        let text =
            |t: &str, a: &Area, font: &Font, color, style| write(sheet.dc, &utf16(t), rect(a), font, color, style);
        for (part, a) in parts {
            match part {
                Part::Today => {
                    let inner = Area { left: a.left + px(6), ..*a };
                    text(&long_date(&now), &inner, &look.name, colors.text, DT_LEFT | DT_END_ELLIPSIS);
                }
                Part::Back => write(sheet.dc, &[0xE76B], rect(a), &look.chevron, colors.text, DT_CENTER),
                Part::Next => write(sheet.dc, &[0xE76C], rect(a), &look.chevron, colors.text, DT_CENTER),
                _ => {}
            }
        }
        let title = Area::new(px(EDGE + 2), px(48), px(EDGE + 190), px(80));
        text(&format!("Tháng {}, {}", month.month, month.year), &title, &look.name, colors.text, DT_LEFT);
        for (i, name) in ["T2", "T3", "T4", "T5", "T6", "T7", "CN"].into_iter().enumerate() {
            let a = Area { top: px(84), bottom: px(84 + 24), ..cell(i as i32) };
            text(name, &a, &look.small, colors.dim, DT_CENTER);
        }
        for (i, day) in grid.iter().enumerate() {
            let color = match day {
                d if is_today(*d) => colors.on_accent,
                (_, true) => colors.text,
                _ => colors.dim,
            };
            let font = if day.1 { &look.name } else { &look.small };
            text(&day.0.to_string(), &cell(i as i32), font, color, DT_CENTER);
        }
    }

    // ----- Chú thích -----

    /// Hiện `text` ngay trên `anchor` (khung trên màn hình).
    pub fn show_hint(&self, text: &str, anchor: &Area, dpi: u32) {
        if text.is_empty() {
            return self.hide_hint();
        }
        if self.hint.window.get().is_null() {
            self.hint.window.set(create(HINT_CLASS, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT));
        }
        let window = self.hint.window.get();
        let look = Look::new(dpi);
        let px = |n| look.px(n);
        let mut r = RECT { left: 0, top: 0, right: px(380), bottom: 0 };
        let chars = utf16(text);
        // SAFETY: DC tạo và hủy trong hàm này; `r` là nơi nhận; độ dài chữ khớp với mảng.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, look.small.raw());
            let style = DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK;
            DrawTextW(dc, chars.as_ptr(), chars.len() as i32, &mut r, style);
            SelectObject(dc, old);
            DeleteDC(dc);
        }
        let (w, h) = (r.right + px(18), r.bottom + px(12));
        let screen = monitor_areas(monitor_of(self.main_bar().map_or(window, |b| b.window))).0;
        let screen = self.bar_near(anchor).map_or(screen, |b| monitor_areas(monitor_of(b.window)).0);
        let x = ((anchor.left + anchor.right - w) / 2).min(screen.right - w - px(4)).max(screen.left + px(4));
        *self.hint.text.borrow_mut() = (text.to_owned(), Some(look));
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        // SAFETY: cửa sổ do luồng này tạo.
        unsafe {
            SetWindowPos(window, HWND_TOPMOST, x, anchor.top - h - scaled(dpi, 6), w, h, flags);
            InvalidateRect(window, null(), 0);
        }
        round(window, w, h, scaled(dpi, 6));
    }

    pub fn hide_hint(&self) {
        if !self.hint.window.get().is_null() {
            // SAFETY: như trên.
            unsafe { ShowWindow(self.hint.window.get(), SW_HIDE) };
        }
    }

    pub fn is_hint_shown(&self) -> bool {
        qc_look::window::is_visible(self.hint.window.get())
    }

    pub fn paint_hint(&self) {
        let text = self.hint.text.borrow();
        let (text, Some(look)) = (&text.0, &text.1) else { return };
        let (colors, px) = (&look.colors, |n| look.px(n));
        paint(self.hint.window.get(), |sheet, w, h| {
            let mut p = Picture::new(w as usize, h as usize, colors.back);
            p.outline(px(6), colors.rim, 255);
            sheet.put(&p);
            let mut r = RECT { left: px(9), top: px(6), right: w - px(8), bottom: h };
            let chars = utf16(text);
            // SAFETY: độ dài chữ khớp với mảng; DC và font còn sống.
            unsafe {
                SelectObject(sheet.dc, look.small.raw());
                SetTextColor(sheet.dc, colors.text);
                DrawTextW(sheet.dc, chars.as_ptr(), chars.len() as i32, &mut r, DT_NOPREFIX | DT_WORDBREAK);
            }
        });
    }

    /// Chú thích của một biểu tượng trong ngăn.
    fn hint_for_icon(&self, id: Option<Id>) {
        let Some(id) = id else { return self.hide_hint() };
        let tip = self.shared.shelf().find(&id).map(|i| i.tip.clone()).unwrap_or_default();
        let place = self.drawer_places().into_iter().find(|(i, _)| *i == id);
        let dpi = self.panel.look.borrow().as_ref().map_or(96, |l| l.dpi);
        match place {
            Some((_, a)) if qc_look::window::exists(window_of(&id)) => self.show_hint(&tip, &a, dpi),
            _ => self.hide_hint(),
        }
    }
}

fn scaled(dpi: u32, n: i32) -> i32 {
    qc_look::scale(n, dpi)
}

/// Dòng chú thích.
pub struct Hint {
    window: Cell<HWND>,
    text: RefCell<(String, Option<Look>)>,
}

impl Default for Hint {
    fn default() -> Self {
        Self { window: Cell::new(null_mut()), text: RefCell::default() }
    }
}
