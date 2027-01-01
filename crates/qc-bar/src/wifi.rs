//! Các mạng Wi-Fi quanh đây và cách nối vào một mạng mới. Dùng khi không có bảng Wi-Fi của Explorer.

/// Cách bảo vệ của mạng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    Open,
    Wpa,
    Wpa2,
    Wpa3,
    /// Mạng công ty hoặc kiểu cũ không an toàn: không tự nối được.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wave {
    /// Tên mạng đúng như nó phát ra; không phải lúc nào cũng là chữ.
    pub ssid: Vec<u8>,
    /// Tên Windows đã lưu, trống nếu chưa từng nối.
    pub profile: String,
    /// Sóng từ 0 đến 100.
    pub quality: u32,
    pub lock: Lock,
    pub joined: bool,
}

impl Wave {
    pub fn name(&self) -> String {
        String::from_utf8_lossy(&self.ssid).into_owned()
    }

    fn profile(&self) -> String {
        if self.profile.is_empty() { self.name() } else { self.profile.clone() }
    }
}

/// Mạng đang nối đứng đầu, rồi theo sóng. Một mạng phát từ nhiều chỗ chỉ hiện một lần; mạng giấu tên thì bỏ.
pub fn sorted(mut list: Vec<Wave>) -> Vec<Wave> {
    list.retain(|w| !w.ssid.is_empty());
    list.sort_by_key(|w| (!w.joined, w.profile.is_empty(), std::cmp::Reverse(w.quality)));
    let mut out: Vec<Wave> = Vec::new();
    for w in list {
        if out.iter().all(|o| o.ssid != w.ssid) {
            out.push(w);
        }
    }
    out
}

/// Mật khẩu có đúng dạng không: 8 đến 63 ký tự, hoặc đúng 64 chữ số hệ 16.
pub fn is_password(p: &str) -> bool {
    let plain = (8..=63).contains(&p.len()) && p.bytes().all(|b| (32..127).contains(&b));
    plain || p.len() == 64 && p.bytes().all(|b| b.is_ascii_hexdigit())
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML không cho các ký tự điều khiển.
            c if c < ' ' => out.push('?'),
            c => out.push(c),
        }
    }
    out
}

/// Bản khai mạng theo định dạng của Windows. `None` nếu không tự nối được kiểu mạng này.
pub fn profile(wave: &Wave, password: &str) -> Option<String> {
    let (auth, cipher) = match wave.lock {
        Lock::Open => ("open", "none"),
        Lock::Wpa => ("WPAPSK", "TKIP"),
        Lock::Wpa2 => ("WPA2PSK", "AES"),
        Lock::Wpa3 => ("WPA3SAE", "AES"),
        Lock::Other => return None,
    };
    let key = if wave.lock == Lock::Open {
        String::new()
    } else if is_password(password) {
        let kind = if password.len() == 64 { "networkKey" } else { "passPhrase" };
        let password = escape(password);
        format!(
            "<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{password}</keyMaterial></sharedKey>"
        )
    } else {
        return None;
    };
    let hex: String = wave.ssid.iter().map(|b| format!("{b:02X}")).collect();
    let name = escape(&wave.name());
    Some(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\
         <name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig>\
         <connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>\
         <authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption>\
         <useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
    ))
}

#[cfg(windows)]
pub mod air {
    //! Lời gọi tới dịch vụ Wi-Fi của Windows.
    #![allow(unsafe_code)]
    #![allow(clippy::not_unsafe_ptr_arg_deref)]

    use std::ptr::{null, null_mut};

    use qc_look::window::wide;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::WiFi::*;
    use windows_sys::core::GUID;

    use super::{Lock, Wave, sorted};

    /// Các card Wi-Fi.
    fn cards(wifi: HANDLE) -> Vec<GUID> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        // SAFETY: danh sách do Windows cấp, có đúng số phần tử nó khai, được trả lại đúng một lần.
        unsafe {
            if wifi.is_null() || WlanEnumInterfaces(wifi, null(), &mut list) != 0 || list.is_null() {
                return Vec::new();
            }
            let first = (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
            let out = (0..(*list).dwNumberOfItems as usize).map(|i| (*first.add(i)).InterfaceGuid).collect();
            WlanFreeMemory(list.cast());
            out
        }
    }

    pub fn scan(wifi: HANDLE) {
        for card in cards(wifi) {
            // SAFETY: handle và mã card còn hợp lệ. Xong thì Windows báo qua hàm gọi lại.
            unsafe { WlanScan(wifi, &card, null(), null(), null()) };
        }
    }

