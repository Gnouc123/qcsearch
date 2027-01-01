//! Trạng thái mạng. Chỉ hỏi Windows, không gửi gì ra mạng.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Networking::NetworkListManager::{
    INetworkListManager, INetworkListManagerEvents, INetworkListManagerEvents_Impl, NLM_CONNECTIVITY,
    NetworkListManager,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IConnectionPointContainer,
};
use windows::core::{Interface, implement};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetBestInterface, GetIfEntry2, MIB_IF_ROW2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE, NotifyIpInterfaceChange,
};
use windows_sys::Win32::NetworkManagement::WiFi::*;
use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

use crate::app::{Event, Mail};
use crate::wifi::{Wave, air};

pub const WIFI: u16 = 0xE701;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    None,
    Wired,
    /// Sóng từ 0 đến 100, và tên mạng.
    Wifi(u32, String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Network {
    pub link: Link,
    pub internet: bool,
}

impl Network {
    /// Ký hiệu trong Segoe MDL2 Assets.
    pub fn symbol(&self) -> u16 {
        match self.link {
            Link::None => 0xE774,
            Link::Wired => 0xE839,
            // Ký hiệu theo mức sóng của bộ chữ này chỉ là một mảnh, đặt cạnh loa và pin thì trông lệch.
            Link::Wifi(..) => WIFI,
        }
    }

    pub fn words(&self) -> String {
        let name = match &self.link {
            Link::None => return "Chưa nối mạng".into(),
            Link::Wired => "Mạng dây".into(),
            Link::Wifi(wave, name) => format!("{}, sóng {wave}%", if name.is_empty() { "Wi-Fi" } else { name }),
        };
        format!("{name}\n{}", if self.internet { "Có Internet" } else { "Không có Internet" })
    }
}

/// Báo cho luồng mạng biết có gì đó đổi. Hàm gọi lại của Windows không mang được `Sender` an toàn hơn cách này.
static CHANGED: OnceLock<Sender<Ask>> = OnceLock::new();

/// Việc nhờ luồng mạng làm.
pub enum Ask {
    Changed,
    /// Quét lại các mạng quanh đây.
    Look,
    /// Nối mạng đã từng nối.
    Known(Wave),
    /// Nối mạng mới. Mật khẩu chỉ đưa cho Windows; không ghi lại ở đâu khác.
    New(Wave, String),
    Leave,
}

pub fn ask(what: Ask) {
    if let Some(s) = CHANGED.get() {
        _ = s.send(what);
    }
}

fn changed() {
    ask(Ask::Changed);
}

unsafe extern "system" fn on_link(_: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
    changed();
}

#[implement(INetworkListManagerEvents)]
struct Internet;

impl INetworkListManagerEvents_Impl for Internet_Impl {
    fn ConnectivityChanged(&self, _: NLM_CONNECTIVITY) -> windows::core::Result<()> {
        changed();
        Ok(())
    }
}

/// Nơi Windows biết máy có ra được Internet không, và báo khi điều đó đổi.
fn internet() -> windows::core::Result<INetworkListManager> {
    // SAFETY: luồng này đã mở COM ở `watch`; nơi nhận tin được COM giữ sống cho tới khi chương trình tắt.
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let listen = || {
            let events: IConnectionPointContainer = manager.cast()?;
            let sink: INetworkListManagerEvents = Internet.into();
            events.FindConnectionPoint(&INetworkListManagerEvents::IID)?.Advise(&sink)
        };
        // Không nghe được thì vẫn đọc được mỗi khi đường mạng đổi.
        _ = listen();
        Ok(manager)
    }
}

unsafe extern "system" fn on_wifi(_: *mut L2_NOTIFICATION_DATA, _: *mut c_void) {
    changed();
}

pub fn start(mail: Arc<Mail>) {
    let (sender, changes) = channel();
    if CHANGED.set(sender).is_err() {
        return;
    }
    std::thread::spawn(move || watch(&mail, &changes));
}

