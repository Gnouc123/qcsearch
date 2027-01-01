//! Chia chỗ trên thanh.

use qc_bar::layout::*;

fn right() -> Right {
    Right { drawer: true, icons: 4, status: vec![Status::Network, Status::Volume, Status::Battery], clock: 90 }
}

#[test]
fn nothing_overlaps_or_leaves_the_bar() {
    for (width, height, dpi) in [(1920, 46, 144), (1366, 40, 96), (3840, 80, 192), (800, 40, 96), (200, 40, 96)] {
        for tasks in [0, 1, 20, 100] {
            let l = Layout::new(width, height, dpi, tasks, &right());
            let mut last = l.start.right;
            // Màn hình hẹp quá thì phần bên phải được giữ đủ, chỉ nút cửa sổ bị bớt.
            for (spot, a) in &l.spots {
                if width >= 800 {
                    assert!(a.left >= last, "{spot:?} ở {width}, {tasks} nút");
                }
                assert!(a.width() > 0 && a.right <= width && a.height() == height, "{spot:?}");
                last = a.right;
            }
            let more = l.area(Spot::More).is_some();
            assert!(l.shown == tasks || more || width < 800, "{tasks} nút ở {width}: thiếu nút mà không báo");
            assert!(!(l.shown == tasks && more));
        }
    }
}

#[test]
fn buttons_shrink_before_any_is_hidden() {
    let wide = |tasks| Layout::new(1366, 40, 96, tasks, &right()).area(Spot::Task(0)).unwrap().width();
    assert_eq!(wide(5), 48);
    assert!((32..48).contains(&wide(25)));
    assert_eq!(Layout::new(1366, 40, 96, 25, &right()).shown, 25);
    let many = Layout::new(1366, 40, 96, 100, &right());
    assert!((20..40).contains(&many.shown), "{}", many.shown);
}

#[test]
fn points_find_their_spot() {
    let l = Layout::new(1920, 46, 144, 3, &right());
    for (spot, a) in &l.spots {
        assert_eq!(l.at(a.left, 0), Some(*spot));
        assert_eq!(l.at(a.right - 1, 45), Some(*spot));
    }
    assert_eq!(l.at(l.start.left, 5), None, "nút Start là cửa sổ riêng");
    assert_eq!(l.at(1919, 45), Some(Spot::Desktop), "góc màn hình là chỗ dễ bấm nhất");
}

#[test]
fn a_dropped_icon_lands_between_its_neighbours() {
    let l = Layout::new(1920, 40, 96, 3, &right());
    let (first, last) = (l.area(Spot::Tray(0)).unwrap(), l.area(Spot::Tray(3)).unwrap());
    assert_eq!(l.tray_place(first.left + 1), Some(0));
    assert_eq!(l.tray_place(first.right - 1), Some(1));
    assert_eq!(l.tray_place(last.right - 1), Some(4));
    assert_eq!(l.tray_place(100), None);
    let none = Layout::new(1920, 40, 96, 3, &Right { icons: 0, ..right() });
    let network = none.area(Spot::Status(Status::Network)).unwrap();
    assert_eq!(none.tray_place(network.left), Some(0), "chưa có biểu tượng nào vẫn thả được");
}
