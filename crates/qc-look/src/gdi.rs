//! Font, cọ và ảnh của GDI, tự trả lại khi xong.
#![allow(unsafe_code)]
// Handle của Windows là mã số, không phải địa chỉ để đọc.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;

use crate::colors::rgb;
use crate::scale;
use crate::shapes::Picture;
use crate::window::wide;

pub struct Font(HFONT);

impl Font {
    pub fn raw(&self) -> HFONT {
        self.0
    }

    pub fn new(name: &str, height: i32, dpi: u32) -> Self {
        Self::with_weight(name, height, FW_NORMAL, dpi)
    }

    pub fn with_weight(name: &str, height: i32, weight: u32, dpi: u32) -> Self {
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
    pub fn new(color: u32) -> Self {
        // SAFETY: không nhận con trỏ.
        Self(unsafe { CreateSolidBrush(rgb(color)) })
    }
}

/// Ảnh của Windows mà ta đọc, ghi được từng điểm.
pub struct Sheet {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Sheet {
    pub fn new(width: i32, height: i32) -> Option<Self> {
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

    pub fn put(&self, picture: &Picture) {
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

/// Bề rộng của `text` khi viết bằng `font`.
pub fn width_of(dc: HDC, text: &[u16], font: &Font) -> i32 {
    let mut size = SIZE::default();
    // SAFETY: độ dài chữ khớp với mảng; `size` là nơi nhận; DC và font còn sống.
    unsafe {
        SelectObject(dc, font.raw());
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    }
    size.cx
}

/// Viết một dòng chữ vào giữa chiều cao của `area`.
pub fn write(dc: HDC, text: &[u16], mut area: RECT, font: &Font, color: COLORREF, style: DRAW_TEXT_FORMAT) {
    if text.is_empty() {
        return;
    }
    let style = style | DT_SINGLELINE | DT_NOPREFIX | DT_VCENTER;
    // SAFETY: độ dài chữ khớp với mảng; DC và font còn sống.
    unsafe {
        SelectObject(dc, font.raw());
        SetTextColor(dc, color);
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, style);
    }
}