fn watch(mail: &Mail, changes: &Receiver<Ask>) {
    let (mut wifi, mut version, mut link): (HANDLE, u32, HANDLE) = (null_mut(), 0, null_mut());
    // SAFETY: các biến là nơi nhận; hai hàm gọi lại đúng kiểu và sống suốt chương trình.
    unsafe {
        if WlanOpenHandle(2, null(), &mut version, &mut wifi) == 0 {
            let sources = WLAN_NOTIFICATION_SOURCE_ACM | WLAN_NOTIFICATION_SOURCE_MSM;
            WlanRegisterNotification(wifi, sources, 1, Some(on_wifi), null(), null(), null_mut());
        } else {
            wifi = null_mut();
        }
        NotifyIpInterfaceChange(AF_UNSPEC, Some(on_link), null(), 0, &mut link);
        _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let internet = internet().ok();
    let mut last = None;
    let mut waves = false;
    // Mạng mới đang thử nối, và lúc thôi chờ.
    let mut trying: Option<(Wave, Instant)> = None;
    loop {
        let now = read(wifi, internet.as_ref());
        if last.as_ref() != Some(&now) {
            mail.post(Event::Network(now.clone()));
            last = Some(now.clone());
        }
        if waves {
            mail.post(Event::Waves(air::list(wifi)));
        }
        if let Some((wave, until)) = &trying {
            let joined = matches!(&now.link, Link::Wifi(_, name) if *name == wave.name());
            if joined || Instant::now() >= *until {
                if !joined {
                    // Giữ mật khẩu sai thì Windows sẽ thử mãi với nó.
                    air::forget(wifi, wave);
                    mail.post(Event::Say("Chưa nối được Wi-Fi".into(), "Sai mật khẩu hoặc sóng yếu.".into()));
                }
                trying = None;
            }
        }
        let mut next = match &trying {
            None => changes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some((_, until)) => changes.recv_timeout(until.saturating_duration_since(Instant::now())),
        };
        // Một lần nối mạng sinh ra cả loạt tin; chờ lặng rồi hỏi một lần.
        loop {
            match next {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Ask::Changed) => {}
                Ok(Ask::Look) => {
                    waves = true;
                    air::scan(wifi);
                }
                Ok(Ask::Known(w)) => _ = air::join(wifi, &w),
                Ok(Ask::New(w, password)) => {
                    if air::save(wifi, &w, &password) && air::join(wifi, &w) {
                        trying = Some((w, Instant::now() + Duration::from_secs(20)));
                    } else {
                        mail.post(Event::Say("Chưa nối được Wi-Fi".into(), "Windows không nhận mạng này.".into()));
                    }
                }
                Ok(Ask::Leave) => air::leave(wifi),
            }
            next = changes.recv_timeout(Duration::from_millis(300));
        }
    }
}

fn read(wifi: HANDLE, internet: Option<&INetworkListManager>) -> Network {
    let mut row = MIB_IF_ROW2::default();
    /// Địa chỉ chỉ dùng để tra bảng đường đi trong máy, không gửi gì tới đó.
    const ANYWHERE: u32 = u32::from_le_bytes([8, 8, 8, 8]);
    const WIFI: u32 = 71;
    // SAFETY: các biến là nơi nhận.
    unsafe {
        let online = internet.is_some_and(|m| m.IsConnectedToInternet().is_ok_and(|b| b.as_bool()));
        let found = GetBestInterface(ANYWHERE, &mut row.InterfaceIndex) == 0 && GetIfEntry2(&mut row) == 0;
        let name = connected(wifi);
        let link = match (found, name) {
            (true, name) if row.Type == WIFI => name.map_or(Link::Wifi(100, String::new()), |(q, n)| Link::Wifi(q, n)),
            (true, _) => Link::Wired,
            // Đã vào Wi-Fi nhưng chưa có đường ra ngoài.
            (false, Some((quality, name))) => Link::Wifi(quality, name),
            (false, None) => Link::None,
        };
        Network { internet: online && link != Link::None, link }
    }
}

/// Mạng Wi-Fi đang nối.
fn connected(wifi: HANDLE) -> Option<(u32, String)> {
    if wifi.is_null() {
        return None;
    }
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
    let mut found = None;
    // SAFETY: mọi vùng nhớ do Windows cấp được kiểm tra trước khi đọc và trả lại đúng một lần.
    unsafe {
        if WlanEnumInterfaces(wifi, null(), &mut list) != 0 || list.is_null() {
            return None;
        }
        let count = (*list).dwNumberOfItems as usize;
        let first = (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
        for i in 0..count {
            let one = &*first.add(i);
            if one.isState != wlan_interface_state_connected {
                continue;
            }
            let (mut size, mut data) = (0, null_mut());
            let what = wlan_intf_opcode_current_connection;
            if WlanQueryInterface(wifi, &one.InterfaceGuid, what, null(), &mut size, &mut data, null_mut()) != 0 {
                continue;
            }
            if size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                let a = (*data.cast::<WLAN_CONNECTION_ATTRIBUTES>()).wlanAssociationAttributes;
                let name = &a.dot11Ssid.ucSSID[..(a.dot11Ssid.uSSIDLength as usize).min(32)];
                found = Some((a.wlanSignalQuality, String::from_utf8_lossy(name).into_owned()));
            }
            WlanFreeMemory(data);
        }
        WlanFreeMemory(list.cast());
    }
    found
}
