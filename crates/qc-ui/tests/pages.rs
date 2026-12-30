//! Trang Mọi ứng dụng và các nút nguồn của menu Start.

use qc_core::protocol::{Answer, Response};
use qc_ui::apps::App;
use qc_ui::history::{History, Item};
use qc_ui::home::Arrow;
use qc_ui::pins::Pins;
use qc_ui::view::{Action, Door, How, Line, Page, Power, ROWS, Scope, View};

fn view(door: Door) -> View {
    let mut v = View::new(0, Vec::new());
    v.connected();
    v.show_recent(true);
    let mut history = History::default();
    history.add("", Item { path: br"D:\a.txt".into(), app: None, is_dir: false }, 1);
    v.set_history(history);
    let mut pins = Pins::default();
    let g = pins.group("Công việc");
    pins.add(g, Item { path: br"shell:AppsFolder\Zalo".into(), app: Some("Zalo".into()), is_dir: false });
    v.set_pins(pins);
    v.set_apps(apps(&["Zalo", "excel", "Đồng hồ", "Chrome", "Ảnh", "7-Zip", "Word", "Paint", "Máy tính", "Edge"]));
    v.enter_by(door, ROWS);
    v.look(Scope::All, "");
    v
}

fn apps(names: &[&str]) -> Vec<App> {
    names.iter().map(|n| App::new((*n).into(), format!(r"shell:AppsFolder\{n}").into())).collect()
}

fn names(v: &View) -> Vec<String> {
    v.lines()
        .map(|l| match l {
            Line::App(a) => a.name.clone(),
            Line::Card(c) => c.main.clone(),
            _ => panic!("dòng lạ"),
        })
        .collect()
}

#[test]
fn all_apps_are_listed_from_a_to_z() {
    let mut v = view(Door::Start);
    v.open_page(Page::Apps);
    assert!(!v.is_home());
    let sorted = ["7-Zip", "Ảnh", "Chrome", "Đồng hồ", "Edge", "excel", "Máy tính", "Paint", "Word", "Zalo"];
    assert_eq!(names(&v), sorted);
    assert_eq!(v.len(), 10, "không kèm ô ghim hay mục mở gần đây");
    assert_eq!(v.footer(), "10 ứng dụng   Esc: quay lại");
    assert!(!v.arrow(Arrow::Down) && !v.recall() && !v.delete());
    (0..20).for_each(|_| v.step(1));
    assert_eq!((v.selected(), v.top()), (9, 2));
    assert_eq!(v.enter(How::Open), Action::Open(r"shell:AppsFolder\Zalo".into()));
    assert!(v.leave_page() && v.is_home() && !v.leave_page());
    assert_eq!((v.selected(), v.top(), v.len()), (0, 0, 2));
}

#[test]
fn a_new_app_appears_without_losing_the_choice() {
    let mut v = view(Door::Start);
    v.open_page(Page::Apps);
    v.step(2);
    v.set_apps(apps(&["Zalo", "Chrome", "Bảng tính"]));
    assert_eq!(names(&v), ["Bảng tính", "Chrome", "Zalo"]);
    assert_eq!(v.item().unwrap().app.unwrap(), "Chrome");
}

#[test]
fn typing_or_another_scope_leaves_the_page() {
    let page = Page::Apps;
    let mut v = view(Door::Start);
    v.open_page(page);
    v.typed("zalo");
    assert_eq!((v.current_page(), names(&v)), (Page::Pins, vec!["Zalo".to_owned()]));
    v.typed("");
    assert!(v.is_home());
    v.open_page(page);
    v.look(Scope::Apps, "");
    // Mục Ứng dụng khi chưa gõ vẫn không liệt kê gì.
    assert!(v.current_page() == Page::Pins && v.is_empty());
    v.open_page(page);
    assert_eq!(v.current_page(), Page::Pins, "chỉ mở được ở mục Tất cả");
}

#[test]
fn the_search_door_has_no_pages() {
    let mut v = view(Door::Search);
    let page = Page::Apps;
    v.open_page(page);
    assert_eq!((v.current_page(), v.len()), (Page::Pins, 1));
}

#[test]
fn the_service_coming_and_going_keeps_the_page() {
    let page = Page::Apps;
    let mut v = view(Door::Start);
    v.open_page(page);
    let before = names(&v);
    v.step(1);
    v.disconnected();
    assert_eq!((v.current_page(), names(&v)), (page, before.clone()));
    assert!(v.connected().is_none());
    v.answer(Response { id: 0, body: Answer::Status(Vec::new()) });
    assert_eq!((v.current_page(), names(&v)), (page, before));
}

#[test]
fn restarting_and_shutting_down_take_two_presses() {
    for page in [Page::Pins, Page::Apps] {
        for (power, says) in
            [(Power::Restart, "Bấm lần nữa để khởi động lại"), (Power::ShutDown, "Bấm lần nữa để tắt máy")]
        {
            let mut v = view(Door::Start);
            v.open_page(page);
            assert_eq!(v.press_power(power), Action::None, "lần đầu chỉ hỏi lại");
            assert_eq!((v.current_page(), v.armed(), v.footer().as_str()), (page, Some(power), says));
            assert_eq!(v.press_power(power), Action::Power(power));
        }
    }
    let mut v = view(Door::Start);
    assert_eq!(v.press_power(Power::Sleep), Action::Power(Power::Sleep), "ngủ thì làm ngay");
    // Bấm nút này rồi bấm nút kia không phải là bấm hai lần.
    v.press_power(Power::Restart);
    assert_eq!((v.press_power(Power::ShutDown), v.armed()), (Action::None, Some(Power::ShutDown)));
}

#[test]
fn going_anywhere_else_cancels() {
    type Go = fn(&mut View);
    let ways: [(&str, Go); 8] = [
        ("gõ", |v| _ = v.typed("z")),
        ("mũi tên", |v| _ = v.arrow(Arrow::Down)),
        ("đi xuống", |v| v.step(1)),
        ("chỉ vào một dòng", |v| _ = v.point(0)),
        ("cuộn", |v| v.scroll(1)),
        ("mở trang khác", |v| v.open_page(Page::Apps)),
        ("cửa sổ ẩn", |v| v.stop()),
        ("mất dịch vụ", |v| v.disconnected()),
    ];
    for (name, go) in ways {
        let mut v = view(Door::Start);
        v.press_power(Power::ShutDown);
        go(&mut v);
        assert_eq!(v.armed(), None, "{name}");
        assert_eq!(v.press_power(Power::ShutDown), Action::None, "{name}: phải hỏi lại từ đầu");
    }
}
