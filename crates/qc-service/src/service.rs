//! Chạy dưới sự quản lý của Windows (Service Control Manager).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use qc_ntfs::win::{Event, ntfs_drives};
use windows_sys::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STATUS_CURRENT_STATE,
    SERVICE_STATUS_HANDLE, SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
    SetServiceStatus, StartServiceCtrlDispatcherW,
};

use crate::catalog::Catalog;
use crate::drives;
use crate::pipe::{PIPE_NAME, listen};
use crate::security::{Permissions, Sid, wide};

pub const SERVICE_NAME: &str = "QCsearch";
/// Phạm vi lập chỉ mục, nằm cạnh các snapshot.
const SCOPE_FILE: &str = "scope.qccfg";

struct Context {
    user: Sid,
    folder: PathBuf,
    stop: Arc<Event>,
    /// Handle báo trạng thái, giữ dạng số để dùng được từ nhiều luồng.
    status: Mutex<usize>,
}

static CONTEXT: OnceLock<Context> = OnceLock::new();

/// Lập chỉ mục mọi ổ và trả lời truy vấn cho đến khi `stop` bật.
pub fn work(user: &Sid, folder: &std::path::Path, stop: &Arc<Event>) -> io::Result<()> {
    let permissions = Permissions::for_pipe(user)?;
    let catalog = Catalog::with_scope(ntfs_drives(), folder.join(SCOPE_FILE));
    let wakes = catalog.drives.iter().map(|_| Event::new().map(Arc::new)).collect::<io::Result<Vec<_>>>()?;
    for (drive, wake) in catalog.drives.iter().zip(&wakes) {
        let wake = Arc::clone(wake);
        drive.on_switch(move || wake.set());
    }
    let wakes = &wakes;
    std::thread::scope(|scope| {
        for (drive, wake) in catalog.drives.iter().zip(wakes) {
            scope.spawn(move || drives::run(drive, folder, stop, wake));
        }
        scope.spawn(move || {
            while !stop.wait(Duration::MAX) {}
            wakes.iter().for_each(|w| w.set());
        });
        let result = listen(PIPE_NAME, &permissions, &catalog, stop);
        // Không mở được pipe thì giữ chỉ mục cũng vô ích.
        stop.set();
        result
    })
}

/// Giao quyền điều khiển cho Windows. Trả về khi dịch vụ đã dừng.
pub fn run(user: Sid, folder: PathBuf) -> io::Result<()> {
    let context = Context { user, folder, stop: Arc::new(Event::new()?), status: Mutex::new(0) };
    if CONTEXT.set(context).is_err() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut name = wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW { lpServiceName: name.as_mut_ptr(), lpServiceProc: Some(service_main) },
        SERVICE_TABLE_ENTRYW { lpServiceName: null_mut(), lpServiceProc: None },
    ];
    // SAFETY: bảng kết thúc bằng mục rỗng; tên và bảng sống đến khi hàm trả về, tức là khi dịch vụ dừng.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn report(c: &Context, state: SERVICE_STATUS_CURRENT_STATE, exit_code: u32) {
    let accepted = if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN } else { 0 };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepted,
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_STOP_PENDING { 15_000 } else { 0 },
    };
    let handle = *c.status.lock().unwrap_or_else(|e| e.into_inner());
    if handle != 0 {
        // SAFETY: handle do RegisterServiceCtrlHandlerExW cấp, dùng được đến khi tiến trình kết thúc.
        unsafe { SetServiceStatus(handle as SERVICE_STATUS_HANDLE, &status) };
    }
}

unsafe extern "system" fn service_main(_: u32, _: *mut windows_sys::core::PWSTR) {
    let Some(c) = CONTEXT.get() else { return };
    // SAFETY: tên kết thúc bằng 0; `control` là hàm tĩnh, không dùng con trỏ ngữ cảnh.
    let handle = unsafe { RegisterServiceCtrlHandlerExW(wide(SERVICE_NAME).as_ptr(), Some(control), null()) };
    if handle.is_null() {
        return;
    }
    *c.status.lock().unwrap_or_else(|e| e.into_inner()) = handle as usize;
    report(c, SERVICE_RUNNING, NO_ERROR);
    let code = match work(&c.user, &c.folder, &c.stop) {
        Ok(()) => NO_ERROR,
        Err(e) => e.raw_os_error().map_or(1, |c| c as u32),
    };
    report(c, SERVICE_STOPPED, code);
}

unsafe extern "system" fn control(code: u32, _: u32, _: *mut c_void, _: *mut c_void) -> u32 {
    let Some(c) = CONTEXT.get() else { return NO_ERROR };
    match code {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            report(c, SERVICE_STOP_PENDING, NO_ERROR);
            c.stop.set();
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}
