//! Lấy icon từ Windows ở luồng nền.
#![allow(unsafe_code)]

use std::ptr::null;
use std::sync::{Arc, mpsc};

use qc_core::text::wtf8_to_utf16;
use qc_service::security::wide;
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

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

fn load(key: &IconKey) -> Option<Icon> {
    let (path, attributes, by_type) = match key {
        IconKey::Folder => (wide("x"), FILE_ATTRIBUTE_DIRECTORY, SHGFI_USEFILEATTRIBUTES),
        IconKey::Type(ext) => (wide(&format!("x.{ext}")), FILE_ATTRIBUTE_NORMAL, SHGFI_USEFILEATTRIBUTES),
        IconKey::File(path) => (wtf8_to_utf16(path).into_iter().chain([0]).collect(), 0, 0),
    };
    let mut info = SHFILEINFOW::default();
    // SAFETY: đường dẫn kết thúc bằng 0; `info` là nơi nhận, đúng cỡ.
    let ok = unsafe {
        SHGetFileInfoW(
            path.as_ptr(),
            attributes,
            &mut info,
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | by_type,
        )
    };
    (ok != 0 && !info.hIcon.is_null()).then_some(Icon(info.hIcon))
}

/// Nhận tên icon cần lấy; kết quả gửi về hộp thư.
pub fn start(mail: Arc<Mailbox>) -> mpsc::Sender<IconKey> {
    let (sender, wanted) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: luồng này chỉ dùng COM qua SHGetFileInfoW và sống đến hết chương trình.
        unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        for key in wanted {
            let icon = load(&key);
            mail.post(Event::Icon(key, icon));
        }
    });
    sender
}
