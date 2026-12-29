//! Cửa sổ hướng dẫn từng bước, ô "Menu thử" và file kết quả.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{FILETIME, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::{ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::area::menu_corner;
use crate::catcher::{CLICKED, Catcher};
use crate::report::{LAST, Report, STEPS, TWO_MONITORS, Verdict, Way, answer_last};
use crate::sys::*;

pub const PANEL_CLASS: &str = "ThuNutStart.HuongDan";
pub const MENU_CLASS: &str = "ThuNutStart.Menu";
/// Tham số của tiến trình hỏi câu cuối, sau khi file thử đã đóng.
pub const ASK_LAST: &str = "--hoi-cau-cuoi";
pub const FILE_NAME: &str = "ket-qua-thu-nut-start.txt";

pub const PASS: i32 = 10;
pub const FAIL: i32 = 11;
pub const SKIP: i32 = 12;
pub const BACK: i32 = 13;
pub const USE_COVER: i32 = 14;
pub const USE_MOUSE: i32 = 15;
pub const MEASURE: i32 = 16;
pub const OPEN_FILE: i32 = 17;
pub const TITLE: i32 = 20;
pub const HOW: i32 = 21;
pub const COUNT: i32 = 22;

const TITLE_TEXT: &str = "Thử nút Start";
const MEASURE_TIMER: usize = 1;
const MEASURE_TIME: Duration = Duration::from_secs(30);
const MENU_SIZE: (i32, i32) = (300, 150);
/// Mã phím không gắn với chức năng nào. Vừa gửi phím thì Windows mới cho đưa cửa sổ của mình lên trước.
const NOTHING: u16 = 0xE8;

/// Mã ô, lớp, chữ, kiểu thêm, và khung ở độ phóng 100%.
type Item = (i32, &'static str, &'static str, u32, [i32; 4]);
const ITEMS: [Item; 11] = [
    (TITLE, "STATIC", "", 0, [20, 16, 560, 26]),
    (HOW, "STATIC", "", 0, [20, 50, 560, 230]),
    (COUNT, "STATIC", "", 0, [20, 288, 560, 22]),
    (PASS, "BUTTON", "Đạt", WS_TABSTOP, [20, 318, 130, 34]),
    (FAIL, "BUTTON", "Hỏng", WS_TABSTOP, [160, 318, 130, 34]),
    (SKIP, "BUTTON", "Bỏ qua", WS_TABSTOP, [300, 318, 130, 34]),
    (BACK, "BUTTON", "Mục trước", WS_TABSTOP, [450, 318, 130, 34]),
    (USE_COVER, "BUTTON", "Cách 1: ô đè lên nút", WS_TABSTOP | WS_GROUP | RADIO, [20, 374, 170, 24]),
    (USE_MOUSE, "BUTTON", "Cách 2: nghe chuột", RADIO, [200, 374, 160, 24]),
    (MEASURE, "BUTTON", "Đo tốn máy (30 giây)", WS_TABSTOP | WS_GROUP, [20, 408, 200, 30]),
    (OPEN_FILE, "BUTTON", "Mở file kết quả", WS_TABSTOP, [230, 408, 160, 30]),
];
const RADIO: u32 = BS_AUTORADIOBUTTON as u32;
const PANEL_SIZE: (i32, i32) = (600, 454);

