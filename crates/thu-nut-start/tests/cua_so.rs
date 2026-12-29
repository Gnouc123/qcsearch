//! Chạy file thử với một taskbar giả, vì Wine không có nút Start như Windows 10.
//! `cargo test --target x86_64-pc-windows-gnu -p thu-nut-start --test cua_so -- --ignored --test-threads 1`
#![cfg(windows)]
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::{Duration, Instant};

use thu_nut_start::catcher::COVER_CLASS;
use thu_nut_start::panel::*;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Số lần nút Start giả nhận được chuột trái: khác 0 là menu của Windows đã mở.
static LEAKED: AtomicU32 = AtomicU32::new(0);
/// Số lần cửa sổ toàn màn hình nhận được chuột trái.
static GAME: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn counted(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if m == WM_LBUTTONDOWN {
        let mut name = [0u16; 32];
        // SAFETY: bộ đệm dài đúng như đã báo.
        let n = unsafe { GetClassNameW(w, name.as_mut_ptr(), 32) } as usize;
        match String::from_utf16_lossy(&name[..n]).as_str() {
            "Start" => &LEAKED,
            "Game" => &GAME,
            _ => return 0,
        }
        .fetch_add(1, SeqCst);
        return 0;
    }
    // SAFETY: chuyển nguyên tham số.
    unsafe { DefWindowProcW(w, m, a, b) }
}

fn register(class: &str) {
    // SAFETY: tên lớp sống hết lời gọi.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(counted),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: wide(class).as_ptr(),
            hbrBackground: 13 as _,
            ..Default::default()
        });
    }
}

fn create(class: &str, style: u32, extra: u32, [x, y, w, h]: [i32; 4], parent: HWND) -> HWND {
    register(class);
    // SAFETY: tên lớp sống hết lời gọi.
    unsafe {
        let class = wide(class);
        let instance = GetModuleHandleW(null());
        CreateWindowExW(
            extra,
            class.as_ptr(),
            null(),
            style | WS_VISIBLE,
            x,
            y,
            w,
            h,
            parent,
            null_mut(),
            instance,
            null(),
        )
    }
}

fn screen() -> (i32, i32) {
    // SAFETY: không nhận con trỏ.
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// Windows tự báo các việc này còn Wine 9 thì không, nên taskbar giả phải báo thay.
/// Vì vậy bài thử không chứng minh được là Windows thật có báo.
fn tell(event: u32, window: HWND) {
    // SAFETY: không nhận con trỏ.
    unsafe { NotifyWinEvent(event, window, OBJID_WINDOW, 0) };
}

/// Cửa sổ trên một luồng riêng, đóng khi bỏ.
struct Owned(u32, Option<std::thread::JoinHandle<()>>, HWND);

fn own(make: impl FnOnce() -> HWND + Send + 'static) -> Owned {
    let (tell, ready) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let w = make();
        // SAFETY: vòng nhận tin thường.
        unsafe {
            tell.send((GetCurrentThreadId(), w as usize)).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&m);
            }
            DestroyWindow(w);
        }
    });
    let (id, w) = ready.recv().unwrap();
    Owned(id, Some(thread), w as HWND)
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: tin nhắn không mang con trỏ.
        unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) };
        _ = self.1.take().unwrap().join();
    }
}

fn taskbar() -> Owned {
    own(|| {
        let (w, h) = screen();
        let bar = create("Shell_TrayWnd", WS_POPUP, WS_EX_TOPMOST | WS_EX_TOOLWINDOW, [0, h - 40, w, 40], null_mut());
        create("Start", WS_CHILD, 0, [0, 0, 48, 40], bar);
        bar
    })
}

fn eventually(mut f: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(4) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    f()
}

fn find(class: &str) -> HWND {
    // SAFETY: tên lớp kết thúc bằng 0.
    unsafe { FindWindowW(wide(class).as_ptr(), null()) }
}

fn visible(class: &str) -> bool {
    // SAFETY: handle rỗng thì trả về 0.
    unsafe { IsWindowVisible(find(class)) != 0 }
}

