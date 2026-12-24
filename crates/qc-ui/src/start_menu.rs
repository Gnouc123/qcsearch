//! Danh sách ứng dụng của Windows, tự cập nhật khi cài hoặc gỡ ứng dụng.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::Duration;

use qc_core::text::wtf8_from_utf16;
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_FAILED};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification,
    FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::SystemServices::SFGAO_FOLDER;
use windows_sys::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};
use windows_sys::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_CommonPrograms, FOLDERID_LocalAppData, FOLDERID_Programs, SHCreateItemFromParsingName,
    SIGDN, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows_sys::core::{GUID, HRESULT};

use crate::apps::{APPS_FOLDER, App, without_repeats};
use crate::com::{Com, Object, Unknown, check, take_text};
use crate::icon::extension;
use crate::mail::{Event, Mailbox};
use crate::settings::known_folder;

const IID_SHELL_ITEM: GUID = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
const IID_ENUM_SHELL_ITEMS: GUID = GUID::from_u128(0x70629033_e363_4a28_a567_0db78006e6d7);
/// Thư mục con trong Start Menu sâu nhất sẽ xem.
const DEPTH: u32 = 6;
/// Đọc lại sau khi có thay đổi: lần đầu khi việc cài đặt đã lắng xuống, lần sau cho ứng dụng Store,
/// vốn tạo thư mục trước rồi mới đăng ký với Windows.
const SETTLE: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(25)];

/// Các bảng hàm dưới đây đúng thứ tự trong `shobjidl_core.h`.
#[repr(C)]
struct ShellItem {
    unknown: Unknown,
    bind: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *const GUID, *mut *mut c_void) -> HRESULT,
    parent: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    name: unsafe extern "system" fn(*mut c_void, SIGDN, *mut *mut u16) -> HRESULT,
    attributes: unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> HRESULT,
}

#[repr(C)]
struct EnumShellItems {
    unknown: Unknown,
    next: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void, *mut u32) -> HRESULT,
}

/// Một mục của Windows: thư mục, shortcut hoặc ứng dụng.
struct Entry(Object);

impl Entry {
    fn open(place: &str) -> io::Result<Self> {
        let mut out = null_mut();
        // SAFETY: tên kết thúc bằng 0; `out` là nơi nhận.
        let code = unsafe { SHCreateItemFromParsingName(wide(place).as_ptr(), null_mut(), &IID_SHELL_ITEM, &mut out) };
        Object::take(code, out).map(Self)
    }

    fn table(&self) -> &ShellItem {
        // SAFETY: mọi `Entry` đều được hỏi bằng IID_SHELL_ITEM hoặc lấy từ IEnumShellItems.
        unsafe { self.0.table() }
    }

    fn name(&self, kind: SIGDN) -> Option<Vec<u16>> {
        let mut text = null_mut();
        // SAFETY: `text` là nơi nhận chuỗi do Windows cấp, được trả lại trong `take_text`.
        unsafe {
            let code = (self.table().name)(self.0.raw(), kind, &mut text);
            take_text(text).filter(|_| code >= 0)
        }
    }

    fn is_folder(&self) -> bool {
        let mut found = 0;
        // SAFETY: `found` là nơi nhận.
        let code = unsafe { (self.table().attributes)(self.0.raw(), SFGAO_FOLDER, &mut found) };
        code >= 0 && found & SFGAO_FOLDER != 0
    }

    fn children(&self) -> io::Result<Vec<Self>> {
        let mut out = null_mut();
        // SAFETY: các GUID sống mãi; `out` là nơi nhận.
        let code =
            unsafe { (self.table().bind)(self.0.raw(), null_mut(), &BHID_EnumItems, &IID_ENUM_SHELL_ITEMS, &mut out) };
        let list = Object::take(code, out)?;
        // SAFETY: vừa hỏi bằng IID_ENUM_SHELL_ITEMS.
        let table: &EnumShellItems = unsafe { list.table() };
        let mut all = Vec::new();
        loop {
            let (mut item, mut got) = (null_mut(), 0);
            // SAFETY: lấy một mục mỗi lần; `item` và `got` là nơi nhận.
            check(unsafe { (table.next)(list.raw(), 1, &mut item, &mut got) })?;
            if got == 0 || item.is_null() {
                return Ok(all);
            }
            all.push(Self(Object::take(0, item)?));
        }
    }