struct App {
    panel: HWND,
    menu: HWND,
    catcher: Option<Catcher>,
    way: Way,
    step: usize,
    /// Số cú bấm nút Start bắt được ở mục đang làm.
    clicks: u32,
    report: Report,
    file: PathBuf,
    log: Vec<String>,
    started: Instant,
    /// Lúc bắt đầu đo và thời gian CPU đã dùng tới lúc đó.
    measuring: Option<(Instant, Duration)>,
    /// "Menu thử" vừa tự ẩn vì mất tiêu điểm.
    menu_lost_focus: Option<Instant>,
    fonts: [HFONT; 2],
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Chạy một việc với `App`. Không được gọi hàm Windows có thể gọi ngược lại cửa sổ này trong lúc đó.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() -> io::Result<()> {
    let panel =
        create_window(PANEL_CLASS, panel_proc, TITLE_TEXT, WS_OVERLAPPEDWINDOW & !WS_THICKFRAME & !WS_MAXIMIZEBOX, 0)?;
    let menu =
        create_window(MENU_CLASS, menu_proc, "Menu thử", WS_POPUP | WS_BORDER, WS_EX_TOPMOST | WS_EX_TOOLWINDOW)?;
    for (id, class, text, style, _) in ITEMS {
        create_item(panel, id, class, text, style)?;
    }
    let catcher = Catcher::start(panel, Way::Cover)?;
    APP.set(Some(App {
        panel,
        menu,
        catcher: Some(catcher),
        way: Way::Cover,
        step: 0,
        clicks: 0,
        report: Report::new(describe_machine()),
        file: result_file(),
        log: Vec::new(),
        started: Instant::now(),
        measuring: None,
        menu_lost_focus: None,
        fonts: [null_mut(); 2],
    }));
    layout(panel, true);
    show_step(panel);
    // SAFETY: vòng nhận tin thường của luồng giao diện.
    unsafe {
        ShowWindow(panel, SW_SHOW);
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(panel, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    // Bỏ `App` là dừng luồng bắt cú bấm, nút Start trở về của Windows.
    drop(APP.take());
    Ok(())
}

type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn create_window(class: &str, proc: Proc, title: &str, style: u32, extra: u32) -> io::Result<HWND> {
    let (class, title) = (wide(class), wide(title));
    // SAFETY: các chuỗi sống hết lời gọi; hàm cửa sổ đúng kiểu và sống suốt chương trình.
    let window = unsafe {
        let instance = GetModuleHandleW(null_mut());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        CreateWindowExW(
            extra,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    if window.is_null() { Err(io::Error::last_os_error()) } else { Ok(window) }
}

fn create_item(panel: HWND, id: i32, class: &str, text: &str, style: u32) -> io::Result<()> {
    let (class, text) = (wide(class), wide(text));
    // SAFETY: các chuỗi sống hết lời gọi; với cửa sổ con, tham số menu là mã ô.
    let item = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            panel,
            id as usize as HMENU,
            GetModuleHandleW(null_mut()),
            null_mut(),
        )
    };
    if item.is_null() { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn scale(window: HWND) -> impl Fn(i32) -> i32 {
    // SAFETY: handle sai thì trả về 0.
    let dpi = unsafe { GetDpiForWindow(window) }.max(96) as i32;
    move |n| n * dpi / 96
}

fn font(height: i32, weight: u32) -> HFONT {
    let name = wide("Segoe UI");
    // SAFETY: tên phông kết thúc bằng 0.
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(CLEARTYPE_QUALITY),
            0,
            name.as_ptr(),
        )
    }
}

/// Đặt cỡ cửa sổ, phông chữ và các ô theo độ phóng của màn hình.
fn layout(panel: HWND, center: bool) {
    let s = scale(panel);
    let fonts = [font(s(14), FW_NORMAL), font(s(18), FW_SEMIBOLD)];
    let old = with(|a| std::mem::replace(&mut a.fonts, fonts));
    let mut r = RECT { left: 0, top: 0, right: s(PANEL_SIZE.0), bottom: s(PANEL_SIZE.1) };
    // SAFETY: các handle do chương trình này tạo; `r` là nơi nhận.
    unsafe {
        let style = GetWindowLongPtrW(panel, GWL_STYLE) as u32;
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, s(96) as u32);
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        let m = monitor_of(panel);
        let at = (m.left + (m.width() - width) / 2, m.top + (m.height() - height) / 2);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | if center { 0 } else { SWP_NOMOVE };
        SetWindowPos(panel, null_mut(), at.0, at.1, width, height, flags);
        for (id, _, _, _, [x, y, w, h]) in ITEMS {
            let item = GetDlgItem(panel, id);
            MoveWindow(item, s(x), s(y), s(w), s(h), 1);
            SendMessageW(item, WM_SETFONT, fonts[usize::from(id == TITLE)] as usize, 1);
        }
        for f in old.into_iter().flatten().filter(|f| !f.is_null()) {
            DeleteObject(f);
        }
    }
}

fn set_text(panel: HWND, id: i32, text: &str) {
    // Ô STATIC cần xuống dòng kiểu Windows; ký tự & sẽ thành gạch chân nên phải nhân đôi.
    let text = wide(&text.replace('\n', "\r\n").replace('&', "&&"));
    // SAFETY: chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { SetDlgItemTextW(panel, id, text.as_ptr()) };
}

fn show_step(panel: HWND) {
    let Some((way, step, verdict)) = with(|a| (a.way, a.step, a.report.get(a.way, a.step))) else { return };
    let s = &STEPS[step];
    let required = if s.required { " (bắt buộc)" } else { "" };
    let before = verdict.map(|v| format!(" - đã ghi: {}", v.name())).unwrap_or_default();
    set_text(panel, TITLE, &format!("{}/{}. {}{required}{before}", step + 1, STEPS.len(), s.title));
    set_text(panel, HOW, s.how);
    set_text(panel, PASS, if step == LAST { "Đóng file thử" } else { "Đạt" });
    show_count(panel);
    // SAFETY: các ô do chương trình này tạo.
    unsafe {
        EnableWindow(GetDlgItem(panel, FAIL), (step != LAST).into());
        EnableWindow(GetDlgItem(panel, SKIP), (step != LAST).into());
        EnableWindow(GetDlgItem(panel, BACK), (step != 0).into());
        for (id, w) in [(USE_COVER, Way::Cover), (USE_MOUSE, Way::Mouse)] {
            SendDlgItemMessageW(panel, id, BM_SETCHECK, usize::from(w == way), 0);
        }
        // Nút đang có tiêu điểm mà bị khóa thì bàn phím không bấm được gì nữa.
        if GetForegroundWindow() == panel {
            SetFocus(GetDlgItem(panel, PASS));
        }
    }
}

fn show_count(panel: HWND) {
    let Some(clicks) = with(|a| a.clicks) else { return };
    set_text(panel, COUNT, &format!("Đã bắt được {clicks} cú bấm nút Start ở mục này."));
}

fn note(text: String) {
    with(|a| {
        a.drain_log();
        let line = format!("{:.1} giây: {text}", a.started.elapsed().as_secs_f32());
        a.log.push(line);
    });
}

impl App {
    /// Lấy nhật ký của luồng bắt cú bấm. Giờ ghi là lúc lấy, đủ để biết thứ tự.
    fn drain_log(&mut self) {
        let at = self.started.elapsed().as_secs_f32();
        let lines: Vec<_> = self.catcher.iter().flat_map(|c| c.log.try_iter()).collect();
        self.log.extend(lines.into_iter().map(|l| format!("{at:.1} giây: [bắt nút] {l}")));
    }

    fn save(&mut self) -> io::Result<()> {
        self.drain_log();
        std::fs::write(&self.file, self.report.text(&self.log))
    }
}

fn save(panel: HWND) {
    if let Some(Err(e)) = with(App::save) {
        message(panel, &format!("Không ghi được file kết quả: {e}"), MB_ICONWARNING);
    }
}

fn message(owner: HWND, text: &str, kind: u32) -> i32 {
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide(TITLE_TEXT).as_ptr(), kind) }
}

