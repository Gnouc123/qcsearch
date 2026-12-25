//! Nhận dạng trước chữ trong ảnh và PDF quét lúc máy rảnh, để khi tìm thì có ngay.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use qc_core::engine::{CancelToken, Ticket};
use qc_core::protocol::{Answer, Ask, Request};
use qc_service::pipe::Client;
use windows_sys::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};

use super::pdf::Quiet;
use super::pdf_helper::{Pdfs, Reader};
use super::recognise::{Helper, Pace, Partial, Stop};
use super::scan::{native_path, read_picture, unread_picture};
use super::texts::Texts;
use crate::start_menu::{Watch, wait};

/// Không đụng chuột và bàn phím chừng này thì coi là máy rảnh.
const REST: Duration = Duration::from_secs(60);
/// Nhịp hỏi máy đã rảnh chưa. Chỉ hỏi khi còn ảnh chưa đọc.
const PACE: Duration = Duration::from_secs(10);
/// Chờ sau khi có file mới, để file chép xong và gom nhiều thay đổi vào một lượt.
const SETTLE: Duration = Duration::from_secs(30);
/// Hỏi lại dịch vụ khi nó chưa chạy hoặc đang quét ổ.
const RETRY: Duration = Duration::from_secs(120);

pub struct Background {
    pipe: String,
    folders: Vec<String>,
    program: PathBuf,
    pdfs: Arc<Pdfs>,
    texts: Arc<Texts>,
    /// Máy có đang rảnh không.
    idle: fn() -> bool,
    /// Bắt đầu lượt mới là bảo luồng cũ thôi.
    rounds: CancelToken,
}

impl Background {
    pub fn new(
        pipe: String,
        folders: Vec<String>,
        program: PathBuf,
        pdfs: Arc<Pdfs>,
        texts: Arc<Texts>,
        idle: fn() -> bool,
    ) -> Self {
        Self { pipe, folders, program, pdfs, texts, idle, rounds: CancelToken::default() }
    }

    pub fn start(&self) {
        self.texts.resume();
        let worker = Worker {
            pipe: self.pipe.clone(),
            folders: self.folders.clone(),
            texts: Arc::clone(&self.texts),
            reader: self.pdfs.reader(Pace::Idle),
            helper: Helper::new(self.program.clone(), Pace::Idle),
            idle: self.idle,
            ticket: self.rounds.begin(),
        };
        if self.program.exists() {
            std::thread::spawn(move || worker.run());
        }
    }

    pub fn stop(&self) {
        self.rounds.begin();
    }

    /// Dừng và xóa mọi chữ đã nhận dạng.
    pub fn forget(&self) {
        self.stop();
        // Không xóa được thì lần sau bật lại vẫn dùng tiếp, không hại gì.
        _ = self.texts.forget();
    }
}

struct Worker {
    pipe: String,
    folders: Vec<String>,
    texts: Arc<Texts>,
    reader: Reader,
    helper: Helper,
    idle: fn() -> bool,
    ticket: Ticket,
}

impl Worker {
    fn run(mut self) {
        let _quiet = Quiet::start();
        let names = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let watches: Vec<_> = self.folders.iter().filter_map(|f| Watch::new(Path::new(f), true, names)).collect();
        let mut first = true;
        loop {
            // Không vội lúc mới đăng nhập, khi máy còn đang mở nhiều thứ.
            if !self.rest_until_idle() {
                return;
            }
            let Some(files) = self.list() else {
                std::thread::sleep(RETRY);
                continue;
            };
            if std::mem::take(&mut first) {
                // Chữ của file đã xóa không được nằm lại trên máy.
                let exists = |path: &[u8]| native_path(path).try_exists().unwrap_or(true);
                _ = self.texts.tidy(exists);
            }
            for path in files {
                match self.read(&path) {
                    Ok(()) => {}
                    Err(Stop::Asked | Stop::Unavailable) => return,
                }
            }
            self.helper.rest();
            self.reader.rest();
            if !wait(&watches) || self.ticket.is_cancelled() {
                return;
            }
            std::thread::sleep(SETTLE);
        }
    }

    fn read(&mut self, path: &[u8]) -> Result<(), Stop> {
        if self.ticket.is_cancelled() {
            return Err(Stop::Asked);
        }
        let mut go = || !self.ticket.is_cancelled();
        let Some(letters) = unread_picture(path, &self.texts, &mut self.reader, &mut go) else { return Ok(()) };
        let mut partial = Partial::default();
        loop {
            if !self.rest_until_idle() {
                return Err(Stop::Asked);
            }
            let mut go = || !self.ticket.is_cancelled() && (self.idle)();
            match read_picture(path, letters, &self.texts, &mut self.helper, &mut partial, &mut go) {
                Ok(_) => return Ok(()),
                // Người dùng quay lại: trả bộ nhớ ngay, giữ các trang đã xong và làm tiếp khi máy rảnh.
                Err(Stop::Asked) => self.helper.rest(),
                Err(Stop::Unavailable) => return Err(Stop::Unavailable),
            }
        }
    }

    /// `false` nếu được bảo thôi.
    fn rest_until_idle(&mut self) -> bool {
        while !self.ticket.is_cancelled() {
            if (self.idle)() {
                return true;
            }
            self.reader.rest();
            std::thread::sleep(PACE);
        }
        false
    }

    /// Mọi ảnh và PDF ở nơi tìm quen thuộc, trừ thư mục bị loại trừ. `None` nếu dịch vụ chưa trả lời được đủ.
    fn list(&self) -> Option<Vec<Vec<u8>>> {
        let client = Client::connect(&self.pipe).ok()?;
        let mut all = Vec::new();
        // Chữ sau `nd:` không được dùng tới ở đây.
        for text in ["loai:anh nd:anh", "ext:pdf nd:pdf"] {
            let body = Ask::Content { utc_offset: 0, text: text.into(), folders: self.folders.clone() };
            client.send(&Request { id: 1, body }).ok()?;
            loop {
                let Answer::Candidates { more, updating, files, .. } = client.receive().ok()?.body else { return None };
                if updating {
                    return None;
                }
                all.extend(files.into_iter().map(|f| f.path));
                if !more {
                    break;
                }
            }
        }
        Some(all)
    }
}

/// Không ai đang dùng máy, máy cắm điện, và không chiếu phim, trò chơi hay bài thuyết trình toàn màn hình.
pub fn is_idle() -> bool {
    let mut input = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    let mut power = SYSTEM_POWER_STATUS::default();
    let mut screen = 0;
    // SAFETY: ba biến là nơi nhận, khai đúng cỡ.
    let (quiet, on_battery) = unsafe {
        let known = GetLastInputInfo(&mut input) != 0;
        let quiet = GetTickCount().wrapping_sub(input.dwTime);
        let on_battery = GetSystemPowerStatus(&mut power) != 0 && power.ACLineStatus == 0;
        if SHQueryUserNotificationState(&mut screen) < 0 {
            screen = 0;
        }
        (known && u128::from(quiet) >= REST.as_millis(), on_battery)
    };
    quiet && !on_battery && ![QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&screen)
}
