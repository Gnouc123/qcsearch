//! Đọc trước tài liệu, ảnh và PDF quét lúc máy rảnh, để khi tìm thì có ngay.
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qc_core::engine::{CancelToken, Ticket};
use qc_core::protocol::{Answer, Ask, Request};
use qc_core::text::fold;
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
use super::scan::{Remembered, native_path, read_picture, remember, unread_picture};
use super::store::Store;
use super::texts::{Stamp, Texts};
use crate::start_menu::{Watch, wait};

/// Không đụng chuột và bàn phím chừng này thì coi là máy rảnh.
const REST: Duration = Duration::from_secs(60);
/// Nhịp hỏi máy đã rảnh chưa. Chỉ hỏi khi còn file chưa đọc.
const PACE: Duration = Duration::from_secs(10);
/// Chờ sau khi có file mới, để file chép xong và gom nhiều thay đổi vào một lượt.
const SETTLE: Duration = Duration::from_secs(30);
/// Máy không bao giờ tắt thì cũng dọn kho chữ mỗi ngày một lần.
const TIDY: Duration = Duration::from_secs(24 * 3600);
/// Hỏi lại dịch vụ khi nó chưa chạy hoặc đang quét ổ.
const RETRY: Duration = Duration::from_secs(120);

pub struct Background {
    pipe: String,
    folders: Vec<String>,
    pdfs: Arc<Pdfs>,
    /// Máy có đang rảnh không.
    idle: fn() -> bool,
    /// Bắt đầu lượt mới là bảo luồng cũ thôi.
    rounds: CancelToken,
}

impl Background {
    pub fn new(pipe: String, folders: Vec<String>, pdfs: Arc<Pdfs>, idle: fn() -> bool) -> Self {
        Self { pipe, folders, pdfs, idle, rounds: CancelToken::default() }
    }

    /// Dừng việc đang làm và bắt đầu lại. `pictures` là nơi giữ chữ trong ảnh và chương trình nhận dạng, `store` là
    /// kho chữ của tài liệu; phần nào `None` thì không làm.
    pub fn start(&self, pictures: Option<(Arc<Texts>, PathBuf)>, store: Option<Arc<Store>>) {
        let ticket = self.rounds.begin();
        let pictures = pictures.filter(|(_, program)| program.exists());
        if pictures.is_none() && store.is_none() {
            return;
        }
        let worker = Worker {
            pipe: self.pipe.clone(),
            folders: self.folders.clone(),
            pictures: pictures.map(|(texts, program)| (texts, Helper::new(program, Pace::Idle))),
            store,
            hard: HashMap::new(),
            reader: self.pdfs.reader(Pace::Idle),
            idle: self.idle,
            ticket,
        };
        std::thread::spawn(move || worker.run());
    }

    pub fn stop(&self) {
        self.rounds.begin();
    }
}

struct Worker {
    pipe: String,
    folders: Vec<String>,
    pictures: Option<(Arc<Texts>, Helper)>,
    store: Option<Arc<Store>>,
    /// Tài liệu đã thử mà không nhớ được, để không đọc lại ở mỗi lượt.
    hard: HashMap<Vec<u8>, Stamp>,
    reader: Reader,
    idle: fn() -> bool,
    ticket: Ticket,
}

type Paths = Vec<Vec<u8>>;

/// Được bảo thôi.
struct Stopped;

impl Worker {
    fn run(mut self) {
        let _quiet = Quiet::start();
        let names = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let watches: Vec<_> = self.folders.iter().filter_map(|f| Watch::new(Path::new(f), true, names)).collect();
        let mut tidied: Option<Instant> = None;
        loop {
            // Không vội lúc mới đăng nhập, khi máy còn đang mở nhiều thứ.
            if !self.rest_until_idle() {
                return;
            }
            let Some((documents, pictures)) = self.list() else {
                std::thread::sleep(RETRY);
                continue;
            };
            if tidied.is_none_or(|t| t.elapsed() >= TIDY) {
                self.tidy();
                // Người dùng quay lại giữa chừng thì lượt sau dọn lại.
                tidied = (self.idle)().then(Instant::now);
            }
            if self.read_documents(documents).and_then(|()| self.read_pictures(pictures)).is_err() {
                return;
            }
            self.rest();
            if self.pictures.is_none() && self.store.is_none() {
                return;
            }
            if !wait(&watches) || self.ticket.is_cancelled() {
                return;
            }
            std::thread::sleep(SETTLE);
        }
    }

    /// Chữ của file đã xóa không được nằm lại trên máy, chữ trong nơi không được tìm cũng vậy.
    fn tidy(&self) {
        let exists = |path: &[u8]| native_path(path).try_exists().unwrap_or(true);
        if let Some((texts, _)) = &self.pictures {
            _ = texts.tidy(exists);
        }
        if let Some(store) = &self.store {
            let hidden = self.hidden();
            let go = || !self.ticket.is_cancelled() && (self.idle)();
            _ = store.tidy(|path| !is_within(path, &hidden) && exists(path), go);
        }
    }

