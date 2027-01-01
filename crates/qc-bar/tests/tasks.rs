//! Thứ tự, gộp nút, và cú bấm.

use qc_bar::tasks::{Act, Tasks};

fn app(w: usize) -> String {
    // 1x là một chương trình, 2x là chương trình khác.
    format!("app{}", w / 10)
}

#[test]
fn order_is_kept_and_windows_of_one_app_share_a_button() {
    let mut t = Tasks::default();
    assert_eq!(t.sync(&[10, 20, 11], app), (vec![10, 20, 11], true));
    let apps = |t: &Tasks| t.groups().into_iter().map(|g| g.windows).collect::<Vec<_>>();
    assert_eq!(apps(&t), [vec![10, 11], vec![20]]);
    // Windows liệt kê theo thứ tự trên dưới, vốn đổi liên tục; nút không được nhảy theo.
    assert_eq!(t.sync(&[20, 11, 10], |_| panic!("đã biết")), (vec![], false));
    assert_eq!(apps(&t), [vec![10, 11], vec![20]]);
    assert_eq!(t.sync(&[30, 20, 11], app), (vec![30], true));
    assert_eq!(apps(&t), [vec![20], vec![11], vec![30]]);
}

#[test]
fn one_click_shows_and_the_next_minimizes() {
    let mut t = Tasks::default();
    t.sync(&[10, 20, 21], app);
    let (one, two) = (t.groups()[0].clone(), t.groups()[1].clone());
    assert_eq!(t.click(&one, |_| false), Act::Show(10));
    assert!(t.activate(10));
    assert_eq!(t.click(&one, |_| false), Act::Minimize(10));
    assert_eq!(t.click(&one, |_| true), Act::Show(10), "đang dùng nhưng đã thu nhỏ");
    assert_eq!(t.click(&two, |_| false), Act::Choose(vec![20, 21]));
}

#[test]
fn flashing_stops_once_the_window_is_used() {
    let mut t = Tasks::default();
    t.sync(&[10, 20], app);
    t.activate(10);
    assert!(!t.flash(10), "đang dùng thì không cần gọi");
    assert!(t.flash(20));
    assert!(!t.flash(20));
    assert!(!t.flash(99));
    assert!(t.groups()[1].flashing);
    assert!(t.activate(20));
    assert!(!t.groups()[1].flashing && t.groups()[1].active);
    assert!(t.activate(99), "cửa sổ không có nút");
    assert!(t.groups().iter().all(|g| !g.active));
}

#[test]
fn pinned_apps_come_first_and_stay_when_closed() {
    let mut t = Tasks::default();
    t.pins = vec!["app3".into(), "app1".into()];
    t.sync(&[20, 10], app);
    let now: Vec<_> = t.groups().into_iter().map(|g| (g.app, g.windows)).collect();
    assert_eq!(now, [("app3".into(), vec![]), ("app1".into(), vec![10]), ("app2".into(), vec![20])]);
    assert_eq!(t.click(&t.groups()[0], |_| false), Act::Open);
    t.activate(0);
    assert!(!t.groups()[0].active, "chưa mở thì không thể đang dùng");
    t.sync(&[], app);
    assert_eq!(t.groups().len(), 2);
}
