//! Hỏi Windows về các cửa sổ ứng dụng, và làm theo cú bấm vào nút của chúng.
#![allow(unsafe_code)]
// Handle cửa sổ là con trỏ về hình thức, nhưng không ai đọc vùng nhớ nó trỏ tới.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::path::Path;
use std::ptr::{null, null_mut};

use qc_look::window::{area_of, class_of, exists, is_visible, owner_of, program_path, wide};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows::core::{BSTR, HSTRING};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

use crate::filter::{Facts, has_button};
use crate::pins::Pin;
use crate::tasks::Window;

pub fn handle(window: Window) -> HWND {
    window as HWND
}

pub fn facts(window: HWND) -> Facts {
    let mut cloaked = 0u32;
    // SAFETY: các hàm chỉ nhận handle; handle sai thì báo lỗi hoặc trả về 0. `cloaked` là nơi nhận 4 byte.
    unsafe {
        let visible = is_visible(window);
        if !visible {
            return Facts::default();
        }
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let area = area_of(window);
        Facts {
            visible,
            cloaked: cloaked != 0,
            owned: !GetWindow(window, GW_OWNER).is_null(),
            app: style & WS_EX_APPWINDOW != 0,
            tool: style & WS_EX_TOOLWINDOW != 0,
            no_activate: style & WS_EX_NOACTIVATE != 0,
            // Windows gắn dấu này khi chương trình gọi `ITaskbarList::DeleteTab`.
            removed: !GetPropW(window, wide("ITaskList_Deleted").as_ptr()).is_null(),
            width: area.width(),
            height: area.height(),
            class: class_of(window),
        }
    }
}

