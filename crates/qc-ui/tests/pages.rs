//! Hai trang của menu Start: Mọi ứng dụng và Nguồn.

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
    for page in [Page::Apps, Page::Power] {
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
}

#[test]
fn the_search_door_has_no_pages() {
    let mut v = view(Door::Search);
    for page in [Page::Apps, Page::Power] {
        v.open_page(page);
        assert_eq!((v.current_page(), v.len()), (Page::Pins, 1));
    }
}

#[test]
fn the_service_coming_and_going_keeps_the_page() {
    for page in [Page::Apps, Page::Power] {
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
}

#[test]
fn shutting_down_takes_two_choices_in_a_row() {
    let list = [Power::ShutDown, Power::Restart, Power::SignOut];
    for (i, power) in list.into_iter().enumerate() {
        let mut v = view(Door::Start);
        v.open_page(Page::Power);
        assert_eq!(v.click(i, How::Open), Action::None, "lần đầu chỉ hỏi lại");
        assert_eq!(v.armed(), Some(power));
        let asks = |v: &View| -> Vec<bool> {
            v.lines().map(|l| matches!(l, Line::Card(c) if c.note.starts_with("Bấm lần nữa để "))).collect()
        };
        assert_eq!(asks(&v), [0, 1, 2, 3].map(|n| n == i));
        assert_eq!(v.footer(), "Bấm chỗ khác để hủy");
        assert_eq!(v.click(i, How::Open), Action::Power(power));
    }
    let mut v = view(Door::Start);
    v.open_page(Page::Power);
    assert_eq!((v.enter(How::Open), v.enter(How::Open)), (Action::None, Action::Power(Power::ShutDown)));
}

#[test]
fn the_shut_down_button_also_takes_two_choices() {
    for page in [Page::Pins, Page::Apps, Page::Power] {
        let mut v = view(Door::Start);
        v.open_page(page);
        assert_eq!(v.press_power(Power::ShutDown), Action::None, "lần đầu chỉ hỏi lại");
        assert_eq!((v.current_page(), v.armed()), (page, Some(Power::ShutDown)));
        if page != Page::Power {
            assert_eq!(v.footer(), "Bấm lần nữa để tắt máy");
        }
        assert_eq!(v.press_power(Power::ShutDown), Action::Power(Power::ShutDown));
        // Gõ, đi bằng phím, hay cửa sổ ẩn đều hủy.
        let ways: [fn(&mut View); 3] = [
            |v| _ = v.typed("z"),
            |v| {
                if !v.arrow(Arrow::Down) {
                    v.step(1)
                }
            },
            |v| v.stop(),
        ];
        for go in ways {
            let mut v = view(Door::Start);
            v.open_page(page);
            v.press_power(Power::ShutDown);
            go(&mut v);
            assert_eq!((v.armed(), v.press_power(Power::ShutDown)), (None, Action::None));
        }
    }
    let mut v = view(Door::Start);
    assert_eq!(v.press_power(Power::Lock), Action::Power(Power::Lock));
}

#[test]
fn going_anywhere_else_cancels() {
    type Go = fn(&mut View);
    let ways: [(&str, Go); 9] = [
        ("xuống rồi lên", |v| {
            v.step(1);
            v.step(-1);
        }),
        ("chỉ dòng khác rồi quay lại", |v| {
            v.point(1);
            v.point(0);
        }),
        ("bấm chỗ trống", |v| _ = v.click(6, How::Open)),
        ("chọn dòng khác", |v| {
            v.click(1, How::Open);
            v.point(0);
        }),
        ("cuộn", |v| v.scroll(1)),
        ("chuột ra khỏi danh sách", |v| _ = v.disarm()),
        ("cửa sổ ẩn", |v| v.stop()),
        ("quay ra rồi vào lại", |v| {
            v.leave_page();
            v.open_page(Page::Power);
        }),
        ("mất dịch vụ", |v| v.disconnected()),
    ];
    for (name, go) in ways {
        let mut v = view(Door::Start);
        v.open_page(Page::Power);
        v.click(0, How::Open);
        go(&mut v);
        assert_eq!(v.armed(), None, "{name}");
        assert!(v.lines().all(|l| matches!(l, Line::Card(c) if c.note.is_empty())), "{name}: còn dòng hỏi lại");
        assert_eq!(v.click(0, How::Open), Action::None, "{name}: phải hỏi lại từ đầu");
    }
}

#[test]
fn the_dialog_of_windows_needs_no_second_choice() {
    let mut v = view(Door::Start);
    v.open_page(Page::Power);
    assert_eq!(names(&v), ["Tắt máy", "Khởi động lại", "Đăng xuất", "Hộp tắt máy của Windows"]);
    assert_eq!(v.click(3, How::Open), Action::Power(Power::Dialog));
    assert!(v.item().is_none() && !v.delete());
}
