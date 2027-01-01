//! Đọc các ứng dụng đang ghim trên taskbar Windows, một lần, để đưa sang thanh. Không đổi gì của Windows.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use qc_look::window::wide;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{BSTR, HSTRING, Interface};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};

use crate::pins::{Old, Pin, from_taskbar};
use crate::windows::{apps_folder, shown_name};

/// Danh sách ghim mà Windows lưu, để biết thứ tự.
fn band() -> Vec<u8> {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband";
    const MOST: u32 = 1 << 20;
    let (key, name) = (wide(KEY), wide("Favorites"));
    let mut len = 0;
    // SAFETY: các tên kết thúc bằng 0; lần đầu chỉ hỏi độ dài, lần sau bộ đệm dài đúng như vậy.
    unsafe {
        let mut ask = |to| {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, null_mut(), to, &mut len)
        };
        if ask(null_mut()) != 0 {
            return Vec::new();
        }
        let mut out = vec![0u8; len.min(MOST) as usize];
        len = out.len() as u32;
        let mut ask = |to| {
            RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, null_mut(), to, &mut len)
        };
        if ask(out.as_mut_ptr().cast()) == 0 { out } else { Vec::new() }
    }
}

/// Lối tắt này mở chương trình nào. Trả về file chương trình và tên gộp nút.
fn target(file: &Path) -> Option<(String, String)> {
    let mut path = [0u16; 1024];
    // SAFETY: COM đã sẵn sàng trên luồng này; bộ đệm truyền kèm độ dài của nó; khóa là hằng của Windows.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(file.as_os_str()), STGM_READ).ok()?;
        _ = link.GetPath(&mut path, null_mut(), 0);
        let id = link.cast::<IPropertyStore>().and_then(|s| s.GetValue(&PKEY_AppUserModel_ID));
        let id = id.ok().and_then(|v| BSTR::try_from(&v).ok()).map(|s| String::from_utf16_lossy(&s));
        let end = path.iter().position(|u| *u == 0)?;
        Some((String::from_utf16_lossy(&path[..end]), id.unwrap_or_default()))
    }
}

/// Lối tắt được chép vào `keep`, để bỏ ghim ở taskbar cũ không làm hỏng nút của ta.
fn from_link(folder: &Path, keep: &Path, name: &str) -> Option<Pin> {
    let (mut program, id) = target(&folder.join(name))?;
    if program.is_empty() && id == "Microsoft.Windows.Explorer" {
        // Lối tắt của File Explorer không ghi file nào.
        program = PathBuf::from(std::env::var_os("SystemRoot")?).join("explorer.exe").to_string_lossy().into();
    }
    // Ứng dụng đã gỡ thì bỏ qua.
    if !program.is_empty() && !Path::new(&program).exists() || program.is_empty() && id.is_empty() {
        return None;
    }
    let copy = keep.join(name);
    std::fs::create_dir_all(keep).ok()?;
    std::fs::copy(folder.join(name), &copy).ok()?;
    let name = Path::new(name).file_stem()?.to_string_lossy().into_owned();
    Some(Pin { program, id, open: copy.to_string_lossy().into(), name })
}

/// Cần COM đã sẵn sàng. `keep` là chỗ giữ bản chép của các lối tắt.
pub fn read(keep: &Path) -> Vec<Pin> {
    const FOLDER: &str = r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";
    let Some(folder) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(FOLDER)) else { return Vec::new() };
    let links: Vec<String> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .filter_map(|f| f.ok()?.file_name().into_string().ok())
        .filter(|n| n.to_lowercase().ends_with(".lnk"))
        .collect();
    let pin = |old| match old {
        Old::Link(name) => from_link(&folder, keep, &name),
        Old::Store(id) => {
            // Ứng dụng đã gỡ thì không có tên.
            let open = apps_folder(&id);
            Some(Pin { name: shown_name(&open)?, program: String::new(), id, open })
        }
    };
    from_taskbar(&links, &band()).into_iter().filter_map(pin).collect()
}