/// Bấm bằng chuột của màn hình X, như người dùng thật. `SendInput` trong Wine không dời con trỏ của X,
/// nên có cửa sổ mới hiện ra là con trỏ nhảy về chỗ cũ và cú bấm đi lạc.
fn click(x: i32, y: i32) {
    // Wine chạy được chương trình Linux nhưng không cho biết nó xong lúc nào (báo lỗi 6), nên chỉ chờ một chút.
    _ = Command::new(r"Z:\usr\bin\xdotool")
        .args(["mousemove", &x.to_string(), &y.to_string(), "sleep", "0.05", "click", "1"])
        .status();
    std::thread::sleep(Duration::from_millis(350));
}

fn click_start() {
    click(20, screen().1 - 20);
}

/// Bấm nút Start: menu thử phải thành `shown`, nút của Windows không nhận gì.
fn start_gives(shown: bool, when: &str) {
    let before = LEAKED.load(SeqCst);
    click_start();
    assert!(eventually(|| visible(MENU_CLASS) == shown), "{when}: menu thử phải {}", if shown { "hiện" } else { "ẩn" });
    assert_eq!(LEAKED.load(SeqCst), before, "{when}: nút Start của Windows vẫn nhận chuột");
}

fn press_item(id: i32) {
    // SAFETY: tin nhắn không mang con trỏ.
    unsafe { PostMessageW(GetDlgItem(find(PANEL_CLASS), id), BM_CLICK, 0, 0) };
}

fn text(id: i32) -> String {
    let mut buf = [0u16; 1024];
    // SAFETY: bộ đệm dài đúng như đã báo.
    let n = unsafe { SendMessageW(GetDlgItem(find(PANEL_CLASS), id), WM_GETTEXT, 1024, buf.as_mut_ptr() as isize) };
    String::from_utf16_lossy(&buf[..n as usize])
}

struct Program(Child, PathBuf);

impl Drop for Program {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

/// Chạy bản chép ở thư mục riêng, để file kết quả không lẫn vào thư mục biên dịch.
fn program(name: &str) -> Program {
    std::panic::set_hook(Box::new(|p| eprintln!("{p}")));
    let folder = std::env::temp_dir().join(format!("thu-nut-start-{name}"));
    _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("thu-nut-start.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_thu-nut-start"), &exe).unwrap();
    let p = Program(Command::new(exe).spawn().unwrap(), folder.join(FILE_NAME));
    assert!(eventually(|| visible(PANEL_CLASS)), "file thử không mở");
    p
}

fn use_way(mouse: bool) {
    if mouse {
        press_item(USE_MOUSE);
        assert!(eventually(|| find(COVER_CLASS).is_null()), "ô đè phải bị bỏ ở cách 2");
        std::thread::sleep(Duration::from_millis(500));
    } else {
        assert!(eventually(|| visible(COVER_CLASS)), "ô đè không hiện");
    }
}

fn area(w: HWND) -> [i32; 4] {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận.
    unsafe { GetWindowRect(w, &mut r) };
    [r.left, r.top, r.right, r.bottom]
}

