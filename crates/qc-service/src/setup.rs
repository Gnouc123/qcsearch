//! Cài và gỡ dịch vụ. Chỉ đụng tới hai thư mục của chính QCsearch.
#![allow(unsafe_code)]

use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    IsWellKnownSid, OWNER_SECURITY_INFORMATION, WinBuiltinAdministratorsSid, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_ACTION, SC_ACTION_RESTART, SC_HANDLE, SC_MANAGER_CONNECT,
    SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, SERVICE_CONTROL_STOP,
    SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW, SERVICE_REQUIRED_PRIVILEGES_INFOW,
    SERVICE_STATUS, SERVICE_STOPPED, SERVICE_WIN32_OWN_PROCESS, StartServiceW,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_Windows, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    SHGetKnownFolderPath, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::core::GUID;

use crate::security::{Permissions, Sid, from_wide, wide};
use crate::service::SERVICE_NAME;

const FOLDER: &str = "QCsearch";
const PROGRAM: &str = "qcsearch-svc.exe";
/// Giao diện. Được chép cùng dịch vụ nếu nằm cạnh file cài.
const WINDOW: &str = "qcsearch.exe";
/// File từ điển của các bản đến 1.7.0. Không còn dùng, chỉ để xóa khi nâng cấp hoặc gỡ.
const OLD_DICTIONARY: &str = "tu-dien.qcd";
/// Chương trình nhận dạng chữ trong ảnh. Thiếu nó thì chỉ mất phần tìm trong ảnh.
pub const PICTURES: &str = "qcsearch-ocr.exe";
/// Thanh tác vụ, người canh nó, và file trả taskbar Windows khi cả hai đã hỏng.
const BAR: [&str; 4] = ["qcbar.exe", "qcshell.exe", "Tra ve Taskbar.cmd", "Khoi-phuc-Explorer.cmd"];
/// File người dùng hoặc `Khoi-phuc-Explorer.cmd` tạo để buộc dùng lại Explorer.
const RESCUE: &str = "ve-explorer.txt";
/// Đuôi của file cũ đang chạy, đã được dời đi để chờ xóa.
const PARKED: &str = "cu";

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn is_code(e: &io::Error, code: u32) -> bool {
    e.raw_os_error() == Some(code as i32)
}

pub fn windows_folder() -> io::Result<PathBuf> {
    known_folder(&FOLDERID_Windows)
}

/// Hỏi Windows vị trí thật, không tin biến môi trường vì người dùng thường sửa được.
fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    let mut p = null_mut();
    // SAFETY: `id` là hằng của Windows; `p` nhận chuỗi do Windows cấp.
    let code = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &mut p) };
    let path = if code == 0 {
        // SAFETY: khi thành công `p` là chuỗi kết thúc bằng 0.
        Ok(PathBuf::from(unsafe { from_wide(p) }))
    } else {
        Err(io::Error::from_raw_os_error(code))
    };
    // SAFETY: tài liệu yêu cầu trả vùng nhớ này kể cả khi thất bại; con trỏ rỗng được chấp nhận.
    unsafe { CoTaskMemFree(p.cast()) };
    path
}

pub fn program_folder() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join(FOLDER))
}

pub fn data_folder() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramData)?.join(FOLDER))
}

struct Service(SC_HANDLE);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: handle do Windows cấp, chỉ đóng một lần.
        unsafe { CloseServiceHandle(self.0) };
    }
}