/// Cạnh file exe. Không ghi được ở đó (chạy thẳng trong file nén, thư mục chỉ đọc) thì dùng thư mục tạm.
fn result_file() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(FILE_NAME)));
    let can_write = |p: &PathBuf| std::fs::OpenOptions::new().append(true).create(true).open(p).is_ok();
    beside.filter(can_write).unwrap_or_else(|| std::env::temp_dir().join(FILE_NAME))
}

fn describe_machine() -> Vec<String> {
    let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    // SAFETY: `data` đã khai đúng cỡ; hàm còn lại không nhận con trỏ.
    let (state, monitors) = unsafe { (SHAppBarMessage(ABM_GETSTATE, &mut data), GetSystemMetrics(SM_CMONITORS)) };
    let mut lines = vec![
        format!("Windows: {}", windows_version()),
        format!("Số màn hình: {monitors}"),
        format!("Taskbar tự ẩn: {}", if state as u32 & ABS_AUTOHIDE != 0 { "có" } else { "không" }),
    ];
    for b in start_buttons() {
        let bar = taskbar_of(b);
        // SAFETY: handle sai thì trả về 0.
        let dpi = unsafe { GetDpiForWindow(bar) };
        let (area, at, monitor) = (area_of(b), area_of(bar), monitor_of(bar));
        lines.push(format!("Nút Start {area:?}, taskbar {at:?}, màn hình {monitor:?}, DPI {dpi}"));
    }
    lines
}

