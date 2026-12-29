//! Khóa máy, ngủ, tắt máy. Không bao giờ buộc ứng dụng đóng: ứng dụng còn việc chưa lưu thì Windows hỏi.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};

use qc_service::security::wide;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_NOT_ALL_ASSIGNED, ERROR_SUCCESS, GetLastError, HANDLE, LUID};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_sys::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::System::Shutdown::{
    EWX_LOGOFF, ExitWindowsEx, InitiateShutdownW, LockWorkStation, SHTDN_REASON_FLAG_PLANNED, SHTDN_REASON_MAJOR_OTHER,
    SHTDN_REASON_MINOR_OTHER, SHUTDOWN_FLAGS, SHUTDOWN_HYBRID, SHUTDOWN_POWEROFF, SHUTDOWN_REASON, SHUTDOWN_RESTART,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::core::{BOOL, GUID, HRESULT};

use crate::com::{Object, check};
use crate::view::Power;

const REASON: SHUTDOWN_REASON = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_MINOR_OTHER | SHTDN_REASON_FLAG_PLANNED;

const CLSID_SHELL: GUID = GUID::from_u128(0x13709620_c279_11ce_a49e_444553540000);
const IID_SHELL_DISPATCH: GUID = GUID::from_u128(0xd8f015c0_c278_11ce_a49e_444553540000);

/// Bảng hàm của `IShellDispatch`, đúng thứ tự trong `shldisp.h`; chỉ khai đến hàm cần dùng.
#[repr(C)]
struct ShellDispatch {
    /// 3 hàm của `IUnknown`, 4 của `IDispatch`, 13 hàm từ `get_Application` đến `TileHorizontally`.
    others: [*const c_void; 20],
    shutdown_windows: unsafe extern "system" fn(*mut c_void) -> HRESULT,
}

/// Gọi trên một luồng riêng đã dùng được COM: ngủ thì đến lúc thức dậy hàm này mới xong.
pub fn run(what: Power) -> io::Result<()> {
    match what {
        // SAFETY: không nhận con trỏ.
        Power::Lock => done(unsafe { LockWorkStation() }),
        Power::Sleep => {
            allow()?;
            // SAFETY: không nhận con trỏ. Không ngủ đông, vẫn cho hẹn giờ đánh thức máy.
            done(unsafe { SetSuspendState(0, 0, 0) }.into())
        }
        Power::ShutDown => {
            let fast = if starts_fast() { SHUTDOWN_HYBRID } else { 0 };
            shut_down(SHUTDOWN_POWEROFF | fast)
        }
        Power::Restart => shut_down(SHUTDOWN_RESTART),
        // SAFETY: không nhận con trỏ.
        Power::SignOut => done(unsafe { ExitWindowsEx(EWX_LOGOFF, REASON) }),
        Power::Dialog => dialog(),
    }
}

fn done(ok: BOOL) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn shut_down(flags: SHUTDOWN_FLAGS) -> io::Result<()> {
    allow()?;
    // SAFETY: tên máy rỗng nghĩa là máy này; không kèm lời nhắn.
    let code = unsafe { InitiateShutdownW(null(), null(), 0, flags, REASON) };
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code as i32)) }
}

struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: handle do `allow` nhận, chỉ đóng một lần.
        unsafe { CloseHandle(self.0) };
    }
}

/// Bật quyền tắt máy, vốn ai cũng có nhưng Windows để tắt sẵn.
fn allow() -> io::Result<()> {
    let mut token = null_mut();
    let mut id = LUID::default();
    // SAFETY: `token`, `id` là nơi nhận; `new` khai đúng một quyền như `PrivilegeCount`.
    unsafe {
        done(OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token))?;
        let token = Token(token);
        done(LookupPrivilegeValueW(null(), SE_SHUTDOWN_NAME, &mut id))?;
        let new = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Luid: id, Attributes: SE_PRIVILEGE_ENABLED }],
        };
        done(AdjustTokenPrivileges(token.0, 0, &new, 0, null_mut(), null_mut()))?;
        // Hàm trên báo thành công cả khi không bật được quyền nào.
        match GetLastError() {
            ERROR_NOT_ALL_ASSIGNED => Err(io::Error::from_raw_os_error(ERROR_NOT_ALL_ASSIGNED as i32)),
            _ => Ok(()),
        }
    }
}

/// Fast Startup đang bật và có file ngủ đông để dùng. Khi đó nút tắt máy của Windows cũng tắt theo kiểu này.
fn starts_fast() -> bool {
    let key = wide(r"SYSTEM\CurrentControlSet\Control\Session Manager\Power");
    let (mut on, mut len) = (0u32, size_of::<u32>() as u32);
    let mut can = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: các chuỗi kết thúc bằng 0; `on` và `can` là nơi nhận đúng cỡ.
    unsafe {
        let to = (&raw mut on).cast();
        let name = wide("HiberbootEnabled");
        let code =
            RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), to, &mut len);
        code == ERROR_SUCCESS && on != 0 && GetPwrCapabilities(&mut can) != 0 && can.HiberFilePresent != 0
    }
}

fn dialog() -> io::Result<()> {
    let mut out = null_mut();
    // SAFETY: các GUID sống mãi; `out` là nơi nhận.
    let code =
        unsafe { CoCreateInstance(&CLSID_SHELL, null_mut(), CLSCTX_INPROC_SERVER, &IID_SHELL_DISPATCH, &mut out) };
    let shell = Object::take(code, out)?;
    // SAFETY: vừa hỏi bằng IID_SHELL_DISPATCH.
    let table: &ShellDispatch = unsafe { shell.table() };
    // SAFETY: đối tượng còn sống; hàm không nhận tham số nào khác.
    check(unsafe { (table.shutdown_windows)(shell.raw()) })
}
