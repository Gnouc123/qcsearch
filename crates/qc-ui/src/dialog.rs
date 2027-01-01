//! Cửa sổ Cài đặt. Chỉ giữ các ô và những gì đang chọn; việc áp dụng do `app` làm.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::io;
use std::ptr::{null, null_mut};

use qc_core::protocol::{MAX_EXCLUDED, Scope};
use qc_service::security::wide;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{COLOR_BTNFACE, GetSysColorBrush};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{BST_CHECKED, CheckDlgButton, IsDlgButtonChecked};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW,
    SHGetPathFromIDListW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::com::{Com, take_item};
use crate::draw::{Font, scale};
use crate::hotkey::Hotkey;
use crate::settings::Choices;

pub const CLASS_SUFFIX: &str = ".Settings";

pub const SAVE: i32 = IDOK;
pub const CLOSE: i32 = IDCANCEL;
pub const HOTKEY: i32 = 100;
pub const STARTUP: i32 = 101;
pub const HISTORY: i32 = 104;
pub const RECENT: i32 = 116;
pub const FORGET: i32 = 105;
pub const EXCLUDED: i32 = 106;
pub const ADD: i32 = 107;
pub const REMOVE: i32 = 108;
pub const STATUS: i32 = 109;
pub const TRAY: i32 = 110;
pub const INSIDE: i32 = 111;
pub const WIN: i32 = 113;
pub const WIN_S: i32 = 114;
pub const PICTURES: i32 = 115;
pub const DOCUMENTS: i32 = 120;
pub const START_BUTTON: i32 = 117;
pub const BAR: i32 = 118;
pub const GIVE_BACK: i32 = 119;
/// Ô của ổ `C` là `DRIVE + 'C'`.
pub const DRIVE: i32 = 200;

const WIDTH: i32 = 480;
const MARGIN: i32 = 20;
const DRIVES_PER_ROW: usize = 7;
const DRIVE_WIDTH: i32 = 62;

const STYLE: WINDOW_STYLE = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;

const SAVING: &str = "Đang lưu...";

/// Việc `app` phải làm.
pub enum Command {
    Save(Choices, Option<Scope>),
    Forget,
    /// Trả taskbar Windows ngay.
    GiveBack,
}

/// Những gì đang chọn trên cửa sổ.
struct Form {
    choices: Choices,
    scope: Scope,
    /// Các ổ dịch vụ biết. Trống khi chưa hỏi được.
    drives: Vec<char>,
    status: String,
}

#[derive(Default)]
pub struct Dialog {
    window: Cell<HWND>,
    font: RefCell<Option<Font>>,
    form: RefCell<Option<Form>>,
    /// Đã nhận phạm vi từ dịch vụ từ lúc mở. Sau đó câu trả lời chỉ để báo đã lưu, không ghi đè thứ đang sửa.
    has_scope: Cell<bool>,
}

fn list_text(list: HWND, index: usize) -> String {
    // SAFETY: Windows báo trước độ dài, chưa kể số 0 cuối.
    unsafe {
        let len = SendMessageW(list, LB_GETTEXTLEN, index, 0);
        let mut buf = vec![0u16; usize::try_from(len).unwrap_or(0) + 1];
        SendMessageW(list, LB_GETTEXT, index, buf.as_mut_ptr() as isize);
        String::from_utf16_lossy(&buf[..buf.len() - 1])
    }
}

impl Dialog {
    pub fn window(&self) -> HWND {
        self.window.get()
    }

    pub fn is_open(&self) -> bool {
        !self.window.get().is_null()
    }

    fn item(&self, id: i32) -> HWND {
        // SAFETY: cửa sổ còn sống; mã không có thì trả về rỗng.
        unsafe { GetDlgItem(self.window.get(), id) }
    }

    fn send(&self, id: i32, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        // SAFETY: ô còn sống cùng cửa sổ; con trỏ trong `l`, nếu có, sống hết lời gọi vì SendMessage chờ xong.
        unsafe { SendMessageW(self.item(id), message, w, l) }
    }

