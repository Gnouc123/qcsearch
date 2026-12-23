//! Named pipe: phía dịch vụ và phía khách.
#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::Duration;

use qc_core::protocol::{Request, Response, frame_len};
use qc_ntfs::win::{Event, Outcome, overlapped};
use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_WRITE_DATA,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SYNCHRONIZE, WriteFile,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_WAIT, WaitNamedPipeW,
};

use crate::catalog::Catalog;
use crate::security::{Permissions, wide};
use crate::session::{Channel, PATIENCE, read_exact, serve};

pub const PIPE_NAME: &str = r"\\.\pipe\QCsearch";
/// Số kết nối cùng lúc. Giao diện chỉ dùng một.
const INSTANCES: u32 = 4;
const BUFFER: u32 = 64 * 1024;

/// Một đầu của pipe, đọc ghi đồng thời được.
struct Pipe<H> {
    handle: H,
    stop: Arc<Event>,
}

impl<H: AsRawHandle + Sync> Channel for Pipe<H> {
    fn read(&self, buf: &mut [u8], timeout: Option<Duration>) -> io::Result<usize> {
        let (to, len) = (buf.as_mut_ptr(), buf.len() as u32);
        let r = overlapped(&self.handle, &self.stop, timeout, |file, op| {
            // SAFETY: `buf` sống đến khi `overlapped` trả về, lúc đó Windows đã ngừng dùng nó.
            unsafe { ReadFile(file, to, len, null_mut(), op) }
        });
        match r {
            Ok(Outcome::Done(n)) => Ok(n),
            Ok(Outcome::Interrupted) => Err(io::ErrorKind::TimedOut.into()),
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32) => Ok(0),
            Err(e) => Err(e),
        }
    }

    fn write_all(&self, mut buf: &[u8], timeout: Duration) -> io::Result<()> {
        while !buf.is_empty() {
            let (from, len) = (buf.as_ptr(), buf.len() as u32);
            let r = overlapped(&self.handle, &self.stop, Some(timeout), |file, op| {
                // SAFETY: `buf` sống đến khi `overlapped` trả về, lúc đó Windows đã ngừng dùng nó.
                unsafe { WriteFile(file, from, len, null_mut(), op) }
            })?;
            match r {
                Outcome::Done(0) => return Err(io::ErrorKind::WriteZero.into()),
                Outcome::Done(n) => buf = &buf[n..],
                Outcome::Interrupted => return Err(io::ErrorKind::TimedOut.into()),
            }
        }
        Ok(())
    }
}

