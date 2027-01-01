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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Một trong ba mức của gói Balanced.
    Level(u128),
    /// Một gói nguồn.
    Plan(u128),
}

#[derive(Debug, Clone, Default)]
pub struct Modes {
    /// Tên và cách chọn từng mức.
    list: Vec<(String, Kind)>,
    pub current: Option<usize>,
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

/// Xếp các mức để chọn. `level` là mức đang dùng của gói Balanced, trống nếu Windows không có ba mức đó.
///
/// Danh sách không phụ thuộc gói đang dùng, nên từ mức nào cũng quay lại được mức khác.
fn arrange(plans: Vec<(String, u128)>, plan: Option<u128>, level: Option<u128>) -> Modes {
    let has_levels = level.is_some() && plans.iter().any(|(_, id)| *id == BALANCED);
    let mut list = Vec::new();
    if has_levels {
        let levels = [("Tiết kiệm pin", SAVE), ("Cân bằng", MIDDLE), ("Hiệu năng cao nhất", BEST)];
        list.extend(levels.map(|(name, id)| (name.to_owned(), Kind::Level(id))));
    }
    let rest = plans.into_iter().filter(|(_, id)| !has_levels || *id != BALANCED);
    list.extend(rest.map(|(name, id)| (name, Kind::Plan(id))));
    let find = |kind| list.iter().position(|(_, k)| *k == kind);
    let current = match (plan, level) {
        // Hãng máy có thể đặt mã riêng cho mức giữa.
        (Some(BALANCED), Some(level)) if has_levels => find(Kind::Level(level)).or(Some(1)),
        (Some(plan), _) => find(Kind::Plan(plan)),
        _ => None,
    };
    Modes { list, current }
}

impl Modes {
    pub fn read() -> Self {
        let level = slider().and_then(|(_, get)| {
            let mut now = GUID::from_u128(0);
            // SAFETY: `now` là nơi nhận.
            (unsafe { get(&mut now) } == 0).then(|| number(&now))
        });
        arrange(plans(), active_plan(), level)
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    pub fn name(&self, i: usize) -> &str {
        self.list.get(i).map_or("", |(name, _)| name)
    }

    /// Chọn mức thứ `i`. Trả về sai nếu Windows không cho.
    pub fn choose(&self, i: usize) -> bool {
        // SAFETY: mã sống hết lời gọi.
        let set_plan = |id| unsafe { PowerSetActiveScheme(null_mut(), &GUID::from_u128(id)) == 0 };
        match self.list.get(i) {
            Some((_, Kind::Plan(id))) => set_plan(*id),
            Some((_, Kind::Level(id))) => {
                // SAFETY: hàm đã được kiểm tra là có.
                let set = |(set, _): (Set, Get)| unsafe { set(GUID::from_u128(*id)) == 0 };
                // Ba mức chỉ có tác dụng trên gói Balanced.
                (active_plan() == Some(BALANCED) || set_plan(BALANCED)) && slider().is_some_and(set)
            }
            None => false,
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

    #[test]
    fn every_choice_stays_in_the_list() {
        const OTHER: u128 = 7;
        let plans = || vec![("Balanced".to_owned(), BALANCED), ("Ultimate".to_owned(), OTHER)];
        let names = |m: &Modes| (0..m.count()).map(|i| m.name(i).to_owned()).collect::<Vec<_>>();
        let on_other = arrange(plans(), Some(OTHER), Some(MIDDLE));
        let on_balanced = arrange(plans(), Some(BALANCED), Some(BEST));
        assert_eq!(names(&on_other), ["Tiết kiệm pin", "Cân bằng", "Hiệu năng cao nhất", "Ultimate"]);
        assert_eq!(names(&on_other), names(&on_balanced));
        assert_eq!((on_other.current, on_balanced.current), (Some(3), Some(2)));
        assert_eq!(arrange(plans(), Some(BALANCED), Some(99)).current, Some(1));
    }

    #[test]
    fn without_the_levels_only_plans_are_shown() {
        let plans = || vec![("Balanced".to_owned(), BALANCED), ("Saver".to_owned(), 7)];
        assert_eq!(arrange(plans(), Some(BALANCED), None).current, Some(0));
        let no_balanced = arrange(vec![("Saver".to_owned(), 7)], Some(7), Some(MIDDLE));
        assert_eq!((no_balanced.count(), no_balanced.current), (1, Some(0)));
        assert_eq!(arrange(Vec::new(), None, None).count(), 0);
    }
}
