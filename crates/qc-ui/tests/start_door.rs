//! Menu Start của QCsearch với một taskbar giả, vì Wine không có nút Start như Windows.
//! Cần màn hình riêng và xdotool:
//! `cargo test --target x86_64-pc-windows-gnu -p qc-ui --test start_door -- --ignored --exact <tên bài>`
#![cfg(windows)]
#![allow(unsafe_code)]

#[path = "../../qc-service/tests/common/mod.rs"]
mod common;
#[path = "keys/mod.rs"]
mod keys;

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;

use keys::*;
use qc_ntfs::win::Event;
use qc_service::pipe::listen;
use qc_service::security::{Permissions, Sid, wide};
use qc_ui::app::{Options, run};
use qc_ui::apps::App;
use qc_ui::pins::Pins;
use qc_ui::prompt;
use qc_ui::settings::Choices;
use qc_ui::start_button::{COVER_CLASS, Way};
use qc_ui::view::Action;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME};
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "QCsearch-thu-start";
/// Ô nhập, hàng mục và khoảng trống 104, 8 dòng 48, khoảng trống 6, hàng nút 40.
const HEIGHT: i32 = 104 + 8 * 48 + 6 + 40;
const APPS: [&str; 9] =
    ["Excel", "Word", "Khác Biệt", "Máy tính", "Paint", "Zalo", "Chrome", "Sao kê ngân hàng tháng", "Notepad"];

/// Số lần nút Start giả nhận được chuột trái: khác 0 là menu của Windows đã mở.
static LEAKED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn counted(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if m == WM_LBUTTONDOWN {
        LEAKED.fetch_add(1, SeqCst);
    }
    // SAFETY: chuyển nguyên tham số.
    unsafe { DefWindowProcW(w, m, a, b) }
}

fn create(class: &str, style: u32, [x, y, w, h]: [i32; 4], parent: HWND) -> HWND {
    let class = wide(class);
    // SAFETY: tên lớp sống hết lời gọi.
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(counted),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hbrBackground: 13 as _,
            ..Default::default()
        });
        let ex = if parent.is_null() { WS_EX_TOPMOST | WS_EX_TOOLWINDOW } else { 0 };
        let style = style | WS_VISIBLE;
        CreateWindowExW(ex, class.as_ptr(), null(), style, x, y, w, h, parent, null_mut(), instance, null())
    }
}

fn screen() -> (i32, i32) {
    // SAFETY: không nhận con trỏ.
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}

/// Taskbar 40 điểm ở mép dưới, trên một luồng riêng. Trả về cửa sổ của nó.
fn taskbar() -> HWND {
    let (tell, ready) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (w, h) = screen();
        let bar = create("Shell_TrayWnd", WS_POPUP, [0, h - 40, w, 40], null_mut());
        create("Start", WS_CHILD, [0, 0, 48, 40], bar);
        tell.send(bar as usize).unwrap();
        let mut m = MSG::default();
        // SAFETY: vòng nhận tin thường.
        unsafe {
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&m);
            }
        }
    });
    ready.recv().unwrap() as HWND
}

/// Bấm bằng chuột của màn hình X, như người dùng thật: `SendInput` trong Wine không dời con trỏ của X.
fn mouse(x: i32, y: i32, button: &str) {
    // Wine chạy được chương trình Linux nhưng không cho biết nó xong lúc nào, nên chỉ chờ một chút.
    _ = Command::new(r"Z:\usr\bin\xdotool")
        .args(["mousemove", &x.to_string(), &y.to_string(), "sleep", "0.05", "click", button])
        .status();
    std::thread::sleep(Duration::from_millis(350));
}

fn click_start() {
    mouse(20, screen().1 - 20, "1");
}

fn find(class: &str) -> HWND {
    // SAFETY: tên lớp kết thúc bằng 0.
    unsafe { FindWindowW(wide(class).as_ptr(), null()) }
}

fn cover_is_visible() -> bool {
    // SAFETY: handle rỗng thì trả về 0.
    unsafe { IsWindowVisible(find(COVER_CLASS)) != 0 }
}