    fn read_documents(&mut self, files: Paths) -> Result<(), Stopped> {
        let Some(store) = self.store.clone() else { return Ok(()) };
        for path in files {
            let Ok(meta) = std::fs::symlink_metadata(native_path(&path)) else { continue };
            let stamp = Stamp::of(&meta);
            if store.has(&path, stamp) || self.hard.get(&path) == Some(&stamp) {
                continue;
            }
            loop {
                if !self.rest_until_idle() {
                    return Err(Stopped);
                }
                let mut go = || !self.ticket.is_cancelled() && (self.idle)();
                match remember(&path, &store, &mut self.reader, &mut go) {
                    Remembered::Yes => break,
                    Remembered::No => {
                        self.hard.insert(path, stamp);
                        break;
                    }
                    // Người dùng quay lại: chờ rồi đọc lại file này từ đầu.
                    Remembered::Stopped => {}
                }
            }
        }
        Ok(())
    }

    fn read_pictures(&mut self, files: Paths) -> Result<(), Stopped> {
        for path in files {
            match self.read_picture(&path) {
                Ok(()) => {}
                Err(Stop::Asked) => return Err(Stopped),
                Err(Stop::Unavailable) => {
                    self.pictures = None;
                    return Ok(());
                }
            }
        }
        if let Some((_, helper)) = &mut self.pictures {
            helper.rest();
        }
        Ok(())
    }

    fn read_picture(&mut self, path: &[u8]) -> Result<(), Stop> {
        if self.ticket.is_cancelled() {
            return Err(Stop::Asked);
        }
        let Some((texts, _)) = &self.pictures else { return Ok(()) };
        let texts = Arc::clone(texts);
        let mut go = || !self.ticket.is_cancelled();
        let letters = unread_picture(path, &texts, self.store.as_deref(), &mut self.reader, &mut go);
        let Some(letters) = letters else { return Ok(()) };
        let mut partial = Partial::default();
        loop {
            if !self.rest_until_idle() {
                return Err(Stop::Asked);
            }
            let Some((_, helper)) = &mut self.pictures else { return Ok(()) };
            let mut go = || !self.ticket.is_cancelled() && (self.idle)();
            match read_picture(path, letters, &texts, helper, &mut partial, &mut go) {
                Ok(_) => return Ok(()),
                // Người dùng quay lại: trả bộ nhớ ngay, giữ các trang đã xong và làm tiếp khi máy rảnh.
                Err(Stop::Asked) => helper.rest(),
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
            self.rest();
            std::thread::sleep(PACE);
        }
        self.rest();
        false
    }

    /// Trả lại bộ nhớ trong lúc không làm gì.
    fn rest(&mut self) {
        self.reader.rest();
        if let Some(store) = &self.store {
            store.flush();
        }
    }

    /// Mọi tài liệu, rồi mọi ảnh và PDF ở nơi tìm quen thuộc, trừ thư mục bị loại trừ. `None` nếu dịch vụ chưa trả lời
    /// được đủ.
    fn list(&self) -> Option<(Paths, Paths)> {
        let client = Client::connect(&self.pipe).ok()?;
        let ask = |queries: &[&str]| {
            let mut all = Vec::new();
            for text in queries {
                let body = Ask::Content { utc_offset: 0, text: (*text).into(), folders: self.folders.clone() };
                client.send(&Request { id: 1, body }).ok()?;
                loop {
                    let Answer::Candidates { more, updating, files, .. } = client.receive().ok()?.body else {
                        return None;
                    };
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
        };
        // Chữ sau `nd:` không được dùng tới ở đây.
        let documents = if self.store.is_some() { ask(&["loai:tailieu nd:chu"])? } else { Vec::new() };
        let pictures = if self.pictures.is_some() { ask(&["loai:anh nd:anh", "ext:pdf nd:pdf"])? } else { Vec::new() };
        Some((documents, pictures))
    }

    /// Các ổ không được tìm và các thư mục bị loại trừ, đã bỏ dấu như cách dịch vụ so. Trống nếu không hỏi được.
    fn hidden(&self) -> Vec<String> {
        let ask = || {
            let client = Client::connect(&self.pipe).ok()?;
            client.send(&Request { id: 1, body: Ask::Scope(None) }).ok()?;
            let Answer::Scope { scope, .. } = client.receive().ok()?.body else { return None };
            let drives = scope.off.iter().map(|d| format!("{d}:"));
            Some(
                drives
                    .chain(scope.excluded)
                    .map(|f| fold(f.trim_end_matches('\\')))
                    .filter(|f| !f.is_empty())
                    .collect(),
            )
        };
        ask().unwrap_or_default()
    }
}

fn is_within(path: &[u8], folders: &[String]) -> bool {
    let path = fold(&String::from_utf8_lossy(path));
    folders.iter().any(|f| path.strip_prefix(f.as_str()).is_some_and(|rest| rest.starts_with('\\')))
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