/// Người dùng bấm nút Start: hiện hoặc ẩn "Menu thử".
fn clicked(button: HWND) {
    let Some((panel, menu, clicks, lost)) = with(|a| {
        a.clicks += 1;
        (a.panel, a.menu, a.clicks, a.menu_lost_focus.take())
    }) else {
        return;
    };
    show_count(panel);
    if is_visible(menu) {
        // SAFETY: cửa sổ do chương trình này tạo.
        unsafe { ShowWindow(menu, SW_HIDE) };
        note(format!("Bấm lần {clicks}: ẩn menu thử"));
        return;
    }
    if lost.is_some_and(|at| at.elapsed() < Duration::from_millis(400)) {
        note("LƯU Ý: cú bấm làm menu thử mất tiêu điểm và tự ẩn trước, nên bấm lại sẽ hiện thay vì ẩn".into());
    }
    let taskbar = taskbar_of(button);
    let monitor = monitor_of(taskbar);
    // Đưa sang màn hình của nút trước, để độ phóng đọc được là của màn hình đó.
    // SAFETY: cửa sổ do chương trình này tạo.
    let front = unsafe {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        SetWindowPos(menu, null_mut(), monitor.left, monitor.top, 0, 0, flags);
        let s = scale(menu);
        let (width, height) = (s(MENU_SIZE.0), s(MENU_SIZE.1));
        let (x, y) = menu_corner(&area_of(button), &area_of(taskbar), &monitor, width, height);
        SetWindowPos(menu, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(menu, null_mut(), 1);
        if SetForegroundWindow(menu) == 0 {
            press(&[NOTHING]);
            SetForegroundWindow(menu);
        }
        GetForegroundWindow() == menu
    };
    let focus = if front { "nhận được phím" } else { "KHÔNG nhận được phím" };
    note(format!("Bấm lần {clicks}: hiện menu thử, {focus}"));
}

fn judge(panel: HWND, verdict: Verdict) {
    let Some((way, step)) = with(|a| {
        a.report.set(a.way, a.step, verdict);
        (a.way, a.step)
    }) else {
        return;
    };
    note(format!("{}, mục {}: {}", way.name(), step + 1, verdict.name()));
    save(panel);
    if verdict == Verdict::Fail && STEPS[step].required && way == Way::Cover {
        let text = "Mục này bắt buộc nên cách 1 không dùng được.\n\nChuyển sang cách 2 và thử lại từ mục 1?";
        if message(panel, text, MB_YESNO | MB_ICONQUESTION) == IDYES {
            use_way(panel, Way::Mouse);
            return;
        }
    }
    move_to(panel, step + 1);
}

fn move_to(panel: HWND, step: usize) {
    with(|a| (a.step, a.clicks) = (step.min(LAST), 0));
    // SAFETY: không nhận tham số.
    if step == TWO_MONITORS && unsafe { GetSystemMetrics(SM_CMONITORS) } < 2 {
        with(|a| a.report.get(a.way, step).is_none().then(|| a.report.set(a.way, step, Verdict::Skip)));
    }
    show_step(panel);
}

fn use_way(panel: HWND, way: Way) {
    let changed = with(|a| {
        let changed = a.way != way;
        a.way = way;
        // Đang đo mà đổi cách thì số đo không còn nghĩa.
        a.measuring = a.measuring.take().filter(|_| !changed);
        if let Some(c) = a.catcher.as_ref().filter(|_| changed) {
            c.use_way(way);
        }
        changed
    });
    if changed == Some(true) {
        move_to(panel, 0);
        end_measure_button(panel);
    }
}

/// Thời gian CPU tiến trình này đã dùng.
fn cpu_time() -> Duration {
    let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: bốn nơi nhận đúng kiểu.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut ended, &mut kernel, &mut user) };
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
}