    /// Mở cửa sổ, hoặc đưa cửa sổ đang mở lên trước. `proc` nhận `data` qua `GWLP_USERDATA`.
    pub fn open(&self, class: &str, proc: WNDPROC, data: isize, choices: Choices) -> io::Result<()> {
        if self.is_open() {
            // SAFETY: cửa sổ còn sống.
            unsafe { SetForegroundWindow(self.window.get()) };
            return Ok(());
        }
        let class = wide(&format!("{class}{CLASS_SUFFIX}"));
        // SAFETY: các chuỗi kết thúc bằng 0; giá trị trả về được kiểm tra; `data` do bên gọi bảo đảm.
        let window = unsafe {
            let instance = GetModuleHandleW(null());
            let info = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: proc,
                hInstance: instance,
                hIcon: LoadIconW(instance, std::ptr::without_provenance(1)),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            // Lần mở sau thì lớp đã có, lời gọi chỉ báo lỗi.
            RegisterClassExW(&info);
            let title = wide("Cài đặt QCsearch");
            let (x, y) = (CW_USEDEFAULT, CW_USEDEFAULT);
            let ex = WS_EX_CONTROLPARENT;
            let title = title.as_ptr();
            CreateWindowExW(ex, class.as_ptr(), title, STYLE, x, y, 0, 0, null_mut(), null_mut(), instance, null())
        };
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: cửa sổ vừa tạo.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, data) };
        self.window.set(window);
        self.has_scope.set(false);
        *self.form.borrow_mut() =
            Some(Form { choices, scope: Scope::default(), drives: Vec::new(), status: String::new() });
        self.build(true);
        // SAFETY: như trên.
        unsafe {
            ShowWindow(window, SW_SHOWNORMAL);
            SetForegroundWindow(window);
            SetFocus(self.item(HOTKEY));
        }
        Ok(())
    }

    /// Gọi trong WM_DESTROY.
    pub fn closed(&self) {
        // SAFETY: cửa sổ đang bị hủy nhưng còn hợp lệ. Sau bước này không tin nhắn nào dùng `data` nữa.
        unsafe { SetWindowLongPtrW(self.window.get(), GWLP_USERDATA, 0) };
        self.window.set(null_mut());
        *self.form.borrow_mut() = None;
        *self.font.borrow_mut() = None;
    }

    pub fn close(&self) {
        if self.is_open() {
            // SAFETY: cửa sổ do luồng này tạo và chưa bị hủy.
            unsafe { DestroyWindow(self.window.get()) };
        }
    }

    // ----- Tạo các ô -----

    /// Tạo lại mọi ô theo `form`, sau khi mở, khi biết danh sách ổ và khi đổi DPI.
    fn build(&self, center: bool) {
        let window = self.window.get();
        // SAFETY: cửa sổ còn sống; hủy lần lượt các ô con cho đến khi hết.
        let (dpi, focused) = unsafe {
            let focus = GetFocus();
            let focused = if IsChild(window, focus) != 0 { GetDlgCtrlID(focus) } else { 0 };
            loop {
                let child = GetWindow(window, GW_CHILD);
                if child.is_null() || DestroyWindow(child) == 0 {
                    break;
                }
            }
            (GetDpiForWindow(window), focused)
        };
        let old = self.font.replace(Some(Font::new("Segoe UI", 12, dpi)));
        drop(old);
        let guard = self.form.borrow();
        let Some(form) = guard.as_ref() else { return };
        let (inner, half) = (WIDTH - 2 * MARGIN, 200);
        let add = |class: &str, text: &str, style: u32, id: i32, [x, y, w, h]: [i32; 4]| {
            let style = WS_CHILD | WS_VISIBLE | style;
            let px = |n| scale(n, dpi);
            // Khung của danh sách phải là viền nổi giống ô nhập của Windows.
            let ex = if class == "LISTBOX" { WS_EX_CLIENTEDGE } else { 0 };
            // SAFETY: các chuỗi kết thúc bằng 0; cửa sổ cha còn sống; font sống đến lần tạo lại sau.
            unsafe {
                let item = CreateWindowExW(
                    ex,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    style,
                    px(x),
                    px(y),
                    px(w),
                    px(h),
                    window,
                    std::ptr::without_provenance_mut(id as usize),
                    GetModuleHandleW(null()),
                    null(),
                );
                if let Some(font) = &*self.font.borrow() {
                    SendMessageW(item, WM_SETFONT, font.raw() as usize, 1);
                }
                item
            }
        };
        let label = |text: &str, y: i32| add("STATIC", text, 0, -1, [MARGIN, y, inner, 18]);
        // Nhãn không được lấn sang ô chọn cùng hàng: Windows sẽ vẽ nhãn đè lên ô đó.
        let name = |text: &str, y: i32| add("STATIC", text, 0, -1, [MARGIN, y + 3, half - 10, 18]);
        let check = |text: &str, id: i32, on: bool, area: [i32; 4]| {
            add("BUTTON", text, WS_TABSTOP | BS_AUTOCHECKBOX as u32, id, area);
            // SAFETY: cửa sổ còn sống.
            unsafe { CheckDlgButton(window, id, if on { BST_CHECKED } else { 0 }) };
        };
        let button = |text: &str, id: i32, area: [i32; 4]| {
            let kind = if id == SAVE { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
            add("BUTTON", text, WS_TABSTOP | kind as u32, id, area);
        };
        let choose = |id: i32, names: &[&str], chosen: usize, y: i32| {
            add("COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32, id, [half + MARGIN, y, 240, 200]);
            for name in names {
                self.send(id, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
            }
            self.send(id, CB_SETCURSEL, chosen, 0);
        };
        let c = &form.choices;

        let mut y = 18;
        name("Phím mở QCsearch", y);
        choose(HOTKEY, &Hotkey::ALL.map(Hotkey::name), position(&Hotkey::ALL, &c.hotkey), y);
        y += 32;
        let win = "Phím Windows mở menu Start của QCsearch (menu của Windows: Ctrl+Esc)";
        check(win, WIN, c.win, [MARGIN, y, inner, 20]);
        y += 24;
        check("Nút Start mở menu Start của QCsearch", START_BUTTON, c.start_button, [MARGIN, y, inner, 20]);
        y += 24;
        check("Win+S cũng mở QCsearch", WIN_S, c.win_s, [MARGIN, y, inner, 20]);
        y += 24;
        check("Dùng thanh QCsearch thay taskbar Windows", BAR, c.bar, [MARGIN, y, inner - 160, 20]);
        button("Trả taskbar Windows", GIVE_BACK, [WIDTH - MARGIN - 150, y - 4, 150, 28]);
        y += 32;
        check("Tự chạy khi mở máy", STARTUP, c.startup, [MARGIN, y, inner, 20]);
        y += 24;
        check("Hiện biểu tượng cạnh đồng hồ", TRAY, c.tray, [MARGIN, y, inner, 20]);
        y += 24;
        check("Mục Tất cả: tìm luôn chữ bên trong file", INSIDE, c.inside, [MARGIN, y, inner, 20]);
        y += 24;
        check("Đọc chữ trong ảnh và PDF quét (làm lúc máy rảnh)", PICTURES, c.pictures, [MARGIN, y, inner, 20]);
        y += 24;
        let documents = "Nhớ sẵn chữ trong tài liệu để tìm nhanh (tắt thì xóa phần đã nhớ)";
        check(documents, DOCUMENTS, c.documents, [MARGIN, y, inner, 20]);
        y += 34;

        label("Ổ được tìm", y);
        y += 22;
        if form.drives.is_empty() {
            label("Dịch vụ tìm file chưa chạy nên chưa đổi được phần này.", y);
            y += 24;
        }
        for (i, letter) in form.drives.iter().enumerate() {
            let (column, row) = ((i % DRIVES_PER_ROW) as i32, (i / DRIVES_PER_ROW) as i32);
            let area = [MARGIN + column * DRIVE_WIDTH, y + row * 24, DRIVE_WIDTH - 6, 20];
            check(&format!("{letter}:"), DRIVE + *letter as i32, !form.scope.off.contains(letter), area);
        }
        y += form.drives.len().div_ceil(DRIVES_PER_ROW) as i32 * 24 + 12;

        label("Thư mục loại trừ (không hiện file bên trong)", y);
        y += 22;
        let list_style = WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32;
        add("LISTBOX", "", list_style, EXCLUDED, [MARGIN, y, inner - 100, 84]);
        for folder in &form.scope.excluded {
            self.send(EXCLUDED, LB_ADDSTRING, 0, wide(folder).as_ptr() as isize);
        }
        button("Thêm...", ADD, [WIDTH - MARGIN - 90, y, 90, 28]);
        button("Bỏ", REMOVE, [WIDTH - MARGIN - 90, y + 34, 90, 28]);
        y += 98;

        check("Ghi lịch sử", HISTORY, c.history, [MARGIN, y + 4, 200, 20]);
        button("Xóa hết lịch sử...", FORGET, [WIDTH - MARGIN - 150, y, 150, 28]);
        y += 32;
        let recent = "Khi chưa gõ: hiện file, ứng dụng mở gần đây (cần ghi lịch sử)";
        check(recent, RECENT, c.recent, [MARGIN, y, inner, 20]);
        y += 38;

        add("STATIC", &form.status, 0, STATUS, [MARGIN, y + 6, inner - 200, 32]);
        button("Lưu", SAVE, [WIDTH - MARGIN - 190, y, 90, 30]);
        button("Đóng", CLOSE, [WIDTH - MARGIN - 90, y, 90, 30]);
        y += 48;

        let known = i32::from(!form.drives.is_empty());
        // Đổi chỗ cửa sổ có thể làm đổi độ phóng, khi đó hàm này được gọi lại từ bên trong.
        drop(guard);
        let mut r = RECT { left: 0, top: 0, right: scale(WIDTH, dpi), bottom: scale(y, dpi) };
        // SAFETY: cửa sổ và các ô còn sống; `r` là nơi nhận.
        unsafe {
            for id in [EXCLUDED, ADD, REMOVE] {
                EnableWindow(self.item(id), known);
            }
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, WS_EX_CONTROLPARENT, dpi);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let screen = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (x, y) = (((screen.0 - w) / 2).max(0), ((screen.1 - h) / 2).max(0));
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | if center { 0 } else { SWP_NOMOVE };
            SetWindowPos(window, null_mut(), x, y, w, h, flags);
            if focused > 0 {
                SetFocus(self.item(focused));
            }
        }
    }

    /// Chép những gì đang chọn từ các ô vào `form`.
    fn read(&self) {
        let mut form = self.form.borrow_mut();
        let Some(form) = form.as_mut() else { return };
        // SAFETY: cửa sổ còn sống; mã không có thì trả về 0.
        let on = |id| unsafe { IsDlgButtonChecked(self.window.get(), id) == BST_CHECKED };
        let chosen = |id| usize::try_from(self.send(id, CB_GETCURSEL, 0, 0)).unwrap_or(0);
        form.choices = Choices {
            hotkey: Hotkey::ALL.get(chosen(HOTKEY)).copied().unwrap_or(form.choices.hotkey),
            startup: on(STARTUP),
            history: on(HISTORY),
            recent: on(RECENT),
            tray: on(TRAY),
            inside: on(INSIDE),
            pictures: on(PICTURES),
            documents: on(DOCUMENTS),
            win: on(WIN),
            win_s: on(WIN_S),
            start_button: on(START_BUTTON),
            start_way: form.choices.start_way,
            bar: on(BAR),
        };
        if !form.drives.is_empty() {
            let known = form.drives.clone();
            // Ổ đang không gắn vào máy vẫn giữ lựa chọn cũ.
            form.scope.off.retain(|d| !known.contains(d));
            form.scope.off.extend(known.iter().filter(|d| !on(DRIVE + **d as i32)));
            let count = usize::try_from(self.send(EXCLUDED, LB_GETCOUNT, 0, 0)).unwrap_or(0);
            form.scope.excluded = (0..count).map(|i| list_text(self.item(EXCLUDED), i)).collect();
        }
    }

    // ----- Tin từ dịch vụ -----

    /// Phạm vi dịch vụ vừa trả về.
    pub fn scope(&self, scope: Scope, problem: &str) {
        if self.has_scope.replace(true) {
            if !problem.is_empty() {
                self.say(&format!("Chưa ghi lại được phần ổ đĩa: {problem}"));
            } else if self.is_saving() {
                self.say("Đã lưu.");
            }
            return;
        }
        self.read();
        if let Some(f) = &mut *self.form.borrow_mut() {
            f.scope = scope;
        }
        self.build(false);
    }

    /// Các ổ dịch vụ biết.
    pub fn drives(&self, drives: Vec<char>) {
        let same = self.form.borrow().as_ref().is_none_or(|f| f.drives == drives);
        if same || !self.has_scope.get() {
            return;
        }
        self.read();
        if let Some(f) = &mut *self.form.borrow_mut() {
            f.drives = drives;
        }
        self.build(false);
    }

    /// Dịch vụ không còn trả lời: hỏi lại từ đầu khi nối được.
    pub fn lost(&self) {
        if self.is_saving() {
            self.say("Chưa lưu được phần ổ đĩa vì dịch vụ vừa dừng.");
        }
        self.drives(Vec::new());
        self.has_scope.set(false);
    }

    /// Báo đang chờ dịch vụ nhận phạm vi mới.
    pub fn saving(&self) {
        self.say(SAVING);
    }

    fn is_saving(&self) -> bool {
        self.form.borrow().as_ref().is_some_and(|f| f.status == SAVING)
    }

    /// Dòng chữ nhỏ cạnh nút Lưu.
    pub fn say(&self, text: &str) {
        if let Some(f) = &mut *self.form.borrow_mut() {
            text.clone_into(&mut f.status);
        }
        // SAFETY: chuỗi kết thúc bằng 0; ô còn sống cùng cửa sổ.
        unsafe { SetWindowTextW(self.item(STATUS), wide(text).as_ptr()) };
    }

    /// Cửa sổ sang màn hình có độ phóng khác; `(x, y)` là chỗ Windows đề nghị.
    pub fn rescale(&self, (x, y): (i32, i32)) {
        self.read();
        // SAFETY: cửa sổ còn sống.
        unsafe {
            SetWindowPos(self.window.get(), null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.build(false);
    }

    // ----- Nút -----

    pub fn command(&self, id: i32) -> Option<Command> {
        match id {
            SAVE => {
                self.read();
                let form = self.form.borrow();
                let form = form.as_ref()?;
                return Some(Command::Save(form.choices, (!form.drives.is_empty()).then(|| form.scope.clone())));
            }
            CLOSE => self.close(),
            FORGET => return Some(Command::Forget),
            GIVE_BACK => {
                // SAFETY: cửa sổ còn sống.
                unsafe { CheckDlgButton(self.window.get(), BAR, 0) };
                return Some(Command::GiveBack);
            }
            ADD => self.add_folder(),
            REMOVE => {
                if let Ok(i) = usize::try_from(self.send(EXCLUDED, LB_GETCURSEL, 0, 0)) {
                    self.send(EXCLUDED, LB_DELETESTRING, i, 0);
                }
            }
            _ => {}
        }
        None
    }

    fn add_folder(&self) {
        let Some(folder) = pick_folder(self.window.get(), "Chọn thư mục không muốn thấy trong kết quả")
        else {
            return;
        };
        let count = usize::try_from(self.send(EXCLUDED, LB_GETCOUNT, 0, 0)).unwrap_or(0);
        if (0..count).any(|i| list_text(self.item(EXCLUDED), i).eq_ignore_ascii_case(&folder)) {
            return;
        }
        if count >= MAX_EXCLUDED {
            return self.say("Danh sách loại trừ đã đầy.");
        }
        let at = self.send(EXCLUDED, LB_ADDSTRING, 0, wide(&folder).as_ptr() as isize);
        self.send(EXCLUDED, LB_SETCURSEL, at as usize, 0);
    }
}

fn position<T: PartialEq>(all: &[T], one: &T) -> usize {
    all.iter().position(|x| x == one).unwrap_or(0)
}

/// Hộp chọn thư mục của Windows. `None` nếu bấm Hủy hoặc chọn nơi không phải thư mục trên ổ đĩa.
pub fn pick_folder(owner: HWND, title: &str) -> Option<String> {
    let _com = Com::start();
    let title = wide(title);
    let info = BROWSEINFOW {
        hwndOwner: owner,
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
        ..Default::default()
    };
    let mut path = [0u16; 260];
    // SAFETY: tiêu đề kết thúc bằng 0 và sống hết lời gọi; mục trả về được trả lại đúng một lần; `path` đủ
    // 260 phần tử như hàm yêu cầu.
    let found = unsafe {
        let item = take_item(SHBrowseForFolderW(&info))?;
        SHGetPathFromIDListW(item.raw(), path.as_mut_ptr()) != 0
    };
    let len = path.iter().position(|u| *u == 0)?;
    let path = String::from_utf16_lossy(&path[..len]);
    // Chỉ thư mục trên ổ có chữ cái mới có trong chỉ mục.
    (found && path.as_bytes().get(1) == Some(&b':')).then_some(path)
}