impl Service {
    fn wrap(h: SC_HANDLE) -> io::Result<Self> {
        if h.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(h)) }
    }

    fn manager() -> io::Result<Self> {
        // SAFETY: hai con trỏ rỗng nghĩa là máy này và danh sách dịch vụ mặc định.
        Self::wrap(unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE) })
    }

    /// `None` nếu dịch vụ chưa được cài.
    fn open(manager: &Service) -> io::Result<Option<Self>> {
        // SAFETY: handle còn sống; tên kết thúc bằng 0.
        match Self::wrap(unsafe { OpenServiceW(manager.0, wide(SERVICE_NAME).as_ptr(), SERVICE_ALL_ACCESS) }) {
            Ok(s) => Ok(Some(s)),
            Err(e) if is_code(&e, ERROR_SERVICE_DOES_NOT_EXIST) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Tạo mới, hoặc sửa dịch vụ đang có thành đúng cấu hình này.
    fn configure(manager: &Service, command: &str) -> io::Result<Self> {
        let (name, command) = (wide(SERVICE_NAME), wide(command));
        if let Some(s) = Self::open(manager)? {
            // SAFETY: handle còn sống; các chuỗi kết thúc bằng 0; con trỏ rỗng nghĩa là giữ nguyên.
            check(unsafe {
                ChangeServiceConfigW(
                    s.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    command.as_ptr(),
                    null(),
                    null_mut(),
                    null(),
                    wide("LocalSystem").as_ptr(),
                    null(),
                    name.as_ptr(),
                )
            })?;
            return Ok(s);
        }
        // SAFETY: như trên; tài khoản rỗng nghĩa là LocalSystem.
        Self::wrap(unsafe {
            CreateServiceW(
                manager.0,
                name.as_ptr(),
                name.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                command.as_ptr(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
            )
        })
    }

    fn set<T>(&self, what: u32, value: &T) -> io::Result<()> {
        // SAFETY: mỗi nơi gọi truyền đúng cấu trúc ứng với `what`, sống hết lời gọi.
        check(unsafe { ChangeServiceConfig2W(self.0, what, std::ptr::from_ref(value).cast()) })
    }

    fn harden(&self) -> io::Result<()> {
        let mut text = wide("Lập chỉ mục tên file cho QCsearch. Chỉ đọc ổ đĩa, không truy cập mạng.");
        self.set(SERVICE_CONFIG_DESCRIPTION, &SERVICE_DESCRIPTIONW { lpDescription: text.as_mut_ptr() })?;
        // Danh sách kết thúc bằng hai số 0.
        let mut keep = wide("SeChangeNotifyPrivilege\0SeManageVolumePrivilege\0");
        let privileges = SERVICE_REQUIRED_PRIVILEGES_INFOW { pmszRequiredPrivileges: keep.as_mut_ptr() };
        self.set(SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO, &privileges)?;
        let mut restart = [5_000, 60_000].map(|ms| SC_ACTION { Type: SC_ACTION_RESTART, Delay: ms });
        let failure = SERVICE_FAILURE_ACTIONSW {
            dwResetPeriod: 24 * 3600,
            lpRebootMsg: null_mut(),
            lpCommand: null_mut(),
            cActions: restart.len() as u32,
            lpsaActions: restart.as_mut_ptr(),
        };
        self.set(SERVICE_CONFIG_FAILURE_ACTIONS, &failure)
    }

    /// `false` nếu Windows nói dịch vụ đang chạy sẵn.
    fn start(&self) -> io::Result<bool> {
        // SAFETY: handle còn sống; không truyền tham số.
        match check(unsafe { StartServiceW(self.0, 0, null()) }) {
            Err(e) if is_code(&e, ERROR_SERVICE_ALREADY_RUNNING) => Ok(false),
            other => other.map(|()| true),
        }
    }

    fn stop(&self) -> io::Result<()> {
        // SAFETY: SERVICE_STATUS là cấu trúc C toàn số, giá trị 0 là hợp lệ.
        let mut status: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: handle còn sống; `status` là nơi nhận.
        match check(unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) }) {
            Err(e) if is_code(&e, ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
            other => other?,
        }
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(20) {
            // SAFETY: như trên.
            check(unsafe { QueryServiceStatus(self.0, &mut status) })?;
            if status.dwCurrentState == SERVICE_STOPPED {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    fn delete(&self) -> io::Result<()> {
        // SAFETY: handle còn sống và có quyền xóa.
        check(unsafe { DeleteService(self.0) })
    }
}

/// Thư mục do SYSTEM hoặc Administrators sở hữu, và không phải liên kết sang nơi khác.
fn is_trusted(folder: &Path) -> io::Result<bool> {
    if fs::symlink_metadata(folder)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Ok(false);
    }
    let path = wide(&folder.to_string_lossy());
    let (mut owner, mut all) = (null_mut(), null_mut());
    // SAFETY: đường dẫn kết thúc bằng 0; `owner` trỏ vào `all`, vùng nhớ do Windows cấp.
    let code = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut all,
        )
    };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code as i32));
    }
    // SAFETY: `owner` hợp lệ đến khi `all` được trả lại, ngay sau hai phép so.
    unsafe {
        let ok =
            IsWellKnownSid(owner, WinLocalSystemSid) != 0 || IsWellKnownSid(owner, WinBuiltinAdministratorsSid) != 0;
        LocalFree(all);
        Ok(ok)
    }
}

/// Tạo thư mục snapshot. Người dùng thường cũng tạo được thư mục trong ProgramData,
/// nên nếu thư mục đã có mà không phải của hệ thống thì không dùng.
fn create_data_folder() -> io::Result<()> {
    let folder = data_folder()?;
    let permissions = Permissions::for_data_folder()?;
    let attributes = permissions.attributes();
    // SAFETY: đường dẫn kết thúc bằng 0; bộ quyền sống hết lời gọi.
    match check(unsafe { CreateDirectoryW(wide(&folder.to_string_lossy()).as_ptr(), &attributes) }) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            if is_trusted(&folder)? {
                return Ok(());
            }
            let why = format!("thư mục {} đã có sẵn và không do hệ thống tạo; hãy xóa rồi cài lại", folder.display());
            Err(io::Error::new(io::ErrorKind::PermissionDenied, why))
        }
        other => other,
    }
}

/// File đang chạy không xóa được nhưng đổi tên được. Dời sang tên khác để tên cũ dùng lại được ngay,
/// rồi nhờ Windows xóa khi khởi động lại. Không hẹn xóa theo tên cũ: cài lại xong mà chưa khởi động lại
/// thì bản mới sẽ bị xóa.
fn remove_program(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {}
    }
    let mut parked = path.to_owned();
    for n in 0.. {
        parked.set_extension(format!("{}-{n}.{PARKED}", std::process::id()));
        if !parked.exists() {
            break;
        }
    }
    fs::rename(path, &parked)?;
    remove_at_restart(&parked)
}

