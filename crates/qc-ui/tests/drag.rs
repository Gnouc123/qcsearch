//! Kéo thả ô ghim, và lời mời lấy ghim của Windows.

use qc_ui::apps::App;
use qc_ui::history::{History, Item};
use qc_ui::home::{Arrow, WIDTH, drop_at, layout};
use qc_ui::pins::Pins;
use qc_ui::view::{Action, Door, HomeSpot, How, Line, ROWS, Scope, View};

fn app(name: &str) -> Item {
    Item { path: format!(r"shell:AppsFolder\{name}").into(), app: Some(name.into()), is_dir: false }
}

fn pins(sizes: &[usize]) -> Pins {
    let mut out = Pins::default();
    let mut names = 0..;
    for (g, size) in sizes.iter().enumerate() {
        let g = out.group(&format!("Nhóm {g}"));
        names.by_ref().take(*size).for_each(|n| out.add(g, app(&n.to_string())));
    }
    out
}

fn shown(p: &Pins) -> Vec<String> {
    p.groups.iter().map(|g| g.pins.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(" ")).collect()
}

fn view(sizes: &[usize], opened: usize) -> View {
    let mut v = View::new(0, Vec::new());
    v.connected();
    v.show_recent(true);
    let mut history = History::default();
    for i in 0..opened {
        history.add("", Item { path: format!(r"D:\{i}.txt").into(), app: None, is_dir: false }, i as u64);
    }
    v.set_history(history);
    v.set_pins(pins(sizes));
    v.enter_by(Door::Start, ROWS);
    v.look(Scope::All, "");
    v
}

#[test]
fn moving_a_pin_keeps_every_other_one_in_order() {
    // Chuyển mọi mục đến mọi chỗ, so với cách làm chậm mà chắc: gỡ ra rồi chèn vào danh sách tên.
    let start = pins(&[3, 0, 4]);
    for i in 0..start.len() {
        for (group, size) in start.sizes().into_iter().enumerate() {
            for at in 0..=size {
                let mut p = start.clone();
                let now = p.move_to(i, group, at);
                let me = i.to_string();
                let mut want: Vec<Vec<String>> =
                    start.groups.iter().map(|g| g.pins.iter().map(|p| p.name.clone()).collect()).collect();
                want[group].insert(at, "đây".into());
                want.iter_mut().for_each(|g| g.retain(|n| *n != me));
                want.iter_mut().flatten().filter(|n| *n == "đây").for_each(|n| n.clone_from(&me));
                assert_eq!(shown(&p), want.iter().map(|g| g.join(" ")).collect::<Vec<_>>(), "{i} đến {group}:{at}");
                assert_eq!(p.all().nth(now).unwrap().name, me);
            }
        }
    }
    let mut p = start.clone();
    assert_eq!((p.move_to(99, 0, 0), p.move_to(0, 99, 0)), (99, 0));
    assert_eq!(p, start);
}

#[test]
fn the_left_half_of_a_tile_is_before_it_and_the_right_half_after() {
    for sizes in [vec![1], vec![7], vec![8], vec![3, 0, 9], vec![21, 2]] {
        let l = layout(&sizes, 2);
        let mut i = 0;
        for (group, size) in sizes.iter().enumerate() {
            let t = l.titles[group];
            let d = drop_at(&sizes, 300, t.top + 1).unwrap();
            assert_eq!((d.group, d.at), (group, 0), "thả lên tên nhóm là lên đầu nhóm");
            for at in 0..*size {
                let a = l.tiles[i];
                for (x, want) in [(a.left + 5, at), (a.right - 5, at + 1)] {
                    let d = drop_at(&sizes, x, a.top + 10).unwrap();
                    assert_eq!((d.group, d.at), (group, want), "{sizes:?} ô {i}");
                    assert!(d.mark.top >= a.top && d.mark.bottom <= a.bottom && (d.mark.left - x).abs() < 50);
                }
                i += 1;
            }
        }
        let last = l.tiles.last().unwrap();
        let d = drop_at(&sizes, WIDTH - 1, last.top + 1).unwrap();
        assert_eq!(d.at, *sizes.last().unwrap(), "chỗ trống sau ô cuối là cuối nhóm");
        assert_eq!(drop_at(&sizes, 100, last.bottom + 1), None, "phần mở gần đây không nhận ô ghim");
        assert!(drop_at(&sizes, -1, 40).is_none() && drop_at(&sizes, WIDTH, 40).is_none());
        assert!(drop_at(&sizes, 40, -1).is_none());
    }
    assert_eq!(drop_at(&[], 100, 5), None);
}