fn create(name: &str, permissions: &Permissions, first: bool) -> io::Result<OwnedHandle> {
    let first = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
    let attributes = permissions.attributes();
    // SAFETY: tên kết thúc bằng 0; `attributes` và bộ quyền nó trỏ tới còn sống trong lời gọi.
    let h = unsafe {
        CreateNamedPipeW(
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | first,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            INSTANCES,
            BUFFER,
            BUFFER,
            0,
            &attributes,
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: handle vừa tạo, hợp lệ và chưa ai sở hữu.
    Ok(unsafe { OwnedHandle::from_raw_handle(h) })
}

/// Phục vụ cho đến khi `stop` bật. Báo lỗi ngay nếu đã có chương trình khác chiếm tên pipe.
pub fn listen(name: &str, permissions: &Permissions, catalog: &Catalog, stop: &Arc<Event>) -> io::Result<()> {
    let mut pipes = Vec::new();
    for i in 0..INSTANCES {
        pipes.push(Pipe { handle: create(name, permissions, i == 0)?, stop: Arc::clone(stop) });
    }
    std::thread::scope(|scope| {
        for pipe in &pipes {
            scope.spawn(|| {
                while !stop.is_set() {
                    match connect(pipe) {
                        Ok(true) => serve(pipe, catalog),
                        Ok(false) => return,
                        // Lỗi lạ: nghỉ một chút để không quay vòng liên tục.
                        Err(_) => _ = stop.wait(Duration::from_secs(1)),
                    }
                    // SAFETY: handle còn sống cùng `pipe`; không còn thao tác nào đang chạy trên nó.
                    unsafe { DisconnectNamedPipe(pipe.handle.as_raw_handle()) };
                }
            });
        }
    });
    Ok(())
}

/// Chờ khách. `false` nếu được yêu cầu dừng.
fn connect(pipe: &Pipe<OwnedHandle>) -> io::Result<bool> {
    let r = overlapped(&pipe.handle, &pipe.stop, None, |file, op| {
        // SAFETY: `op` do `overlapped` cấp và sống đến khi thao tác kết thúc.
        unsafe { ConnectNamedPipe(file, op) }
    });
    let code = |e: &io::Error| e.raw_os_error().map(|c| c as u32);
    match r {
        Ok(Outcome::Done(_)) => Ok(true),
        Ok(Outcome::Interrupted) => Ok(false),
        // Khách đã nối trước khi gọi, hoặc nối rồi bỏ đi ngay.
        Err(e) if matches!(code(&e), Some(ERROR_PIPE_CONNECTED | ERROR_NO_DATA)) => Ok(true),
        Err(e) => Err(e),
    }
}

/// Phía khách: hỏi dịch vụ và chờ trả lời.
pub struct Client(Pipe<File>);

impl Client {
    pub fn connect(name: &str) -> io::Result<Self> {
        let open = || {
            OpenOptions::new()
                // Chỉ xin đúng quyền cần. GENERIC_WRITE gồm cả quyền tạo pipe mà dịch vụ không cho.
                .access_mode(FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OVERLAPPED)
                // Không cho bên kia mượn danh tính, phòng khi pipe bị giả mạo.
                .security_qos_flags(SECURITY_IDENTIFICATION)
                .open(name)
        };
        let mut file = open();
        if file.as_ref().is_err_and(|e| e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)) {
            // SAFETY: tên kết thúc bằng 0.
            unsafe { WaitNamedPipeW(wide(name).as_ptr(), 2000) };
            file = open();
        }
        Ok(Self(Pipe { handle: file?, stop: Arc::new(Event::new()?) }))
    }

    pub fn send(&self, request: &Request) -> io::Result<()> {
        self.0.write_all(&request.encode(), PATIENCE)
    }

    /// Chờ một câu trả lời; quá vài giây thì báo lỗi.
    pub fn receive(&self) -> io::Result<Response> {
        self.next(Some(PATIENCE))
    }

    /// Như [`Self::receive`] nhưng chờ bao lâu cũng được, cho luồng chỉ chuyên nhận.
    pub fn wait(&self) -> io::Result<Response> {
        self.next(None)
    }

    fn next(&self, patience: Option<Duration>) -> io::Result<Response> {
        let bad = |e| io::Error::new(io::ErrorKind::InvalidData, e);
        let mut head = [0; 4];
        let first = self.0.read(&mut head, patience)?;
        if first == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        read_exact(&self.0, &mut head[first..])?;
        let mut frame = vec![0; frame_len(head).map_err(bad)?];
        read_exact(&self.0, &mut frame)?;
        Response::decode(&frame).map_err(bad)
    }

    /// Dùng cho kiểm thử: gửi dữ liệu tùy ý.
    pub fn send_raw(&self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes, Duration::from_secs(5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::Sid;

    fn attempt(name: &str, allowed: &Sid) -> io::Result<Client> {
        let name = format!(r"\\.\pipe\QCsearch-quyen-{}-{name}", std::process::id());
        let _pipe = create(&name, &Permissions::for_pipe(allowed)?, true)?;
        Client::connect(&name)
    }

    #[test]
    fn the_installed_account_may_connect() {
        attempt("a", &Sid::current().unwrap()).unwrap();
    }

    /// Wine không kiểm tra quyền của pipe.
    #[test]
    #[ignore = "cần Windows thật"]
    fn other_accounts_are_refused() {
        let e = attempt("b", &Sid::parse("S-1-5-21-1-2-3-1001").unwrap()).err().expect("tài khoản lạ nối được");
        assert_eq!(e.kind(), io::ErrorKind::PermissionDenied);
    }
}
