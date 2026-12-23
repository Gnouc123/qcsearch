//! Một yêu cầu HTTPS nhỏ qua WinHTTP, dùng cấu hình proxy của Windows.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use qc_service::security::wide;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::core::BOOL;

const TIMEOUT: Duration = Duration::from_millis(1500);
/// Gợi ý chỉ dài vài KB; hơn chừng này là có gì đó sai.
const LARGEST: usize = 256 * 1024;

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void) -> io::Result<Self> {
        if h.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(h)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle do WinHTTP cấp, chỉ đóng một lần.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: BOOL) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Tải `https://host/path`. Chờ được, nên chỉ gọi trên luồng nền.
pub fn get(host: &str, path: &str) -> io::Result<Vec<u8>> {
    let started = Instant::now();
    let ms = TIMEOUT.as_millis() as i32;
    // SAFETY: các chuỗi kết thúc bằng 0; mỗi handle được kiểm tra và sống đến cuối hàm, đóng theo thứ tự ngược lại.
    unsafe {
        let access = WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY;
        let session = Handle::new(WinHttpOpen(wide("QCsearch").as_ptr(), access, null(), null(), 0))?;
        check(WinHttpSetTimeouts(session.0, ms, ms, ms, ms))?;
        let server = Handle::new(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            server.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // Không gửi, không nhận cookie.
        let off = WINHTTP_DISABLE_COOKIES;
        check(WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const off).cast(), 4))?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let (mut status, mut len) = (0u32, 4u32);
        let what = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        check(WinHttpQueryHeaders(request.0, what, null(), (&raw mut status).cast(), &mut len, null_mut()))?;
        if status != 200 {
            return Err(io::Error::other(format!("máy chủ trả lời {status}")));
        }
        let mut body = Vec::new();
        let mut part = [0u8; 8192];
        loop {
            let mut n = 0;
            check(WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n))?;
            if n == 0 {
                return Ok(body);
            }
            body.extend_from_slice(&part[..n as usize]);
            if body.len() > LARGEST || started.elapsed() > TIMEOUT {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
}