/// Mọi cửa sổ có nút, cửa sổ nằm dưới cùng đứng trước (thường là mở trước).
pub fn all() -> Vec<Window> {
    unsafe extern "system" fn add(window: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` là con trỏ tới `Vec` ở dưới, còn sống suốt EnumWindows.
        unsafe { (*(out as *mut Vec<Window>)).push(window as Window) };
        1
    }
    let mut list: Vec<Window> = Vec::with_capacity(512);
    // SAFETY: `add` đúng kiểu và chỉ chạy trong lời gọi này.
    unsafe { EnumWindows(Some(add), (&raw mut list) as LPARAM) };
    // SAFETY: không nhận tham số.
    let me = unsafe { GetCurrentProcessId() };
    list.retain(|w| is_visible(handle(*w)) && owner_of(handle(*w)).1 != me && has_button(&facts(handle(*w))));
    list.reverse();
    list
}

/// Tên trong danh sách ứng dụng của Windows.
pub fn apps_folder(id: &str) -> String {
    format!(r"shell:AppsFolder\{id}")
}

/// Tên hiện ra của một mục trong Windows; trống nếu không có mục đó. Cần COM đã sẵn sàng.
pub fn shown_name(item: &str) -> Option<String> {
    // SAFETY: chuỗi sống hết lời gọi; tên trả về do Windows cấp, được trả lại đúng một lần.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(item), None).ok()?;
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        text.filter(|t| !t.is_empty())
    }
}

/// Mã của ứng dụng cài theo gói (như từ Microsoft Store). Đường dẫn của loại này đổi sau mỗi lần cập nhật.
fn package_id(process: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    // SAFETY: `len` là độ dài bộ đệm; handle được đóng đúng một lần.
    let code = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let code = GetApplicationUserModelId(handle, &mut len, buf.as_mut_ptr());
        CloseHandle(handle);
        code
    };
    let end = buf.iter().position(|u| *u == 0)?;
    (code == 0 && end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

/// Chương trình của một cửa sổ.
#[derive(Debug, Clone, Default)]
pub struct Program {
    pub path: String,
    /// Tên mà Windows dùng để gộp nút; app Store luôn có.
    pub id: String,
}

impl Program {
    /// Cần COM đã sẵn sàng trên luồng này.
    pub fn of(window: HWND) -> Self {
        let id = || {
            // SAFETY: handle sai thì hàm báo lỗi; khóa là hằng của Windows.
            let value = unsafe {
                let store: IPropertyStore =
                    SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(window)).ok()?;
                store.GetValue(&PKEY_AppUserModel_ID).ok()?
            };
            BSTR::try_from(&value).ok().map(|s| String::from_utf16_lossy(&s))
        };
        let process = owner_of(window).1;
        let path = program_path(process);
        // Ứng dụng cài theo gói đều nằm trong thư mục này; các ứng dụng khác thì khỏi hỏi.
        let package = || path.to_lowercase().contains(r"\windowsapps\").then(|| package_id(process)).flatten();
        let id = id().filter(|id| !id.is_empty()).or_else(package).unwrap_or_default();
        Self { path, id }
    }

    /// Cửa sổ cùng mã này gộp chung một nút.
    pub fn key(&self, window: Window) -> String {
        match () {
            () if !self.id.is_empty() => self.id.clone(),
            () if !self.path.is_empty() => self.path.to_lowercase(),
            () => format!("?{window}"),
        }
    }

    pub fn is_store(&self) -> bool {
        self.id.contains('!') && self.path.to_lowercase().ends_with(r"\applicationframehost.exe")
    }

    /// Tên trong danh sách ứng dụng của Windows.
    pub fn shell_name(&self) -> String {
        apps_folder(&self.id)
    }

    /// Tên ngắn để hiện khi nút gộp nhiều cửa sổ.
    pub fn name(&self) -> String {
        let stem = Path::new(&self.path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        described(&self.path).unwrap_or(stem)
    }

    /// Để ghim ứng dụng này.
    pub fn pin(&self) -> Pin {
        // Mở theo tên thì vẫn đúng khi ứng dụng cập nhật sang thư mục khác.
        let shell = Some(self.shell_name()).filter(|n| !self.id.is_empty() && shown_name(n).is_some());
        Pin {
            program: self.path.clone(),
            id: self.id.clone(),
            open: shell.unwrap_or_else(|| self.path.clone()),
            name: self.name(),
        }
    }

    /// Mở thêm một cửa sổ.
    pub fn open(&self) {
        if self.id.contains('!') { run(&self.shell_name(), "") } else { run(&self.path, "") }
    }
}

/// Tên mà hãng làm ghi trong file chương trình.
fn described(path: &str) -> Option<String> {
    let path = wide(path);
    let (mut data, mut len) = (null_mut(), 0);
    // SAFETY: các chuỗi kết thúc bằng 0; `info` dài đúng như Windows báo; con trỏ trả về nằm trong `info`, còn
    // sống khi được đọc, và độ dài của nó được kiểm tra.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        let mut info = vec![0u8; size as usize];
        if size == 0 || GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let list = wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(info.as_ptr().cast(), list.as_ptr(), &mut data, &mut len) == 0 || len < 4 {
            return None;
        }
        let [language, code] = data.cast::<[u16; 2]>().read_unaligned();
        let name = wide(&format!(r"\StringFileInfo\{language:04x}{code:04x}\FileDescription"));
        if VerQueryValueW(info.as_ptr().cast(), name.as_ptr(), &mut data, &mut len) == 0 || len == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(data.cast::<u16>(), len as usize);
        let text = String::from_utf16_lossy(text.split(|u| *u == 0).next()?);
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }
}

/// Mở như khi bấm đúp. Lỗi thì Windows tự báo.
pub fn run(what: &str, arguments: &str) {
    run_as(what, arguments, false);
}

pub fn run_as(what: &str, arguments: &str, admin: bool) {
    if what.is_empty() {
        return;
    }
    let (what, arguments) = (wide(what), wide(arguments));
    let verb = wide("runas");
    // Mở chương trình có thể lâu, không được giữ thanh lại.
    std::thread::spawn(move || {
        let _com = Com::start();
        let verb = if admin { verb.as_ptr() } else { null() };
        // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
        unsafe { ShellExecuteW(null_mut(), verb, what.as_ptr(), arguments.as_ptr(), null(), SW_SHOWNORMAL) };
    });
}

/// Trong lúc còn sống, luồng này dùng được COM.
pub struct Com(std::marker::PhantomData<*mut ()>);

impl Com {
    pub fn start() -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: đi cặp với Drop, vốn chạy trên cùng luồng vì kiểu này không chuyển luồng được.
        _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(std::marker::PhantomData)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: đi cặp với `start`.
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

/// Tiêu đề, hỏi thẳng Windows nên không phải chờ app đang treo.
pub fn title(window: Window) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: bộ đệm dài đúng như đã báo.
    let n = unsafe { InternalGetWindowText(handle(window), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn is_minimized(window: Window) -> bool {
    // SAFETY: handle sai thì trả về 0.
    unsafe { IsIconic(handle(window)) != 0 }
}

/// Cửa sổ có nút mà người dùng đang làm việc: hộp thoại thì tính cho cửa sổ chủ của nó.
pub fn front() -> Window {
    // SAFETY: không nhận con trỏ; handle sai thì trả về rỗng.
    unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) as Window }
}

/// Đưa cửa sổ lên trước. Chạy trên luồng riêng vì app treo có thể giữ lời gọi lại.
pub fn show(window: Window) {
    std::thread::spawn(move || {
        let w = handle(window);
        // SAFETY: các hàm chỉ nhận handle; handle sai thì báo lỗi.
        unsafe {
            if IsIconic(w) != 0 {
                ShowWindowAsync(w, SW_RESTORE);
            }
            // Đang có hộp thoại thì đưa hộp thoại lên, như taskbar của Windows.
            let popup = GetLastActivePopup(w);
            SetForegroundWindow(if is_visible(popup) { popup } else { w });
        }
    });
}

pub fn minimize(window: Window) {
    // SAFETY: như trên; lời gọi này không chờ app.
    unsafe { ShowWindowAsync(handle(window), SW_MINIMIZE) };
}

/// Nhờ app tự đóng; việc chưa lưu thì app vẫn hỏi. Trả về sai nếu Windows không cho, vì app chạy quyền quản trị.
pub fn close(window: Window) -> bool {
    // SAFETY: tin nhắn không mang con trỏ.
    !exists(handle(window)) || unsafe { PostMessageW(handle(window), WM_SYSCOMMAND, SC_CLOSE as usize, 0) } != 0
}
