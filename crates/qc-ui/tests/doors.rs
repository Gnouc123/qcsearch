//! Hai cửa vào: cửa tìm giữ nguyên như bản 1.4.0, menu Start có thêm bảng ghim khi chưa gõ.

use qc_core::protocol::{Answer, FileHit, Response};
use qc_ui::apps::App;
use qc_ui::history::{History, Item};
use qc_ui::home::Arrow::*;
use qc_ui::home::ROW;
use qc_ui::pins::Pins;
use qc_ui::place::search_corner;
use qc_ui::shapes::Area;
use qc_ui::view::{Action, Door, HomeSpot, How, ROWS, Scope, View};

fn app(name: &str) -> Item {
    Item { path: format!(r"shell:AppsFolder\{name}").into(), app: Some(name.into()), is_dir: false }
}

fn file(name: &str) -> Item {
    Item { path: format!(r"D:\{name}").into(), app: None, is_dir: false }
}

/// Bảng có `pins` ứng dụng trong một nhóm và `opened` file đã mở, mới nhất là số lớn nhất.
fn view(door: Door, pins: usize, opened: usize) -> View {
    let mut v = View::new(0, Vec::new());
    v.connected();
    v.show_recent(true);
    let mut history = History::default();
    for i in 0..opened {
        history.add("", file(&format!("{i}.txt")), i as u64);
    }
    v.set_history(history);
    let mut p = Pins::default();
    if pins > 0 {
        let g = p.group("Công việc");
        (0..pins).for_each(|i| p.add(g, app(&format!("App{i}"))));
    }
    v.set_pins(p);
    v.enter_by(door, ROWS);
    v.look(Scope::All, "");
    v
}

fn path(v: &View) -> String {
    String::from_utf8(v.item().unwrap().path).unwrap().rsplit('\\').next().unwrap().to_owned()
}

#[test]
fn the_search_door_does_not_know_about_pins() {
    let mut v = view(Door::Search, 21, 20);
    assert!(!v.is_home());
    assert_eq!((v.len(), v.lines().count()), (8, 8));
    assert_eq!(path(&v), "19.txt");
    assert!(!v.arrow(Right) && !v.arrow(Down));
    v.step(1);
    assert_eq!(path(&v), "18.txt");
    assert!(v.footer().starts_with("Mở gần đây   Enter: mở"));
    assert!(v.delete());
    assert!(v.point(7) && !v.point(8));
    let mut v = view(Door::Search, 3, 1);
    assert!(v.recall());
    assert_eq!(v.lines().count(), 1);
}

#[test]
fn the_search_window_stays_where_it_was() {
    // Tính bằng công thức của bản 1.4.0: rộng 680, cao nhất 510, cách mép trên một phần tư.
    for (work, dpi, want) in [
        (Area::new(0, 0, 1920, 1040), 96, (620, 260)),
        (Area::new(0, 0, 1366, 728), 96, (343, 182)),
        (Area::new(0, 0, 1366, 728), 120, (258, 90)),
        (Area::new(-1920, 40, 0, 1080), 96, (-1300, 300)),
        (Area::new(0, 0, 1366, 600), 144, (173, 0)),
    ] {
        let px = |n: i32| (n * dpi + 48) / 96;
        assert_eq!(search_corner(&work, px(680), px(510)), want, "{work:?} {dpi}");
    }
}

#[test]
fn the_board_shows_pins_then_what_was_opened() {
    let v = view(Door::Start, 8, 20);
    assert!(v.is_home());
    assert_eq!(path(&v), "App0", "mục ghim đầu tiên được chọn sẵn");
    // 384 - 26 (tên nhóm) - 2 hàng 72 - 26 (dòng "Mở gần đây") còn đủ 3 dòng.
    assert_eq!((v.len(), v.lines().count()), (11, 3));
    let l = v.layout();
    assert!(l.height <= ROWS as i32 * ROW);
    assert_eq!(v.home_spot(l.tiles[7].left + 5, l.tiles[7].top + 5), Some(HomeSpot::Line(7)));
    assert_eq!(v.home_spot(100, l.recents[2].top + 1), Some(HomeSpot::Line(10)));
    assert_eq!(v.home_spot(100, 5), Some(HomeSpot::Group(0)));
    assert_eq!(v.home_spot(100, l.recent_title.unwrap().top + 1), None);
    assert_eq!(v.home_spot(100, ROWS as i32 * ROW), None);
}

#[test]
fn without_pins_there_are_only_recent_items() {
    let mut v = view(Door::Start, 0, 20);
    assert!(v.is_home());
    assert_eq!((v.len(), path(&v).as_str()), (7 - 1, "19.txt"));
    assert_eq!(v.home_spot(100, 5), None, "dòng chỉ cách ghim không phải là nhóm");
    assert!(v.recall());
    let mut v = view(Door::Start, 0, 0);
    assert!(v.is_empty() && v.arrow(Down) && v.arrow(Up));
    assert_eq!(v.enter(How::Open), Action::None);
}