fn measure(panel: HWND) {
    with(|a| a.measuring = Some((Instant::now(), cpu_time())));
    set_text(panel, MEASURE, "Đang đo, di chuột liên tục...");
    // SAFETY: hẹn giờ của chính cửa sổ này, chỉ chạy một lần.
    unsafe {
        EnableWindow(GetDlgItem(panel, MEASURE), 0);
        SetTimer(panel, MEASURE_TIMER, MEASURE_TIME.as_millis() as u32, None);
    }
}

fn end_measure_button(panel: HWND) {
    set_text(panel, MEASURE, "Đo tốn máy (30 giây)");
    // SAFETY: các handle do chương trình này tạo.
    unsafe {
        KillTimer(panel, MEASURE_TIMER);
        EnableWindow(GetDlgItem(panel, MEASURE), 1);
    }
}

fn end_measure(panel: HWND) {
    end_measure_button(panel);
    let Some(Some((way, wall, cpu))) =
        with(|a| a.measuring.take().map(|(at, cpu)| (a.way, at.elapsed(), cpu_time().saturating_sub(cpu))))
    else {
        return;
    };
    let one_core = cpu.as_secs_f64() / wall.as_secs_f64() * 100.0;
    let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
    let text = format!("dùng {:.2}% máy ({one_core:.2}% của một luồng CPU)", one_core / cores).replace('.', ",");
    note(format!("Đo 30 giây, {}: {text}", way.name()));
    save(panel);
    message(panel, &format!("{}: {text}.\n\nĐã ghi vào file kết quả.", way.name()), MB_ICONINFORMATION);
}

fn open_file(path: &Path) {
    let path = wide(&path.to_string_lossy());
    // SAFETY: các chuỗi kết thúc bằng 0 và sống hết lời gọi.
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), path.as_ptr(), null_mut(), null_mut(), SW_SHOWNORMAL) };
}

/// Nhả nút Start rồi tắt; tiến trình mới hỏi câu cuối khi không còn gì đè lên nút.
fn finish(panel: HWND) {
    note("Đóng file thử".into());
    save(panel);
    let Some((way, file, catcher)) = with(|a| (a.way, a.file.clone(), a.catcher.take())) else { return };
    drop(catcher);
    let asked = std::env::current_exe()
        .and_then(|exe| Command::new(exe).arg(ASK_LAST).arg((way as usize).to_string()).arg(&file).spawn());
    if asked.is_err() {
        let text = "Đã nhả nút Start. Bấm thử nút Start: menu của Windows có hiện không? Hãy nhắn câu trả lời cho AI.";
        message(panel, text, MB_ICONINFORMATION);
    }
    // SAFETY: cửa sổ do chương trình này tạo.
    unsafe { DestroyWindow(panel) };
}

