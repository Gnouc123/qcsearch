//! Mức hiệu năng của máy, để chọn ngay từ biểu tượng pin.
#![allow(unsafe_code)]

use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use qc_look::window::wide;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Power::{
    ACCESS_SCHEME, PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
};
use windows_sys::core::GUID;

/// Gói nguồn "Balanced" của Windows. Ba mức hiệu năng chỉ có tác dụng trên gói này.
const BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;
const SAVE: u128 = 0x961cc777_2547_4f9d_8174_7d86181b8a7a;
const MIDDLE: u128 = 0;
const BEST: u128 = 0xded574b5_45a0_4f42_8737_46345c09c238;

#[derive(Debug, Clone, Default)]
pub struct Modes {
    /// Tên và mã của từng mức.
    pub list: Vec<(String, u128)>,
    pub current: Option<usize>,
    /// Đây là các gói nguồn, không phải ba mức của gói Balanced.
    plans: bool,
}

type Set = unsafe extern "system" fn(GUID) -> u32;
type Get = unsafe extern "system" fn(*mut GUID) -> u32;

/// Hai hàm đổi mức hiệu năng của thanh kéo trong Windows. Microsoft không có tài liệu, chỉ ghi mã của các mức;
/// không có chúng thì dùng các gói nguồn.
fn slider() -> Option<(Set, Get)> {
    static FOUND: OnceLock<Option<(Set, Get)>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: tên kết thúc bằng 0; kiểu hàm đúng như các công cụ khác đang dùng từ Windows 10 1709.
        unsafe {
            let library = LoadLibraryExW(wide("powrprof.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let set = GetProcAddress(library, c"PowerSetActiveOverlayScheme".as_ptr().cast())?;
            let get = GetProcAddress(library, c"PowerGetActualOverlayScheme".as_ptr().cast())?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Set>(set),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Get>(get),
            ))
        }
    })
}

fn number(id: &GUID) -> u128 {
    let tail = u128::from(u64::from_be_bytes(id.data4));
    u128::from(id.data1) << 96 | u128::from(id.data2) << 80 | u128::from(id.data3) << 64 | tail
}

fn active_plan() -> Option<u128> {
    let mut plan = null_mut();
    // SAFETY: `plan` nhận vùng nhớ do Windows cấp, được trả lại đúng một lần.
    unsafe {
        if PowerGetActiveScheme(null_mut(), &mut plan) != 0 || plan.is_null() {
            return None;
        }
        let id = number(&plan.read());
        LocalFree(plan.cast());
        Some(id)
    }
}

fn plan_name(id: &GUID) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = size_of_val(&buf) as u32;
    // SAFETY: `len` là độ dài của bộ đệm tính bằng byte.
    let code = unsafe { PowerReadFriendlyName(null_mut(), id, null(), null(), buf.as_mut_ptr().cast(), &mut len) };
    let end = buf.iter().position(|u| *u == 0)?;
    (code == 0 && end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
}

fn plans() -> Vec<(String, u128)> {
    let mut out = Vec::new();
    for i in 0..32 {
        let mut id = GUID::from_u128(0);
        let mut len = size_of::<GUID>() as u32;
        let to = (&raw mut id).cast();
        // SAFETY: nơi nhận dài đúng như đã báo.
        if unsafe { PowerEnumerate(null_mut(), null(), null(), ACCESS_SCHEME, i, to, &mut len) } != 0 {
            break;
        }
        out.push((plan_name(&id).unwrap_or_else(|| format!("Gói {}", i + 1)), number(&id)));
    }
    out
}

impl Modes {
    pub fn read() -> Self {
        let plan = active_plan();
        if let Some((_, get)) = slider().filter(|_| plan == Some(BALANCED)) {
            let mut now = GUID::from_u128(0);
            // SAFETY: `now` là nơi nhận.
            if unsafe { get(&mut now) } == 0 {
                let list = [("Tiết kiệm pin", SAVE), ("Cân bằng", MIDDLE), ("Hiệu năng cao nhất", BEST)];
                let list: Vec<_> = list.into_iter().map(|(n, id)| (n.to_owned(), id)).collect();
                // Hãng máy có thể đặt mã riêng cho mức giữa.
                let current = list.iter().position(|(_, id)| *id == number(&now)).unwrap_or(1);
                return Self { list, current: Some(current), plans: false };
            }
        }
        let list = plans();
        let current = list.iter().position(|(_, id)| Some(*id) == plan);
        Self { list, current, plans: true }
    }

    /// Chọn mức thứ `i`. Trả về sai nếu Windows không cho.
    pub fn choose(&self, i: usize) -> bool {
        let Some((_, id)) = self.list.get(i) else { return false };
        let id = GUID::from_u128(*id);
        // SAFETY: `id` sống hết lời gọi; hàm đã được kiểm tra là có.
        unsafe {
            if self.plans {
                PowerSetActiveScheme(null_mut(), &id) == 0
            } else {
                slider().is_some_and(|(set, _)| set(id) == 0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_match_the_ids_of_windows() {
        for n in [BALANCED, SAVE, MIDDLE, BEST] {
            assert_eq!(number(&GUID::from_u128(n)), n);
        }
    }
}