fn remove_at_restart(path: &Path) -> io::Result<()> {
    // SAFETY: đường dẫn kết thúc bằng 0; đích rỗng nghĩa là xóa.
    check(unsafe { MoveFileExW(wide(&path.to_string_lossy()).as_ptr(), null(), MOVEFILE_DELAY_UNTIL_REBOOT) })
}

/// Xóa các file đã dời đi từ lần trước, nếu chúng không còn chạy.
fn sweep(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == PARKED) {
            // Còn chạy thì thôi: đã hẹn Windows xóa.
            _ = fs::remove_file(path);
        }
    }
    Ok(())
}

/// Cần quyền admin. `user` là tài khoản duy nhất được hỏi dịch vụ.
pub fn install(user: &Sid) -> io::Result<()> {
    let manager = Service::manager()?;
    if let Some(old) = Service::open(&manager)? {
        old.stop()?;
    }
    create_data_folder()?;
    let folder = program_folder()?;
    fs::create_dir_all(&folder)?;
    sweep(&folder)?;
    let (from, to) = (std::env::current_exe()?, folder.join(PROGRAM));
    if fs::canonicalize(&from)? != fs::canonicalize(&to).unwrap_or_default() {
        let others =
            [WINDOW, PICTURES].into_iter().chain(BAR).map(|name| (from.with_file_name(name), folder.join(name)));
        for (from, to) in others.chain([(from.clone(), to.clone())]) {
            if from.exists() {
                remove_program(&to)?;
                fs::copy(&from, &to)?;
            }
        }
        remove_program(&folder.join(OLD_DICTIONARY))?;
    }
    let service = Service::configure(&manager, &format!("\"{}\" --service {}", to.display(), user.as_str()))?;
    service.harden()?;
    service.start()?;
    Ok(())
}

/// Cần quyền admin. Trả về những gì chưa xóa được ngay, để báo cho người dùng.
pub fn uninstall() -> io::Result<Vec<String>> {
    let mut left = Vec::new();
    let manager = Service::manager()?;
    if let Some(s) = Service::open(&manager)? {
        s.stop()?;
        s.delete()?;
    }
    let data = data_folder()?;
    if data.exists() && !is_trusted(&data)? {
        left.push(format!("Thư mục {} không do hệ thống tạo nên được giữ nguyên.", data.display()));
    } else if data.exists() {
        for entry in fs::read_dir(&data)? {
            let path = entry?.path();
            // Chỉ xóa đúng loại file mà dịch vụ tạo ra, và dấu cứu máy.
            if path.ends_with(RESCUE) || path.extension().is_some_and(|e| e == "qcsnap" || e == "qccfg" || e == "tmp") {
                fs::remove_file(path)?;
            }
        }
        // File lạ trong đó không phải của QCsearch nên được để lại, và không cản việc gỡ phần còn lại.
        if fs::remove_dir(&data).is_err() {
            left.push(format!("Thư mục {} còn file khác nên được giữ lại.", data.display()));
        }
    }
    let folder = program_folder()?;
    if folder.exists() {
        for name in [WINDOW, OLD_DICTIONARY, PICTURES, PROGRAM].into_iter().chain(BAR) {
            remove_program(&folder.join(name))?;
        }
        sweep(&folder)?;
        if fs::remove_dir(&folder).is_err() {
            remove_at_restart(&folder)?;
            left.push(format!("{} sẽ được xóa khi khởi động lại máy.", folder.display()));
        }
    }
    Ok(left)
}

/// Cần quyền admin.
pub fn start() -> io::Result<()> {
    let Some(service) = Service::open(&Service::manager()?)? else {
        return Err(io::Error::from_raw_os_error(ERROR_SERVICE_DOES_NOT_EXIST as i32));
    };
    // Tiến trình vừa chết thì Windows còn tưởng dịch vụ đang chạy trong chốc lát, nên hỏi lại vài lần.
    let started = Instant::now();
    while !service.start()? && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Chạy `program` với quyền admin (Windows sẽ hỏi) và chờ xong. Trả về mã kết thúc.
pub fn run_elevated(program: &Path, parameters: &str) -> io::Result<u32> {
    let (verb, file) = (wide("runas"), wide(&program.to_string_lossy()));
    let parameters = wide(parameters);
    // SAFETY: cấu trúc C toàn số và con trỏ, giá trị 0 là hợp lệ.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_HIDE;
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    check(unsafe { ShellExecuteExW(&mut info) })?;
    let mut code = 0;
    // SAFETY: hProcess hợp lệ nhờ SEE_MASK_NOCLOSEPROCESS, được đóng đúng một lần.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        windows_sys::Win32::Foundation::CloseHandle(info.hProcess);
        check(got)?;
    }
    Ok(code)
}
