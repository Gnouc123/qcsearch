//! Loa: mức âm lượng, tắt tiếng, đổi thiết bị. Chạy trên luồng riêng, chỉ làm khi có lệnh hoặc Windows báo đổi.
#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eCommunications,
    eConsole, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::{BSTR, GUID, HRESULT, IUnknown, Interface, PCWSTR, implement, interface};

use crate::app::{Event, Mail};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sound {
    pub percent: u32,
    pub muted: bool,
    /// Mã và tên của mọi nơi phát đang dùng được.
    pub devices: Vec<(String, String)>,
    /// Mã của nơi đang phát.
    pub current: String,
}

impl Sound {
    /// Ký hiệu trong Segoe MDL2 Assets.
    pub fn symbol(&self) -> u16 {
        match self.percent {
            _ if self.muted => 0xE74F,
            0 => 0xE992,
            1..=33 => 0xE993,
            34..=66 => 0xE994,
            _ => 0xE995,
        }
    }

    pub fn device(&self) -> &str {
        self.devices.iter().find(|(id, _)| *id == self.current).map_or("Loa", |(_, name)| name)
    }
}

pub enum Order {
    Set(u32),
    Mute(bool),
    /// Phát ra thiết bị có mã này.
    Use(String),
    /// Mức vừa đổi, do ta hay do chương trình khác.
    Changed,
    /// Thiết bị vừa được cắm, rút hoặc chọn.
    Devices,
}

#[implement(IAudioEndpointVolumeCallback)]
struct Listener(Sender<Order>);

impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        _ = self.0.send(Order::Changed);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct Devices(Sender<Order>);

impl Devices_Impl {
    fn tell(&self) -> windows::core::Result<()> {
        _ = self.0.send(Order::Devices);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Devices_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.tell()
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.tell()
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.tell()
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        self.tell()
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Đổi nơi phát mặc định. Microsoft không có tài liệu cho giao diện này, nhưng nó không đổi từ Windows 7; bảng âm
/// thanh của Windows cũng dùng nó. Chỉ gọi hàm thứ 11, các hàm trước chỉ khai để giữ chỗ.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn skip1(&self) -> HRESULT;
    fn skip2(&self) -> HRESULT;
    fn skip3(&self) -> HRESULT;
    fn skip4(&self) -> HRESULT;
    fn skip5(&self) -> HRESULT;
    fn skip6(&self) -> HRESULT;
    fn skip7(&self) -> HRESULT;
    fn skip8(&self) -> HRESULT;
    fn skip9(&self) -> HRESULT;
    fn skip10(&self) -> HRESULT;
    fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn start(mail: Arc<Mail>) -> Sender<Order> {
    let (sender, orders) = channel();
    let own = sender.clone();
    std::thread::spawn(move || {
        // SAFETY: luồng này sống đến khi chương trình tắt nên không cần trả lại.
        _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if serve(&mail, &own, &orders).is_err() {
            // Máy không có phần âm thanh: thanh chạy tiếp, chỉ thiếu biểu tượng loa.
            mail.post(Event::Sound(None));
        }
    });
    sender
}

fn id_of(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: chuỗi do Windows cấp, được trả lại đúng một lần.
    unsafe {
        let id = device.GetId()?;
        let text = String::from_utf16_lossy(id.as_wide());
        CoTaskMemFree(Some(id.as_ptr().cast()));
        Ok(text)
    }
}

fn name_of(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: khóa là hằng của Windows; giá trị tự trả lại.
    let value = unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(String::from_utf16_lossy(&BSTR::try_from(&value)?))
}

/// Nơi đang phát, kèm phần đăng ký nghe mức âm lượng.
struct Output {
    id: String,
    volume: IAudioEndpointVolume,
    listener: IAudioEndpointVolumeCallback,
}

impl Output {
    fn open(all: &IMMDeviceEnumerator, tell: &Sender<Order>) -> windows::core::Result<Self> {
        // SAFETY: các đối tượng do Windows trả về và tự trả lại.
        unsafe {
            let device = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let listener: IAudioEndpointVolumeCallback = Listener(tell.clone()).into();
            volume.RegisterControlChangeNotify(&listener)?;
            Ok(Self { id: id_of(&device)?, volume, listener })
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: đi cặp với lần đăng ký trong `open`.
        _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.listener) };
    }
}

fn names(all: &IMMDeviceEnumerator) -> Vec<(String, String)> {
    // SAFETY: như trên.
    let list = unsafe { all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) };
    let Ok(list) = list else { return Vec::new() };
    // SAFETY: như trên; số thứ tự nằm trong khoảng vừa hỏi.
    let count = unsafe { list.GetCount() }.unwrap_or(0);
    let device = |i| {
        // SAFETY: như trên.
        let d = unsafe { list.Item(i) }.ok()?;
        Some((id_of(&d).ok()?, name_of(&d).ok()?))
    };
    (0..count).filter_map(device).collect()
}