/// Phần chạy sau khi file thử đã đóng.
pub fn ask_last(way: &str, file: &Path) -> io::Result<()> {
    let way = if way == "1" { Way::Mouse } else { Way::Cover };
    let text = "File thử đã đóng.\n\nBấm nút Start: menu Start của Windows có hiện như trước không?";
    let kind = MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND;
    let verdict = if message(null_mut(), text, kind) == IDYES { Verdict::Pass } else { Verdict::Fail };
    let text = answer_last(&std::fs::read_to_string(file).unwrap_or_default(), way, verdict);
    std::fs::write(file, text)?;
    let text = format!("Xong, cảm ơn bạn. Hãy gửi file này cho AI:\n\n{}\n\nMở file ra xem?", file.display());
    if message(null_mut(), &text, MB_YESNO | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) == IDYES {
        open_file(file);
    }
    Ok(())
}

fn command(panel: HWND, id: i32) {
    let step = with(|a| a.step).unwrap_or_default();
    match id {
        PASS if step == LAST => finish(panel),
        PASS => judge(panel, Verdict::Pass),
        FAIL => judge(panel, Verdict::Fail),
        SKIP => judge(panel, Verdict::Skip),
        BACK => move_to(panel, step.saturating_sub(1)),
        USE_COVER => use_way(panel, Way::Cover),
        USE_MOUSE => use_way(panel, Way::Mouse),
        MEASURE => measure(panel),
        OPEN_FILE => {
            save(panel);
            if let Some(file) = with(|a| a.file.clone()) {
                open_file(&file);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn panel_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        CLICKED => clicked(wparam as HWND),
        // Từ cao bằng 0 là bấm nút, không phải đổi tiêu điểm.
        WM_COMMAND if wparam >> 16 == 0 => command(window, wparam as i32),
        WM_TIMER if wparam == MEASURE_TIMER => end_measure(window),
        WM_CTLCOLORSTATIC => {
            // SAFETY: Windows đưa handle vẽ của ô trong `wparam`.
            return unsafe {
                SetBkMode(wparam as HDC, TRANSPARENT as i32);
                GetSysColorBrush(COLOR_WINDOW) as LRESULT
            };
        }
        WM_DPICHANGED => layout(window, false),
        WM_CLOSE => {
            // Đóng giữa chừng vẫn giữ phần đã thử.
            let tried = with(|a| Way::ALL.iter().any(|w| (0..STEPS.len()).any(|i| a.report.get(*w, i).is_some())));
            if tried == Some(true) {
                save(window);
            }
            // SAFETY: cửa sổ do chương trình này tạo.
            unsafe { DestroyWindow(window) };
        }
        // SAFETY: không nhận con trỏ.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

unsafe extern "system" fn menu_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_ACTIVATE if wparam & 0xFFFF == WA_INACTIVE as usize => {
            if is_visible(window) {
                // Như menu Start thật: bấm ra chỗ khác thì ẩn.
                // SAFETY: cửa sổ do chương trình này tạo.
                unsafe { ShowWindow(window, SW_HIDE) };
                with(|a| a.menu_lost_focus = Some(Instant::now()));
            }
        }
        WM_PAINT => {
            let clicks = with(|a| a.clicks).unwrap_or_default();
            let s = scale(window);
            let mut text = wide(&format!("Menu thử\n\nLần bấm thứ {clicks}\n\nBấm nút Start lần nữa để đóng"));
            // SAFETY: vẽ giữa BeginPaint và EndPaint; phông được trả lại sau khi bỏ chọn.
            unsafe {
                let mut p = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut p);
                let f = font(s(16), FW_NORMAL);
                let old = SelectObject(dc, f);
                let mut r = RECT::default();
                GetClientRect(window, &mut r);
                (r.left, r.top) = (s(18), s(16));
                DrawTextW(dc, text.as_mut_ptr(), -1, &mut r, DT_LEFT | DT_NOPREFIX);
                SelectObject(dc, old);
                DeleteObject(f);
                EndPaint(window, &p);
            }
        }
        // SAFETY: chuyển nguyên các tham số Windows đưa.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}