#[test]
fn dragging_changes_the_board_once_it_is_dropped() {
    let mut v = view(&[3, 2], 5);
    let l = v.layout();
    assert!(!v.lift(5), "dòng mở gần đây không kéo được");
    assert!(v.lift(0) && v.dragged() == Some((0, None)));
    v.drag_to(l.tiles[4].right - 5, l.tiles[4].top + 5);
    assert_eq!(shown(v.pins()), ["0 1 2", "3 4"], "chưa thả thì chưa đổi");
    assert!(v.release());
    assert_eq!(shown(v.pins()), ["1 2", "3 4 0"]);
    assert_eq!((v.selected(), v.dragged()), (4, None));
    assert_eq!(Pins::parse(&v.take_changed_pins().unwrap()).as_ref(), Some(v.pins()));
    // Thả lại chỗ cũ, thả ra ngoài, hay bỏ giữa chừng: không ghi gì.
    let l = v.layout();
    for x in [l.tiles[1].left + 5, l.tiles[1].right - 5] {
        v.lift(1);
        v.drag_to(x, l.tiles[1].top + 5);
        assert!(!v.release());
    }
    v.lift(1);
    v.drag_to(100, l.recents[0].top + 5);
    assert!(!v.release());
    v.lift(1);
    v.drag_to(5, 40);
    assert!(v.cancel_drag() && !v.release() && !v.cancel_drag());
    v.lift(1);
    v.stop();
    assert_eq!((v.dragged(), v.take_changed_pins()), (None, None));
}

#[test]
fn a_scrolled_board_drops_where_the_pointer_is() {
    let mut v = view(&[100], 0);
    v.lift(0);
    v.scroll(5);
    let offset = v.offset();
    let target = *v.layout().tiles.iter().find(|a| a.top >= offset).unwrap();
    v.drag_to(target.left + 5, target.top - offset + 5);
    let to = v.dragged().unwrap().1.unwrap().at;
    assert!(to > 0 && v.dragged().unwrap().0 == 0);
    assert!(v.release());
    assert_eq!(v.pins().position(&app("0").path), Some(to - 1));
    v.lift(1);
    v.drag_to(100, ROWS as i32 * 48);
    assert_eq!(v.dragged(), Some((1, None)), "ngoài phần đang thấy thì không thả được");
}

const LAYOUT: &str = r#"<LayoutModificationTemplate><Group Name="Làm việc">
<Tile AppUserModelID="b" Row="0" Column="0"/><Tile AppUserModelID="mất" Row="0" Column="2"/></Group></LayoutModificationTemplate>"#;

#[test]
fn an_empty_board_offers_what_windows_has_pinned() {
    let mut v = view(&[], 20);
    assert_eq!(v.len(), 6);
    v.invite_import();
    let offers = |v: &View| v.lines().filter(|l| matches!(l, Line::Offer(_))).count();
    assert_eq!((v.len(), offers(&v)), (6, 1), "vẫn vừa trong cửa sổ");
    let l = v.layout();
    assert!(l.height <= ROWS as i32 * 48);
    assert_eq!(v.home_spot(100, l.recents[5].top + 5), Some(HomeSpot::Line(5)));
    (0..9).for_each(|_| _ = v.arrow(Arrow::Down));
    assert_eq!((v.selected(), v.enter(How::Open)), (5, Action::Import));
    // Chỉ ở bảng ghim của menu Start.
    v.typed("a");
    assert_eq!(v.lines().filter(|l| matches!(l, Line::Offer(c) if c.main.starts_with("Lấy"))).count(), 0);
    v.typed("");
    v.enter_by(Door::Search, ROWS);
    v.look(Scope::All, "");
    assert_eq!((v.len(), offers(&v)), (8, 0));
    // Không có gì mở gần đây thì chỉ còn lời mời.
    let mut v = view(&[], 0);
    v.invite_import();
    assert_eq!((v.len(), v.layout().recent_title), (1, None));

    v.import(LAYOUT.as_bytes());
    assert!(v.footer().starts_with("Chưa đọc xong danh sách ứng dụng"), "{}", v.footer());
    v.set_apps(vec![App::new("Bản đồ".into(), r"shell:AppsFolder\b".into())]);
    v.import(b"xyz");
    assert!(v.footer().starts_with("Không đọc được") && v.take_changed_pins().is_none());
    v.import(LAYOUT.as_bytes());
    assert_eq!(v.footer(), "Đã ghim 1 app, bỏ qua 1 ô không mở được.");
    assert_eq!((shown(v.pins()), offers(&v), v.len()), (vec!["Bản đồ".to_owned()], 0, 1));
    assert!(v.take_changed_pins().is_some());
    v.import(LAYOUT.as_bytes());
    assert!(v.footer().starts_with("Menu Start của Windows không có thêm") && v.take_changed_pins().is_none());
}