#[test]
fn arrows_move_on_the_board_only_while_nothing_is_typed() {
    let mut v = view(Door::Start, 8, 20);
    v.arrow(Right);
    assert_eq!(path(&v), "App1");
    v.arrow(Down);
    assert_eq!(path(&v), "App7");
    assert!(!v.recall(), "chưa ở hàng đầu thì ↑ chỉ để đi lên");
    v.arrow(Down);
    assert_eq!(path(&v), "19.txt");
    v.arrow(Up);
    v.arrow(Up);
    assert_eq!(path(&v), "App0");
    v.arrow(Right);
    assert!(v.recall(), "↑ ở hàng đầu mở lịch sử, dù đang ở ô thứ hai");
    assert!(!v.is_home() && v.leave_history() && v.is_home());
    assert_eq!(path(&v), "App0");
    v.typed(" ");
    assert!(v.is_home() && !v.arrow(Right), "có dấu cách thì mũi tên ngang là của ô nhập");
    v.typed("a");
    assert!(!v.is_home() && !v.arrow(Right) && !v.arrow(Down));
}

#[test]
fn typing_searches_and_clearing_brings_the_board_back() {
    let mut v = view(Door::Start, 8, 20);
    let id = v.typed("bao cao").unwrap().id;
    assert!(!v.is_home());
    let hits = vec![FileHit { path: br"D:\bao cao.txt".into(), is_dir: false, size: 1, mtime: 0 }];
    v.answer(Response { id, body: Answer::Files { total: 1, updating: false, hits } });
    assert_eq!(path(&v), "bao cao.txt");
    let clicked = v.click(0, How::Open);
    assert_eq!(clicked, Action::Open(br"D:\bao cao.txt".into()));
    v.typed("");
    assert!(v.is_home());
    assert_eq!((path(&v).as_str(), v.len()), ("App0", 11));
    // Mục khác Tất cả không có bảng ghim.
    v.look(Scope::Apps, "");
    assert!(!v.is_home() && v.is_empty());
}

#[test]
fn opening_and_deleting_use_the_same_order_as_the_screen() {
    let mut v = view(Door::Start, 8, 20);
    assert_eq!(v.click(3, How::Admin), Action::RunAsAdmin(app("App3").path));
    assert!(!v.delete(), "Delete không bỏ ghim");
    assert_eq!(v.click(9, How::Open), Action::Open(file("18.txt").path));
    assert!(v.delete());
    assert_eq!(path(&v), "17.txt");
    // Mục đã ghim không nêu lại ở phần mở gần đây.
    let opened = v.click(0, How::Open);
    v.done(&opened, true, 100);
    assert!(v.lines().count() == 3 && path(&v) == "App0");
    v.point(8);
    assert_eq!(path(&v), "19.txt");
}

#[test]
fn a_long_board_scrolls_and_keeps_the_choice_in_sight() {
    let mut v = view(Door::Start, 200, 20);
    assert_eq!(v.len(), 200, "bảng dài thì không còn chỗ cho mục mở gần đây");
    let room = ROWS as i32 * ROW;
    let seen = |v: &View| {
        let a = v.layout().tiles[v.selected()];
        a.top >= v.offset() && a.bottom <= v.offset() + room
    };
    for _ in 0..40 {
        v.arrow(Down);
        assert!(seen(&v));
    }
    assert_eq!(v.selected(), 196, "hàng cuối, cột đầu");
    assert_eq!(v.offset(), v.layout().height - room);
    v.scroll(-1000);
    assert!(v.offset() == 0 && seen(&v));
    v.scroll(3);
    assert!(v.offset() == 3 * ROW && seen(&v));
    v.page(true);
    assert!(seen(&v));
    // Bỏ ghim gần hết thì không được để trống màn hình.
    v.change_pins(|p| {
        (1..200).rev().for_each(|i| _ = p.remove(i));
        None
    });
    assert!(v.offset() == 0 && v.selected() < v.len());
}

#[test]
fn changing_pins_is_saved_once_and_follows_the_moved_one() {
    let mut v = view(Door::Start, 3, 0);
    assert_eq!(v.take_changed_pins(), None);
    v.change_pins(|p| Some(p.shift(0, true)));
    assert_eq!((v.selected(), path(&v).as_str()), (1, "App0"));
    let saved = v.take_changed_pins().unwrap();
    assert_eq!(Pins::parse(&saved).as_ref(), Some(v.pins()));
    assert_eq!(v.take_changed_pins(), None);
}

#[test]
fn an_uninstalled_app_is_marked_only_when_the_list_is_known() {
    let mut v = view(Door::Start, 2, 0);
    let missing = |v: &View| v.pins().all().map(|p| v.is_missing(p)).collect::<Vec<_>>();
    assert_eq!(missing(&v), [false, false]);
    v.set_apps(Vec::new());
    assert_eq!(missing(&v), [false, false], "không lấy được danh sách thì không kết luận gì");
    v.set_apps(vec![App::new("App1".into(), r"shell:AppsFolder\App1".into())]);
    assert_eq!(missing(&v), [true, false]);
}

#[test]
fn a_low_screen_shows_fewer_rows() {
    let mut v = view(Door::Start, 0, 20);
    v.enter_by(Door::Start, 5);
    assert_eq!(v.lines().count(), 3);
    v.look(Scope::Apps, "");
    v.look(Scope::Documents, "");
    let id = v.typed("a").unwrap().id;
    let hit = |i| FileHit { path: format!(r"D:\{i}").into(), is_dir: false, size: 1, mtime: 0 };
    v.answer(Response { id, body: Answer::Files { total: 9, updating: false, hits: (0..9).map(hit).collect() } });
    (0..8).for_each(|_| v.step(1));
    assert_eq!((v.selected(), v.top()), (8, 4));
    assert!(!v.point(5));
}
