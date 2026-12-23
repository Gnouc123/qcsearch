//! Lấy icon từ Windows ở luồng nền.
#![allow(unsafe_code)]

use std::ptr::null_mut;
use std::sync::{Arc, mpsc};

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::UI::Shell::{
    ILFree, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
    SHParseDisplayName,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

use crate::apps::APPS_FOLDER;
use crate::com::Com;
use crate::icon::IconKey;
use crate::mail::{Event, Mailbox};

pub struct Icon(HICON);

// SAFETY: HICON là mã số dùng được từ mọi luồng trong tiến trình.
unsafe impl Send for Icon {}

impl Icon {
    pub fn raw(&self) -> HICON {
        self.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: icon do SHGetFileInfoW cấp cho riêng ta, chỉ hủy một lần.
        unsafe { DestroyIcon(self.0) };
    }
}

fn ask(what: *const u16, attributes: u32, how: u32) -> Option<Icon> {
    let mut info = SHFILEINFOW::default();
    let size = size_of::<SHFILEINFOW>() as u32;
    // SAFETY: nơi gọi bảo đảm `what` là chuỗi kết thúc bằng 0, hoặc là PIDL nếu có SHGFI_PIDL; `info` đúng cỡ.
    let ok = unsafe { SHGetFileInfoW(what, attributes, &mut info, size, SHGFI_ICON | SHGFI_LARGEICON | how) };
    (ok != 0 && !info.hIcon.is_null()).then_some(Icon(info.hIcon))
}

/// Ứng dụng không phải là file nên phải hỏi bằng mã của Windows.
fn load_app(path: &[u16]) -> Option<Icon> {
    let mut item = null_mut();
    // SAFETY: chuỗi kết thúc bằng 0; `item` nhận vùng nhớ do Windows cấp, được trả lại đúng một lần.
    unsafe {
        if SHParseDisplayName(path.as_ptr(), null_mut(), &mut item, 0, null_mut()) < 0 {
            return None;
        }
        let icon = ask(item.cast_const().cast(), 0, SHGFI_PIDL);
        ILFree(item);
        icon
    }
}

fn load(key: &IconKey) -> Option<Icon> {
    let native = |path: &[u8]| -> Vec<u16> { wtf8_to_utf16(path).into_iter().chain([0]).collect() };
    let (path, attributes, by_type) = match key {
        IconKey::Folder => (wide("x"), FILE_ATTRIBUTE_DIRECTORY, SHGFI_USEFILEATTRIBUTES),
        IconKey::Type(ext) => (wide(&format!("x.{ext}")), FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES),
        IconKey::File(path) if path.starts_with(APPS_FOLDER.as_bytes()) => return load_app(&native(path)),
        IconKey::File(path) => (native(path), 0, 0),
    };
    ask(path.as_ptr(), attributes, by_type)
}

/// Nhận tên icon cần lấy; kết quả gửi về hộp thư.
pub fn start(mail: Arc<Mailbox>) -> mpsc::Sender<IconKey> {
    let (sender, wanted) = mpsc::channel();
    std::thread::spawn(move || {
        let _com = Com::start();
        for key in wanted {
            let icon = load(&key);
            mail.post(Event::Icon(key, icon));
        }
    });
    sender
}