    fn app(&self, path: Vec<u8>) -> Option<App> {
        Some(App::new(String::from_utf16_lossy(&self.name(SIGDN_NORMALDISPLAY)?), path))
    }
}

/// Mọi ứng dụng trên máy: ứng dụng thường, ứng dụng Microsoft Store và shortcut trong Start Menu.
pub fn list() -> Vec<App> {
    let _com = Com::start();
    // Không đọc được phần nào thì vẫn dùng các phần còn lại.
    let apps = Entry::open(APPS_FOLDER.trim_end_matches('\\')).and_then(|f| f.children()).unwrap_or_default();
    let apps = apps.iter().filter_map(|a| {
        let id = wtf8_from_utf16(&a.name(SIGDN_PARENTRELATIVEPARSING)?);
        a.app([APPS_FOLDER.as_bytes(), &id].concat())
    });
    let mut shortcuts = Vec::new();
    for folder in program_folders() {
        if let Some(folder) = folder.to_str().and_then(|f| Entry::open(f).ok()) {
            add_shortcuts(&folder, DEPTH, &mut shortcuts);
        }
    }
    without_repeats(apps.collect(), shortcuts)
}

fn add_shortcuts(folder: &Entry, depth: u32, out: &mut Vec<App>) {
    for item in folder.children().unwrap_or_default() {
        if item.is_folder() {
            if depth > 0 {
                add_shortcuts(&item, depth - 1, out);
            }
        } else if let Some(path) = item.name(SIGDN_FILESYSPATH).map(|p| wtf8_from_utf16(&p))
            && ["lnk", "appref-ms"].contains(&extension(&path).as_str())
        {
            out.extend(item.app(path));
        }
    }
}

/// Start Menu của riêng người dùng và của cả máy.
fn program_folders() -> Vec<PathBuf> {
    [FOLDERID_Programs, FOLDERID_CommonPrograms].iter().filter_map(known_folder).collect()
}

/// Báo khi một thư mục đổi, không phải thăm dò.
pub(crate) struct Watch(HANDLE);

impl Watch {
    pub(crate) fn new(folder: &Path, inside: bool, what: FILE_NOTIFY_CHANGE) -> Option<Self> {
        // SAFETY: đường dẫn kết thúc bằng 0; giá trị trả về được kiểm tra.
        let h = unsafe { FindFirstChangeNotificationW(wide(folder.to_str()?).as_ptr(), i32::from(inside), what) };
        (h != INVALID_HANDLE_VALUE).then_some(Self(h))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: handle do `new` nhận, chỉ đóng một lần.
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

/// Đọc danh sách bằng `list` ở luồng nền, gửi về hộp thư, và gửi lại mỗi khi có ứng dụng được cài hay gỡ.
pub fn start(mail: Arc<Mailbox>, list: fn() -> Vec<App>) {
    std::thread::spawn(move || {
        let names = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let mut watches: Vec<_> = program_folders().iter().filter_map(|f| Watch::new(f, true, names)).collect();
        // Mỗi ứng dụng Store có một thư mục ở đây.
        let store = known_folder(&FOLDERID_LocalAppData).map(|f| f.join("Packages"));
        watches.extend(store.and_then(|f| Watch::new(&f, false, FILE_NOTIFY_CHANGE_DIR_NAME)));
        mail.post(Event::Apps(list()));
        while wait(&watches) {
            for pause in SETTLE {
                std::thread::sleep(pause);
                mail.post(Event::Apps(list()));
            }
        }
    });
}

/// Chờ đến khi có thay đổi. `false` nếu không theo dõi được.
pub(crate) fn wait(watches: &[Watch]) -> bool {
    let handles: Vec<HANDLE> = watches.iter().map(|w| w.0).collect();
    if handles.is_empty() {
        return false;
    }
    // SAFETY: các handle sống cùng `watches`; số lượng đúng với mảng.
    let code = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
    if code == WAIT_FAILED {
        return false;
    }
    // Chỉ báo lại handle đã báo; các handle khác nếu cũng đã đổi thì lần chờ sau trả về ngay.
    // SAFETY: handle còn sống.
    handles.get(code as usize).is_some_and(|h| unsafe { FindNextChangeNotification(*h) } != 0)
}