    pub fn list(wifi: HANDLE) -> Vec<Wave> {
        const CONNECTED: u32 = 1;
        let mut out = Vec::new();
        for card in cards(wifi) {
            let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
            // SAFETY: như trong `cards`.
            unsafe {
                if WlanGetAvailableNetworkList(wifi, &card, 0, null(), &mut list) != 0 || list.is_null() {
                    continue;
                }
                let first = (&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
                for i in 0..(*list).dwNumberOfItems as usize {
                    let n = &*first.add(i);
                    let end = n.strProfileName.iter().position(|u| *u == 0).unwrap_or(0);
                    let lock = match n.dot11DefaultAuthAlgorithm {
                        _ if n.bSecurityEnabled == 0 => Lock::Open,
                        DOT11_AUTH_ALGO_WPA_PSK => Lock::Wpa,
                        DOT11_AUTH_ALGO_RSNA_PSK => Lock::Wpa2,
                        DOT11_AUTH_ALGO_WPA3_SAE => Lock::Wpa3,
                        _ => Lock::Other,
                    };
                    out.push(Wave {
                        ssid: n.dot11Ssid.ucSSID[..(n.dot11Ssid.uSSIDLength as usize).min(32)].to_vec(),
                        profile: String::from_utf16_lossy(&n.strProfileName[..end]),
                        quality: n.wlanSignalQuality,
                        lock,
                        joined: n.dwFlags & CONNECTED != 0,
                    });
                }
                WlanFreeMemory(list.cast());
            }
        }
        sorted(out)
    }

    pub fn join(wifi: HANDLE, wave: &Wave) -> bool {
        let name = wide(&wave.profile());
        let how = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: name.as_ptr(),
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        // SAFETY: `how` và tên sống hết lời gọi.
        cards(wifi).iter().any(|card| unsafe { WlanConnect(wifi, card, &how, null()) } == 0)
    }

    /// Lưu mạng mới cho riêng tài khoản này.
    pub fn save(wifi: HANDLE, wave: &Wave, password: &str) -> bool {
        let Some(mut text) = super::profile(wave, password).map(|t| wide(&t)) else { return false };
        let mut why = 0;
        let me = WLAN_PROFILE_USER;
        // SAFETY: chuỗi kết thúc bằng 0 và sống hết lời gọi; `why` là nơi nhận.
        let save = |c: &GUID| unsafe { WlanSetProfile(wifi, c, me, text.as_ptr(), null(), 1, null(), &mut why) } == 0;
        let good = cards(wifi).iter().any(save);
        // Không để mật khẩu nằm lại trong bộ nhớ.
        text.fill(0);
        std::hint::black_box(&text);
        good
    }

    pub fn forget(wifi: HANDLE, wave: &Wave) {
        for card in cards(wifi) {
            // SAFETY: như trên.
            unsafe { WlanDeleteProfile(wifi, &card, wide(&wave.name()).as_ptr(), null()) };
        }
    }

    pub fn leave(wifi: HANDLE) {
        for card in cards(wifi) {
            // SAFETY: như trên.
            unsafe { WlanDisconnect(wifi, &card, null()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(name: &str, profile: &str, quality: u32, joined: bool) -> Wave {
        Wave { ssid: name.into(), profile: profile.into(), quality, lock: Lock::Wpa2, joined }
    }

    #[test]
    fn joined_then_known_then_strongest_and_no_repeats() {
        let all = vec![
            wave("yeu", "", 20, false),
            wave("manh", "", 90, false),
            wave("", "", 99, false),
            wave("nha", "nha", 50, true),
            wave("nha", "", 80, false),
            wave("quen", "quen", 30, false),
        ];
        let names: Vec<_> = sorted(all).iter().map(Wave::name).collect();
        assert_eq!(names, ["nha", "quen", "manh", "yeu"]);
    }

    #[test]
    fn names_and_passwords_cannot_break_out_of_the_profile() {
        let w = wave("<a>&\"'", "", 50, false);
        let text = profile(&w, "p<&>'\"xx</keyMaterial>").unwrap();
        assert!(text.contains("<name>&lt;a&gt;&amp;&quot;&apos;</name>"));
        assert!(text.contains("<hex>3C613E262227</hex>"));
        assert!(text.contains("<keyMaterial>p&lt;&amp;&gt;&apos;&quot;xx&lt;/keyMaterial&gt;</keyMaterial>"));
        assert_eq!(text.matches("</keyMaterial>").count(), 1);
    }

    #[test]
    fn only_usable_passwords_are_accepted() {
        assert!(!is_password("1234567"));
        assert!(is_password("12345678"));
        assert!(is_password(&"a".repeat(64)));
        assert!(!is_password(&"z".repeat(64)));
        assert!(!is_password("mật khẩu dài"));
        let company = Wave { lock: Lock::Other, ..wave("cty", "", 50, false) };
        assert_eq!(profile(&company, "12345678"), None);
    }
}