fn corner() -> (i32, i32) {
    let mut r = RECT::default();
    // SAFETY: `r` là nơi nhận.
    unsafe { GetWindowRect(find(CLASS), &mut r) };
    (r.left, r.top)
}

struct Program {
    child: Child,
    folder: PathBuf,
}

impl Drop for Program {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
        _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Program {
    /// QCsearch ở tiến trình riêng, với `pins` ứng dụng đã ghim. Đã mở sẵn 6 file.
    fn start(name: &str, way: &str, pins: usize) -> (Self, Window) {
        let folder = std::env::temp_dir().join(format!("QCsearch-start-{name}"));
        _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let opened = (1..7).map(|i| format!("o\t{}\t1\tfile\tD:\\\\Kho\\\\Báo cáo {i}.xlsx\t\n", 1000 - i));
        std::fs::write(folder.join("history.txt"), "QCsearch history 1\n".to_owned() + &opened.collect::<String>())
            .unwrap();
        if pins > 0 {
            let line = |i: usize| {
                let app = APPS[i % APPS.len()];
                let group = if i == 0 {
                    "nhom\tCông việc\n"
                } else if i == 9 {
                    "nhom\tCá nhân\n"
                } else {
                    ""
                };
                format!("{group}app\tshell:AppsFolder\\\\{app}{}\t{app}\n", i / APPS.len())
            };
            let text = (0..pins).map(line).collect::<String>();
            std::fs::write(folder.join("ghim.txt"), format!("phien-ban\t1\n{text}het\n")).unwrap();
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "the_program", "--nocapture"])
            .env("QC_THU", &folder)
            .env("QC_CACH", way)
            .spawn()
            .unwrap();
        let w = Window::find(CLASS);
        std::thread::sleep(Duration::from_millis(900));
        (Self { child, folder }, w)
    }

    fn opened(&self) -> String {
        std::fs::read_to_string(self.folder.join("da-mo.txt")).unwrap_or_default()
    }

    fn pins(&self) -> Option<Pins> {
        // Mở file liên tục thì QCsearch không thay được nó.
        std::thread::sleep(Duration::from_millis(30));
        Pins::parse(&std::fs::read(self.folder.join("ghim.txt")).ok()?)
    }
}

/// Không phải bài thử: phần chạy QCsearch cho các bài dưới.
#[test]
#[ignore = "chỉ do các bài khác gọi"]
fn the_program() {
    let Ok(folder) = std::env::var("QC_THU") else { return };
    exit_on_panic();
    let folder = Path::new(&folder).to_owned();
    let pipe = format!(r"\\.\pipe\QCsearch-start-{}", std::process::id());
    let (stop, catalog) = (Arc::new(Event::new().unwrap()), common::catalog());
    let mine = Permissions::parse(&format!("D:P(A;;GA;;;{})", Sid::current().unwrap().as_str())).unwrap();
    let opened = folder.join("da-mo.txt");
    let options = Options {
        pipe: pipe.clone(),
        class: CLASS.into(),
        choices: Choices {
            start_way: if std::env::var("QC_CACH").as_deref() == Ok("chuot") { Way::Mouse } else { Way::Cover },
            ..Choices::default()
        },
        save: Arc::new(|_| Ok(())),
        show: false,
        folders: Vec::new(),
        apps: || {
            let app = |n: &&str| App::new((*n).into(), format!(r"shell:AppsFolder\{n}0").into());
            // Ứng dụng cuối không còn trong máy.
            APPS[..8].iter().map(app).chain([App::new("Lịch".into(), r"shell:AppsFolder\Lich".into())]).collect()
        },
        dictionary: None,
        suggest: |_, _| Vec::new(),
        history: Some(folder.join("history.txt")),
        pictures: None,
        pdf_reader: env!("CARGO_BIN_EXE_qcsearch").into(),
        act: Arc::new(move |a| {
            if let Action::Open(path) | Action::RunAsAdmin(path) = a {
                std::fs::write(&opened, path)?;
            }
            if let Action::ExportStart(file) = a {
                std::thread::sleep(Duration::from_millis(500));
                let tile = |n: &str, column: usize| {
                    format!("<start:DesktopApplicationTile Column='{column}' Row='0' DesktopApplicationID='{n}0'/>")
                };
                let tiles: String = APPS.iter().enumerate().map(|(i, n)| tile(n, i)).collect();
                let text = format!("<LayoutModificationTemplate><start:Group Name='Của Windows'>{tiles}");
                std::fs::write(file, text + "</start:Group></LayoutModificationTemplate>")?;
            }
            if let Action::Power(what) = a {
                std::fs::write(&opened, format!("{what:?}"))?;
            }
            Ok(())
        }),
    };
    std::thread::scope(|s| {
        s.spawn(|| listen(&pipe, &mine, &catalog, &stop));
        run(options).unwrap();
        stop.set();
    });
}

