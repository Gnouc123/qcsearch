//! Quyền truy cập: ai được nối vào dịch vụ, ai được đọc snapshot.
#![allow(unsafe_code)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ConvertStringSidToSidW,
    SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Chuỗi UTF-16 kết thúc bằng 0.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Đọc chuỗi UTF-16 kết thúc bằng 0.
///
/// # Safety
/// `p` phải trỏ tới một chuỗi hợp lệ có số 0 ở cuối.
pub unsafe fn from_wide(p: *const u16) -> String {
    let mut n = 0;
    // SAFETY: người gọi bảo đảm chuỗi có số 0 ở cuối nên không đọc quá.
    while unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: `n` phần tử vừa đọc đều hợp lệ.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

/// Mã định danh tài khoản Windows, ví dụ `S-1-5-21-...`, đã kiểm tra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sid(String);

impl Sid {
    pub fn parse(s: &str) -> io::Result<Self> {
        let clean = s.starts_with("S-1-") && s.bytes().skip(1).all(|b| b.is_ascii_digit() || b == b'-');
        if !clean {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "mã tài khoản không hợp lệ"));
        }
        let mut sid: PSID = null_mut();
        // SAFETY: chuỗi vào kết thúc bằng 0; `sid` nhận vùng nhớ do Windows cấp, được trả lại ngay dưới.
        if unsafe { ConvertStringSidToSidW(wide(s).as_ptr(), &mut sid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `sid` do ConvertStringSidToSidW cấp, chỉ trả một lần.
        unsafe { LocalFree(sid) };
        Ok(Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Tài khoản đang chạy chương trình này.
    pub fn current() -> io::Result<Self> {
        let token = token()?;
        // u64 để vùng nhớ được căn đúng cho TOKEN_USER. SID dài nhất 68 byte.
        let mut buf = [0u64; 32];
        let mut len = 0;
        // SAFETY: `buf` đủ dài như đã báo và sống hết lời gọi.
        let ok = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buf.as_mut_ptr().cast(),
                size_of_val(&buf) as u32,
                &mut len,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Windows vừa ghi một TOKEN_USER vào đầu `buf`, vùng nhớ căn 8 byte.
        let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let mut text = null_mut();
        // SAFETY: `sid` trỏ vào `buf` còn sống; `text` nhận chuỗi do Windows cấp.
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `text` là chuỗi kết thúc bằng 0 vừa được cấp, đọc xong mới trả lại.
        let s = unsafe {
            let s = from_wide(text);
            LocalFree(text.cast());
            s
        };
        Ok(Self(s))
    }
}

fn token() -> io::Result<OwnedHandle> {
    let mut token: HANDLE = null_mut();
    // SAFETY: GetCurrentProcess trả về handle giả luôn hợp lệ; `token` là nơi nhận.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `token` vừa được mở và chưa ai sở hữu.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// Chương trình đang có quyền admin thật (đã qua UAC).
pub fn is_elevated() -> io::Result<bool> {
    let token = token()?;
    let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0;
    // SAFETY: `e` đúng kiểu và cỡ mà TokenElevation yêu cầu.
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&raw mut e).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(e.TokenIsElevated != 0) }
}

/// Bộ quyền truy cập dựng từ chuỗi SDDL.
pub struct Permissions(PSECURITY_DESCRIPTOR);

// SAFETY: vùng nhớ chỉ được đọc sau khi tạo, nên dùng từ nhiều luồng là an toàn.
unsafe impl Send for Permissions {}
// SAFETY: như trên.
unsafe impl Sync for Permissions {}

impl Permissions {
    pub fn parse(sddl: &str) -> io::Result<Self> {
        let mut p: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: chuỗi vào kết thúc bằng 0; `p` nhận vùng nhớ do Windows cấp, được trả lại trong Drop.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(sddl).as_ptr(),
                SDDL_REVISION_1,
                &mut p,
                null_mut(),
            )
        };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(Self(p)) }
    }

    /// Chỉ `user` và SYSTEM được nối vào pipe; cấm truy cập qua mạng.
    /// `user` không được tự mở thêm pipe cùng tên (thiếu quyền 0x4) để giả làm dịch vụ.
    pub fn for_pipe(user: &Sid) -> io::Result<Self> {
        Self::parse(&format!("D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x12019b;;;{})", user.as_str()))
    }

    /// Chỉ SYSTEM và Administrators, áp dụng cho cả file bên trong.
    pub fn for_data_folder() -> io::Result<Self> {
        Self::parse("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")
    }

    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for Permissions {
    fn drop(&mut self) {
        // SAFETY: vùng nhớ do Windows cấp trong `parse`, chỉ trả một lần.
        unsafe { LocalFree(self.0) };
    }
}
