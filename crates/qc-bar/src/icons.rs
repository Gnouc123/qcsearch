//! Lấy hình của cửa sổ và của biểu tượng cạnh đồng hồ.
#![allow(unsafe_code)]

use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use qc_look::window::wide;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Shell::{
    ILFree, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::app::{Event, Mail};
use crate::glyph::Glyph;
use crate::pins::Pin;
use crate::tasks::Window;
use crate::windows::{Com, Program, apps_folder, handle};

/// Chép hình ra điểm ảnh. Không giữ và không hủy `icon`.
pub fn glyph_of(icon: HICON) -> Option<Glyph> {
    let mut info = ICONINFO::default();
    // SAFETY: handle sai thì hàm báo lỗi; hai ảnh nhận được đều được hủy.
    unsafe {
        if GetIconInfo(icon, &mut info) == 0 {
            return None;
        }
        let dc = GetDC(null_mut());
        let colors = (!info.hbmColor.is_null()).then(|| read(dc, info.hbmColor)).flatten();
        let mask = read(dc, info.hbmMask);
        ReleaseDC(null_mut(), dc);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        let clear = |pixels: &[u32]| pixels.iter().map(|p| p & 0xFF_FFFF != 0).collect::<Vec<_>>();
        match (colors, mask) {
            (Some((w, h, colors)), mask) if w == h => {
                let mask = mask.filter(|m| m.2.len() == colors.len()).map(|m| clear(&m.2));
                Glyph::new(w, &colors, mask.as_deref())
            }
            // Hình đen trắng: nửa trên là chỗ trong suốt, nửa dưới là màu.
            (None, Some((w, h, both))) if h == 2 * w => {
                let (clear_part, color) = both.split_at(w * w);
                let color: Vec<u32> = color.iter().map(|c| c & 0xFF_FFFF).collect();
                Glyph::new(w, &color, Some(&clear(clear_part)))
            }
            _ => None,
        }
    }
}

/// # Safety
/// `dc` và `bitmap` còn sống, `bitmap` không nằm trong DC nào.
unsafe fn read(dc: HDC, bitmap: HBITMAP) -> Option<(usize, usize, Vec<u32>)> {
    /// Không hình nào của ứng dụng lớn hơn thế này.
    const MOST: i32 = 1024;
    let mut about = BITMAP::default();
    let mut info = BITMAPINFO::default();
    // SAFETY: theo điều kiện của hàm này; mảng đủ chỗ cho ảnh 32 bit có cỡ đã khai.
    unsafe {
        if GetObjectW(bitmap, size_of::<BITMAP>() as i32, (&raw mut about).cast()) == 0 {
            return None;
        }
        let (w, h) = (about.bmWidth, about.bmHeight);
        if !(1..=MOST).contains(&w) || !(1..=2 * MOST).contains(&h) {
            return None;
        }
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut pixels = vec![0u32; (w * h) as usize];
        let to = pixels.as_mut_ptr().cast();
        (GetDIBits(dc, bitmap, 0, h as u32, to, &mut info, DIB_RGB_COLORS) == h)
            .then_some((w as usize, h as usize, pixels))
    }
}

/// Hình mà cửa sổ tự khai. App treo thì bỏ qua sau 0,2 giây.
fn from_window(window: Window) -> Option<Glyph> {
    let w = handle(window);
    let ask = |kind: u32| {
        let mut out = 0;
        // SAFETY: `out` là nơi nhận; lời gọi có hạn chờ.
        unsafe { SendMessageTimeoutW(w, WM_GETICON, kind as usize, 0, SMTO_ABORTIFHUNG, 200, &mut out) };
        out as HICON
    };
    // SAFETY: handle sai thì trả về 0.
    let class = |index| unsafe { GetClassLongPtrW(w, index) as HICON };
    let ways: [&dyn Fn() -> HICON; 5] =
        [&|| ask(ICON_BIG), &|| class(GCLP_HICON), &|| ask(ICON_SMALL2), &|| ask(ICON_SMALL), &|| class(GCLP_HICONSM)];
    ways.iter().map(|way| way()).filter(|i| !i.is_null()).find_map(glyph_of)
}

fn ask_shell(what: *const u16, how: u32) -> Option<Glyph> {
    let mut info = SHFILEINFOW::default();
    let size = size_of::<SHFILEINFOW>() as u32;
    // SAFETY: nơi gọi bảo đảm `what` là chuỗi kết thúc bằng 0, hoặc là PIDL nếu có SHGFI_PIDL; `info` đúng cỡ;
    // hình nhận được là của ta và được hủy đúng một lần.
    unsafe {
        let ok = SHGetFileInfoW(what, 0, &mut info, size, SHGFI_ICON | SHGFI_LARGEICON | how);
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let glyph = glyph_of(info.hIcon);
        DestroyIcon(info.hIcon);
        glyph
    }
}

fn from_shell(name: &str) -> Option<Glyph> {
    let mut item = null_mut();
    // SAFETY: chuỗi kết thúc bằng 0; `item` nhận vùng nhớ do Windows cấp, được trả lại đúng một lần.
    unsafe {
        if SHParseDisplayName(wide(name).as_ptr(), null_mut(), &mut item, 0, null_mut()) < 0 {
            return None;
        }
        let glyph = ask_shell(item.cast_const().cast(), SHGFI_PIDL);
        ILFree(item);
        glyph
    }
}

/// Việc nhờ luồng lấy hình làm.
pub enum Wanted {
    Window(Window, Program),
    Pin(Pin),
}

impl Wanted {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Window(a, _), Self::Window(b, _)) => a == b,
            (Self::Pin(a), Self::Pin(b)) => a.key() == b.key(),
            _ => false,
        }
    }
}

/// Hình của ứng dụng ghim. Hỏi chương trình trước lối tắt, vì hình của lối tắt có kèm mũi tên.
fn load_pin(pin: &Pin) -> Option<Glyph> {
    let store = (!pin.id.is_empty()).then(|| from_shell(&apps_folder(&pin.id))).flatten();
    let program = || (!pin.program.is_empty()).then(|| ask_shell(wide(&pin.program).as_ptr(), 0)).flatten();
    store.or_else(program).or_else(|| from_shell(&pin.open))
}

fn load(window: Window, program: &Program) -> Option<Glyph> {
    if program.is_store()
        && let Some(g) = from_shell(&program.shell_name())
    {
        return Some(g);
    }
    from_window(window).or_else(|| ask_shell(wide(&program.path).as_ptr(), 0))
}

/// Nhận cửa sổ hoặc ứng dụng ghim cần lấy hình; kết quả gửi về hộp thư.
pub fn start(mail: Arc<Mail>) -> Sender<Wanted> {
    let (sender, wanted) = channel::<Wanted>();
    std::thread::spawn(move || {
        let _com = Com::start();
        while let Ok(first) = wanted.recv() {
            // Cùng một cửa sổ bị hỏi nhiều lần liền nhau thì chỉ lấy lần cuối.
            let mut batch = vec![first];
            for next in wanted.try_iter() {
                batch.retain(|w| !w.same(&next));
                batch.push(next);
            }
            for wanted in batch {
                mail.post(match wanted {
                    Wanted::Window(w, program) => Event::Icon(w, load(w, &program)),
                    Wanted::Pin(pin) => Event::PinIcon(pin.key(), load_pin(&pin)),
                });
            }
        }
    });
    sender
}