fn choose(downs: usize) {
    // Menu vừa hiện chưa chắc đã nhận phím.
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..downs {
        press(&[VK_DOWN]);
        std::thread::sleep(Duration::from_millis(20));
    }
    press(&[VK_RETURN]);
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn keys_open_the_right_door() {
    let (_, h) = screen();
    taskbar();
    let (p, w) = Program::start("phim", "o", 9);
    let shown = |keys: &[u16], visible: bool| {
        press(keys);
        w.wait_visible(visible);
        if visible {
            w.wait_focus();
        }
    };
    // Phím Windows: sát taskbar, thẳng nút Start, luôn cao bằng nhau. Bấm lại thì ẩn.
    shown(&[VK_LWIN], true);
    w.wait_height(|h| h == HEIGHT);
    assert_eq!(corner(), (0, h - 40 - HEIGHT));
    save_picture(&w, "menu-start");
    shown(&[VK_LWIN], false);
    // Win+Space, Win+S: giữa màn hình, như bản 1.4.0 (6 mục mở gần đây).
    for keys in [[VK_LWIN, VK_SPACE], [VK_LWIN, VK_S]] {
        shown(&keys, true);
        w.wait_height(|h| h == 144 + 6 * 48);
        assert_eq!(corner(), (343, h / 4));
        shown(&keys, false);
    }
    // Đang mở cửa này mà bấm phím của cửa kia thì chuyển sang.
    shown(&[VK_LWIN, VK_SPACE], true);
    press(&[VK_LWIN]);
    assert!(w.eventually(|| corner() == (0, h - 40 - HEIGHT)));
    w.wait_focus();
    // Gõ, xóa: ô nhập không nhảy.
    write("excel");
    assert!(w.eventually(|| w.text() == "excel"));
    save_picture(&w, "menu-start-tim");
    assert_eq!((corner(), w.height()), ((0, h - 40 - HEIGHT), HEIGHT));
    press(&[VK_ESCAPE]);
    assert!(w.eventually(|| w.text().is_empty()));
    // Mũi tên phải, xuống, Enter: ô thứ hai, rồi ô thứ chín.
    press(&[VK_RIGHT]);
    press(&[VK_DOWN]);
    save_picture(&w, "menu-start-chon");
    press(&[VK_RETURN]);
    w.wait_visible(false);
    assert!(w.eventually(|| p.opened() == r"shell:AppsFolder\Notepad0"), "{}", p.opened());
    // Có chữ thì mũi tên trái là của ô nhập.
    shown(&[VK_LWIN], true);
    write("ab");
    press(&[VK_LEFT]);
    write("c");
    assert!(w.eventually(|| w.text() == "acb"), "{}", w.text());
    shown(&[VK_LWIN], false);
    // Win kèm phím khác vẫn của Windows.
    press(&[VK_LWIN, VK_F24]);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!w.is_visible());
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn pins_are_edited_with_the_right_button() {
    taskbar();
    let (p, w) = Program::start("ghim", "o", 0);
    let open = || {
        press(&[VK_LWIN]);
        w.wait_visible(true);
        w.wait_focus();
    };
    let sizes = || p.pins().map(|p| p.sizes());
    let names = || p.pins().map(|p| p.all().map(|p| p.name.clone()).collect::<Vec<_>>().join(","));
    open();
    save_picture(&w, "menu-start-trong");
    // Chưa có nhóm: ghim thẳng. Các mục: Mở, Mở bằng quyền admin, Ghim.
    write("lich");
    std::thread::sleep(Duration::from_millis(400));
    save_picture(&w.right_click_at(200, 120), "menu-ghim");
    choose(3);
    assert!(w.eventually(|| sizes() == Some(vec![1])), "{:?}", p.pins());
    // Đã có nhóm: chọn nhóm mới, hộp hỏi tên hiện ra, xong thì cửa sổ hiện lại.
    press(&[VK_ESCAPE]);
    write("excel");
    std::thread::sleep(Duration::from_millis(400));
    w.right_click_at(200, 120);
    choose(3);
    press(&[VK_DOWN]);
    press(&[VK_RETURN]);
    let ask = Window::find("#32770");
    ask.focus();
    for c in ["K", "h", "o", " ", "&", " ", "b", "ã", "i"] {
        write(c);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(ask.eventually(|| ask.item_text(prompt::TEXT) == "Kho & bãi"), "{}", ask.item_text(prompt::TEXT));
    save_picture(&ask, "hoi-ten-nhom");
    press(&[VK_RETURN]);
    assert!(w.eventually(|| sizes() == Some(vec![1, 1])), "{:?}", p.pins());
    assert_eq!(p.pins().unwrap().groups[1].name, "Kho & bãi");
    w.wait_visible(true);
    w.wait_focus();
    press(&[VK_ESCAPE]);
    std::thread::sleep(Duration::from_millis(200));
    // Chuyển ô thứ hai (nhóm dưới) sang nhóm đầu, đưa lên trước, rồi bỏ ghim.
    let second = 104 + 26 + 72 + 26 + 30;
    save_picture(&w.right_click_at(50, second), "menu-o-ghim");
    choose(3);
    press(&[VK_RETURN]);
    assert!(w.eventually(|| sizes() == Some(vec![2, 0])), "{:?}", p.pins());
    assert_eq!(names().unwrap(), "Lịch,Excel");
    w.right_click_at(150, 104 + 60);
    choose(4);
    assert!(w.eventually(|| names().as_deref() == Some("Excel,Lịch")), "{:?}", names());
    w.right_click_at(50, 104 + 60);
    choose(6);
    assert!(w.eventually(|| names().as_deref() == Some("Lịch")), "{:?}", names());
    // Xóa nhóm trống thì không hỏi.
    w.right_click_at(50, 104 + 26 + 72 + 10);
    choose(2);
    assert!(w.eventually(|| sizes() == Some(vec![1])), "{:?}", p.pins());
    assert!(w.is_visible());
    save_picture(&w, "menu-start-sua");
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn the_buttons_at_the_bottom_work() {
    taskbar();
    let (p, w) = Program::start("hang-nut", "o", 9);
    let open = || {
        press(&[VK_LWIN]);
        w.wait_visible(true);
        w.wait_focus();
    };
    let top = screen().1 - 40 - HEIGHT;
    let click = |x: i32, y: i32| mouse(x, top + y, "1");
    let bar = HEIGHT - 20;
    let row = |i: i32| 104 + 48 * i + 24;
    // Mọi ứng dụng: từ A đến Z. Esc về bảng ghim, Esc nữa thì ẩn.
    open();
    save_picture(&w, "hang-nut");
    click(50, bar);
    save_picture(&w, "moi-ung-dung");
    press(&[VK_ESCAPE]);
    std::thread::sleep(Duration::from_millis(200));
    assert!(w.is_visible());
    click(50, bar);
    press(&[VK_DOWN]);
    press(&[VK_RETURN]);
    w.wait_visible(false);
    assert!(w.eventually(|| p.opened() == r"shell:AppsFolder\Excel0"), "{}", p.opened());
    // Khóa, Ngủ: làm ngay.
    for (x, want) in [(350, "Lock"), (417, "Sleep")] {
        open();
        click(x, bar);
        w.wait_visible(false);
        assert!(w.eventually(|| p.opened() == want), "{}", p.opened());
    }
    // Đang gõ dở cũng mở được trang Nguồn. Bấm đúp hay giữ Enter không phải là chọn hai lần.
    open();
    write("excel");
    click(488, bar);
    save_picture(&w, "nguon");
    assert!(w.text().is_empty());
    let at = [&"560".to_owned(), &(top + row(0)).to_string()].map(String::from);
    _ = Command::new(r"Z:\usr\bin\xdotool")
        .args(["mousemove", &at[0], &at[1], "sleep", "0.1", "click", "--repeat", "2", "--delay", "60", "1"])
        .status();
    std::thread::sleep(Duration::from_millis(900));
    save_picture(&w, "nguon-hoi-lai");
    assert!(w.is_visible() && p.opened() == "Sleep", "bấm đúp đã tắt máy: {}", p.opened());
    // Đi sang dòng khác thì phải hỏi lại từ đầu.
    click(560, row(1));
    std::thread::sleep(Duration::from_millis(600));
    click(560, row(0));
    std::thread::sleep(Duration::from_millis(600));
    assert!(w.is_visible() && p.opened() == "Sleep", "{}", p.opened());
    // Nút Tắt máy: bấm đúp chỉ là hỏi lại, chuột đi chỗ khác thì hủy, bấm hai lần tại chỗ thì tắt.
    press(&[VK_ESCAPE]);
    let at = ["570".to_owned(), (top + bar).to_string()];
    _ = Command::new(r"Z:\usr\bin\xdotool")
        .args(["mousemove", &at[0], &at[1], "sleep", "0.1", "click", "--repeat", "2", "--delay", "60", "1"])
        .status();
    std::thread::sleep(Duration::from_millis(900));
    save_picture(&w, "tat-may-hoi-lai");
    assert!(w.is_visible() && p.opened() == "Sleep", "bấm đúp đã tắt máy: {}", p.opened());
    _ = Command::new(r"Z:\usr\bin\xdotool").args(["mousemove", "300", &(top + 300).to_string()]).status();
    std::thread::sleep(Duration::from_millis(600));
    click(570, bar);
    std::thread::sleep(Duration::from_millis(600));
    assert!(w.is_visible() && p.opened() == "Sleep", "{}", p.opened());
    click(570, bar);
    w.wait_visible(false);
    assert!(w.eventually(|| p.opened() == "ShutDown"), "{}", p.opened());
    // Trang Nguồn vẫn tắt được máy như trước.
    open();
    click(488, bar);
    click(560, row(1));
    std::thread::sleep(Duration::from_millis(600));
    click(560, row(1));
    w.wait_visible(false);
    assert!(w.eventually(|| p.opened() == "Restart"), "{}", p.opened());
}

/// Kéo từ điểm này đến điểm kia bằng chuột của màn hình X, rồi thả hoặc bấm phím trước khi thả.
fn drag(from: (i32, i32), to: (i32, i32), key: Option<&str>) {
    let [a, b, c, d] = [from.0, from.1, to.0, to.1].map(|n| n.to_string());
    let (x, y) = (((from.0 + to.0) / 2).to_string(), ((from.1 + to.1) / 2).to_string());
    let mut args = vec!["mousemove", &a, &b, "sleep", "0.1", "mousedown", "1", "sleep", "0.1"];
    args.extend(["mousemove", &x, &y, "sleep", "0.1", "mousemove", &c, &d, "sleep", "0.6"]);
    if let Some(key) = key {
        args.extend(["key", key, "sleep", "0.2"]);
    }
    args.extend(["mouseup", "1"]);
    _ = Command::new(r"Z:\usr\bin\xdotool").args(args).status();
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn pins_are_taken_from_windows_and_dragged() {
    taskbar();
    let (p, w) = Program::start("keo", "o", 0);
    press(&[VK_LWIN]);
    w.wait_visible(true);
    w.wait_focus();
    let top = screen().1 - 40 - HEIGHT;
    let names = || {
        p.pins()
            .map(|p| {
                p.groups
                    .iter()
                    .map(|g| g.pins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(","))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    // 6 mục đã mở nhưng chỉ còn chỗ cho 5, dòng thứ 6 là lời mời.
    save_picture(&w, "moi-lay-ghim");
    mouse(300, top + 104 + 26 + 26 + 5 * 48 + 24, "1");
    assert!(w.is_visible());
    // Notepad không có trong máy nên bị bỏ qua.
    let first = "Excel,Word,Khác Biệt,Máy tính,Paint,Zalo,Chrome,Sao kê ngân hàng tháng";
    assert!(w.eventually(|| names() == [first]), "{:?}", names());
    save_picture(&w, "da-lay-ghim");
    let tile = move |column: i32, row: i32, right: bool| {
        (12 + column * 85 + if right { 73 } else { 12 }, top + 104 + 26 + row * 72 + 36)
    };
    // Ô đầu đến sau ô thứ ba.
    let dragging = std::thread::spawn(move || drag(tile(0, 0, false), tile(2, 0, true), None));
    std::thread::sleep(Duration::from_millis(450));
    save_picture(&w, "dang-keo");
    dragging.join().unwrap();
    let moved = "Word,Khác Biệt,Excel,Máy tính,Paint,Zalo,Chrome,Sao kê ngân hàng tháng";
    assert!(w.eventually(|| names() == [moved]), "{:?}", names());
    assert!(w.is_visible() && p.opened().is_empty(), "thả ô lại thành mở ứng dụng");
    // Esc giữa chừng, thả ngoài lưới, thả ngoài cửa sổ: không đổi gì, cửa sổ vẫn mở.
    for (to, key) in [(tile(3, 0, true), Some("Escape")), ((300, top + 400), None), ((900, top + 150), None)] {
        drag(tile(0, 0, false), to, key);
        std::thread::sleep(Duration::from_millis(2000));
        assert_eq!(names(), [moved]);
        assert!(w.is_visible() && p.opened().is_empty(), "{to:?}");
    }
    // Bấm thường vẫn mở.
    let (x, y) = tile(0, 0, false);
    mouse(x, y, "1");
    w.wait_visible(false);
    assert!(w.eventually(|| p.opened().ends_with("Word0")), "{}", p.opened());
}

/// Bấm nút Start: QCsearch phải `shown`, nút của Windows không nhận gì.
fn start_gives(w: &Window, shown: bool, when: &str) {
    let before = LEAKED.load(SeqCst);
    click_start();
    assert!(w.eventually(|| w.is_visible() == shown), "{when}: menu phải {}", if shown { "hiện" } else { "ẩn" });
    assert_eq!(LEAKED.load(SeqCst), before, "{when}: nút Start của Windows vẫn nhận chuột");
}

fn the_button_works(way: &str) {
    let bar = taskbar();
    let (_p, w) = Program::start(way, way, 21);
    if way == "o" {
        assert!(w.eventually(cover_is_visible), "ô đè không hiện");
    } else {
        assert!(find(COVER_CLASS).is_null());
    }
    for i in 0..6 {
        start_gives(&w, i % 2 == 0, &format!("bấm lần {}", i + 1));
        if i == 0 {
            w.wait_focus();
            assert_eq!(corner(), (0, screen().1 - 40 - HEIGHT));
            save_picture(&w, &format!("nut-start-{way}"));
        }
    }
    // Phím và nút dùng chung một cửa.
    press(&[VK_LWIN]);
    w.wait_visible(true);
    start_gives(&w, false, "mở bằng phím, ẩn bằng nút");

    // QCsearch treo: lần bấm đầu mất, sau đó nút và phím trở về của Windows; hết treo thì lại của QCsearch.
    // SAFETY: mã luồng vừa hỏi; handle được kiểm tra. Luồng được chạy tiếp ở dưới.
    let hung = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, GetWindowThreadProcessId(find(CLASS), null_mut())) };
    assert!(!hung.is_null());
    // SAFETY: như trên.
    unsafe { SuspendThread(hung) };
    click_start();
    std::thread::sleep(Duration::from_millis(1300));
    let before = LEAKED.load(SeqCst);
    click_start();
    assert_eq!(LEAKED.load(SeqCst), before + 1, "QCsearch treo mà nút Start không trở về của Windows");
    // SAFETY: như trên.
    unsafe { ResumeThread(hung) };
    w.wait_visible(true);
    std::thread::sleep(Duration::from_millis(700));
    start_gives(&w, false, "hết treo");

    // Taskbar tự ẩn rồi hiện lại. Wine không tự báo việc này nên taskbar giả phải báo thay.
    let h = screen().1;
    let slide = |y: i32| {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: handle của chính bài thử.
        unsafe {
            SetWindowPos(bar, null_mut(), 0, y, 0, 0, flags);
            NotifyWinEvent(EVENT_OBJECT_LOCATIONCHANGE, bar, OBJID_WINDOW, 0);
        }
        std::thread::sleep(Duration::from_millis(700));
    };
    slide(h - 2);
    assert!(!cover_is_visible(), "taskbar ẩn mà ô vẫn còn");
    slide(h - 40);
    start_gives(&w, true, "taskbar hiện lại");
    start_gives(&w, false, "bấm lại");

    // Thoát thì nút trở về của Windows.
    w.quit();
    assert!(w.eventually(|| !w.exists()), "không thoát");
    std::thread::sleep(Duration::from_millis(300));
    let before = LEAKED.load(SeqCst);
    click_start();
    assert_eq!(LEAKED.load(SeqCst), before + 1, "nút Start không trở về của Windows");
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn a_cover_gives_the_button_to_the_menu() {
    the_button_works("o");
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn a_mouse_hook_gives_the_button_to_the_menu() {
    the_button_works("chuot");
}

const WINDOWS_MENU: &str = "Windows.UI.Core.CoreWindow";

unsafe extern "system" fn closes_slowly(w: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    // SAFETY: cửa sổ và hẹn giờ của chính bài thử; tham số được chuyển nguyên.
    unsafe {
        match m {
            WM_KEYDOWN if a == VK_ESCAPE as usize => _ = SetTimer(w, 1, 120, None),
            WM_TIMER => _ = DestroyWindow(w),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(w, m, a, b),
        }
    }
    0
}

/// Không phải bài thử: menu Start giả của Windows, đóng 120 ms sau khi nhận Esc như menu thật đóng từ từ.
#[test]
#[ignore = "chỉ do bài khác gọi"]
fn the_windows_menu() {
    if std::env::var("QC_THU_MENU").is_err() {
        return;
    }
    let class = wide(WINDOWS_MENU);
    // SAFETY: tên lớp sống hết lời gọi; vòng nhận tin thường.
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(closes_slowly),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hbrBackground: 13 as _,
            ..Default::default()
        });
        let style = WS_POPUP | WS_VISIBLE;
        let w = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            null(),
            style,
            0,
            100,
            300,
            300,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        SetForegroundWindow(w);
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}

#[test]
#[ignore = "cần màn hình riêng (Wine)"]
fn the_windows_menu_closes_before_ours_opens() {
    taskbar();
    let (p, w) = Program::start("menu-windows", "chuot", 3);
    // QCsearch nhận ra menu của Windows theo tên tiến trình.
    let host = p.folder.join("StartMenuExperienceHost.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &host).unwrap();
    for by_key in [true, false] {
        let mut menu = Command::new(&host)
            .args(["--ignored", "--exact", "the_windows_menu"])
            .env("QC_THU_MENU", "1")
            .spawn()
            .unwrap();
        // SAFETY: không nhận con trỏ.
        let in_front = || unsafe { GetForegroundWindow() } == find(WINDOWS_MENU) && !find(WINDOWS_MENU).is_null();
        assert!(w.eventually(in_front), "menu giả của Windows không hiện");
        std::thread::sleep(Duration::from_millis(200));
        let clicking = std::thread::spawn(move || if by_key { press(&[VK_LWIN]) } else { click_start() });
        assert!(
            w.eventually(|| {
                // SAFETY: handle rỗng thì trả về 0.
                let both = w.is_visible() && unsafe { IsWindowVisible(find(WINDOWS_MENU)) } != 0;
                assert!(!both, "menu của QCsearch hiện khi menu của Windows chưa đóng");
                w.is_visible()
            }),
            "menu của QCsearch không hiện"
        );
        clicking.join().unwrap();
        w.wait_focus();
        menu.wait().unwrap();
        press(&[VK_ESCAPE]);
        w.wait_visible(false);
    }
}