fn both_ways(mouse: bool) {
    let mut bar = taskbar();
    let _p = program(if mouse { "chuot" } else { "o" });
    use_way(mouse);
    let (w, h) = screen();
    if !mouse {
        assert_eq!(area(find(COVER_CLASS)), [0, h - 40, 48, h]);
    }
    for i in 0..10 {
        start_gives(i % 2 == 0, &format!("bấm lần {}", i + 1));
    }
    assert!(eventually(|| text(COUNT).contains("10 cú bấm")), "{}", text(COUNT));

    // Taskbar vừa được bấm nên nhảy lên trên cùng.
    // SAFETY: handle của chính bài thử.
    unsafe { SetWindowPos(bar.2, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE) };
    // SAFETY: không nhận tham số.
    tell(EVENT_OBJECT_REORDER, unsafe { GetDesktopWindow() });
    click(400, h - 20);
    // Bấm vào taskbar làm nó thành cửa sổ đang dùng và nhảy lên trên lần nữa.
    tell(EVENT_SYSTEM_FOREGROUND, bar.2);
    std::thread::sleep(Duration::from_millis(700));
    start_gives(true, "sau khi bấm taskbar");
    start_gives(false, "bấm lại");

    // Tự ẩn: vạch còn lại ở mép không được bị đè, nếu không taskbar không hiện ra được.
    // SAFETY: như trên.
    unsafe { SetWindowPos(bar.2, null_mut(), 0, h - 2, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    tell(EVENT_OBJECT_LOCATIONCHANGE, bar.2);
    if !mouse {
        assert!(eventually(|| !visible(COVER_CLASS)), "taskbar ẩn mà ô vẫn còn");
    }
    // SAFETY: như trên.
    unsafe { SetWindowPos(bar.2, null_mut(), 0, h - 40, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
    tell(EVENT_OBJECT_LOCATIONCHANGE, bar.2);
    std::thread::sleep(Duration::from_millis(700));
    start_gives(true, "taskbar hiện lại");
    start_gives(false, "bấm lại");

    // Toàn màn hình: chuột phải tới game.
    let game = own(move || create("Game", WS_POPUP, WS_EX_TOPMOST, [0, 0, w, h], null_mut()));
    // SAFETY: như trên.
    unsafe {
        SetForegroundWindow(game.2);
        SetWindowPos(bar.2, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
    tell(EVENT_SYSTEM_FOREGROUND, game.2);
    std::thread::sleep(Duration::from_millis(700));
    click_start();
    assert!(eventually(|| GAME.load(SeqCst) > 0), "game không nhận được chuột");
    assert!(!visible(MENU_CLASS), "menu thử hiện đè lên game");
    GAME.store(0, SeqCst);
    drop(game);
    // SAFETY: như trên.
    unsafe { SetWindowPos(bar.2, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    tell(EVENT_SYSTEM_FOREGROUND, find(PANEL_CLASS));
    std::thread::sleep(Duration::from_millis(700));
    start_gives(true, "thoát toàn màn hình");
    start_gives(false, "bấm lại");

    // Explorer khởi động lại.
    drop(bar);
    std::thread::sleep(Duration::from_millis(300));
    bar = taskbar();
    // SAFETY: tin nhắn không mang con trỏ.
    unsafe { PostMessageW(HWND_BROADCAST, RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), 0, 0) };
    std::thread::sleep(Duration::from_millis(700));
    start_gives(true, "sau khi Explorer khởi động lại");
    start_gives(false, "bấm lại");

    // Đóng file thử thì nút trở về của Windows.
    // SAFETY: tin nhắn không mang con trỏ.
    unsafe { PostMessageW(find(PANEL_CLASS), WM_CLOSE, 0, 0) };
    assert!(eventually(|| find(PANEL_CLASS).is_null()), "file thử không đóng");
    std::thread::sleep(Duration::from_millis(300));
    let before = LEAKED.load(SeqCst);
    click_start();
    assert!(eventually(|| LEAKED.load(SeqCst) == before + 1), "nút Start không trở về của Windows");
    drop(bar);
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn a_cover_catches_the_start_button() {
    both_ways(false);
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn a_mouse_hook_catches_the_start_button() {
    both_ways(true);
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn results_are_written_and_the_last_question_is_asked() {
    let _bar = taskbar();
    let p = program("ghi");
    use_way(false);
    let title = |n: usize| assert!(eventually(|| text(TITLE).starts_with(&format!("{n}/10."))), "{}", text(TITLE));
    title(1);
    for n in 1..10 {
        press_item(if n == 3 { SKIP } else { PASS });
        title(n + 1);
    }
    press_item(BACK);
    title(9);
    press_item(PASS);
    title(10);
    let written = std::fs::read_to_string(&p.1).unwrap();
    assert!(written.contains("1. Bấm nút Start 10 lần (bắt buộc): ĐẠT") && written.contains("vào nút Start: BỎ QUA"));
    press_item(PASS);
    // Tiến trình mới hỏi khi file thử đã đóng hẳn.
    let question = || find("#32770");
    assert!(eventually(|| find(PANEL_CLASS).is_null() && !question().is_null()), "không hỏi câu cuối");
    assert!(find(COVER_CLASS).is_null());
    // SAFETY: tin nhắn không mang con trỏ.
    unsafe { PostMessageW(question(), WM_COMMAND, IDYES as usize, 0) };
    assert!(eventually(|| std::fs::read_to_string(&p.1).unwrap().contains("== ĐẠT mọi mục bắt buộc")));
    std::thread::sleep(Duration::from_millis(300));
    // SAFETY: như trên. Trả lời "không" để không mở file.
    unsafe { PostMessageW(question(), WM_COMMAND, IDNO as usize, 0) };
    assert!(eventually(|| question().is_null()));
    println!("{}", std::fs::read_to_string(&p.1).unwrap());
}