fn serve(mail: &Mail, tell: &Sender<Order>, orders: &Receiver<Order>) -> windows::core::Result<()> {
    // SAFETY: lớp và giao diện là hằng của Windows.
    let all: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let watcher: IMMNotificationClient = Devices(tell.clone()).into();
    // SAFETY: `watcher` sống suốt vòng lặp ở dưới.
    unsafe { all.RegisterEndpointNotificationCallback(&watcher)? };
    let mut output = Output::open(&all, tell).ok();
    let mut devices = names(&all);
    let mut last = None;
    loop {
        let now = output.as_ref().and_then(|o| {
            // SAFETY: đối tượng còn sống.
            let (level, muted) = unsafe { (o.volume.GetMasterVolumeLevelScalar().ok()?, o.volume.GetMute().ok()?) };
            Some(Sound {
                percent: (level * 100.0).round() as u32,
                muted: muted.as_bool(),
                devices: devices.clone(),
                current: o.id.clone(),
            })
        });
        if last.as_ref() != Some(&now) {
            mail.post(Event::Sound(now.clone()));
            last = Some(now);
        }
        // Kéo thanh âm lượng gửi tới cả chục lệnh một lúc; làm hết rồi mới báo lại một lần.
        let Ok(first) = orders.recv() else { return Ok(()) };
        let mut reopen = false;
        for order in std::iter::once(first).chain(orders.try_iter()) {
            match (order, &output) {
                // SAFETY: đối tượng còn sống; không có ai cần biết việc này do ai làm nên để trống mã.
                (Order::Set(n), Some(o)) => unsafe {
                    _ = o.volume.SetMasterVolumeLevelScalar(n.min(100) as f32 / 100.0, std::ptr::null());
                },
                // SAFETY: như trên.
                (Order::Mute(on), Some(o)) => unsafe { _ = o.volume.SetMute(on, std::ptr::null()) },
                (Order::Use(id), _) => {
                    choose(&id);
                    reopen = true;
                }
                (Order::Devices, _) => reopen = true,
                _ => {}
            }
        }
        if reopen {
            output = Output::open(&all, tell).ok();
            devices = names(&all);
        }
    }
}

fn choose(id: &str) {
    let id: Vec<u16> = id.encode_utf16().chain([0]).collect();
    // SAFETY: chuỗi kết thúc bằng 0 và sống hết các lời gọi; bảng hàm khai đúng thứ tự.
    unsafe {
        let Ok(unknown) = CoCreateInstance::<_, IUnknown>(&POLICY, None, CLSCTX_ALL) else { return };
        let Ok(policy) = unknown.cast::<IPolicyConfig>() else { return };
        for role in [eConsole, eMultimedia, eCommunications] {
            _ = policy.set_default(PCWSTR(id.as_ptr()), role);
        }
    }
}
