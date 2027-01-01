//! Pin: còn bao nhiêu, có đang sạc không.
#![allow(unsafe_code)]

use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub plugged: bool,
}

/// `None` nếu máy không có pin.
pub fn read() -> Option<Battery> {
    /// Cờ của Windows: không có pin.
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut s = SYSTEM_POWER_STATUS::default();
    // SAFETY: `s` là nơi nhận.
    let ok = unsafe { GetSystemPowerStatus(&mut s) } != 0;
    (ok && s.BatteryFlag != UNKNOWN && s.BatteryFlag & NO_BATTERY == 0 && s.BatteryLifePercent <= 100)
        .then_some(Battery { percent: s.BatteryLifePercent, plugged: s.ACLineStatus == 1 })
}

/// Pin vừa tụt qua mức nào đáng báo. Cắm sạc rồi thì không báo.
pub fn warning(before: Option<Battery>, now: Battery) -> Option<u8> {
    let before = before.filter(|b| !b.plugged).map_or(101, |b| b.percent);
    [5, 10].into_iter().find(|level| !now.plugged && now.percent <= *level && before > *level)
}

impl Battery {
    /// Ký hiệu trong Segoe MDL2 Assets.
    pub fn symbol(self) -> u16 {
        let step = u16::from(self.percent.min(100)) / 10;
        match (self.plugged, step) {
            (false, 10) => 0xE83F,
            (false, n) => 0xE850 + n,
            (true, 10) => 0xEA93,
            (true, 9) => 0xE83E,
            (true, n) => 0xE85A + n,
        }
    }

    pub fn words(self) -> String {
        format!("Pin còn {}%{}", self.percent, if self.plugged { ", đang cắm sạc" } else { "" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_once_at_each_level() {
        let at = |percent, plugged| Battery { percent, plugged };
        assert_eq!(warning(Some(at(11, false)), at(10, false)), Some(10));
        assert_eq!(warning(Some(at(10, false)), at(9, false)), None);
        assert_eq!(warning(Some(at(6, false)), at(5, false)), Some(5));
        assert_eq!(warning(Some(at(4, true)), at(4, false)), Some(5));
        assert_eq!(warning(Some(at(12, false)), at(9, true)), None);
        assert_eq!(warning(None, at(50, false)), None);
    }
}
