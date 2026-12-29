//! Chỗ của ô đè lên nút Start và của menu.

use qc_ui::place::*;
use qc_ui::shapes::Area;

const SCREEN: Area = Area { left: 0, top: 0, right: 1366, bottom: 768 };

#[test]
fn hidden_taskbar_is_left_alone() {
    assert!(is_reachable(&Area::new(0, 728, 48, 768), &SCREEN));
    assert!(!is_reachable(&Area::new(0, 766, 48, 806), &SCREEN), "tự ẩn, còn 2 điểm ảnh");
    assert!(is_reachable(&Area::new(0, 748, 48, 788), &SCREEN), "đang trượt ra, thấy đúng nửa");
    assert!(!is_reachable(&Area::new(5, 5, 5, 40), &SCREEN), "khung rỗng");
    assert!(!is_reachable(&Area::new(2000, 728, 2048, 768), &SCREEN), "ngoài màn hình");
}

#[test]
fn full_screen_is_told_from_maximized() {
    assert!(is_full_screen(&SCREEN, &SCREEN, false, "Chrome_WidgetWin_1"));
    assert!(!is_full_screen(&Area::new(-8, -8, 1374, 776), &SCREEN, true, "Chrome_WidgetWin_1"), "taskbar tự ẩn");
    assert!(!is_full_screen(&Area::new(0, 0, 1366, 728), &SCREEN, false, "Notepad"));
    assert!(!is_full_screen(&SCREEN, &SCREEN, false, "WorkerW"), "hình nền");
    let second = Area::new(1366, 0, 3286, 1080);
    assert!(!is_full_screen(&SCREEN, &second, false, "Game"), "game ở màn hình kia");
}

#[test]
fn the_menu_sits_next_to_the_taskbar_on_every_edge() {
    let at = |button, taskbar| menu_corner(&button, &taskbar, &SCREEN, 300, 200);
    assert_eq!(at(Area::new(0, 728, 48, 768), Area::new(0, 728, 1366, 768)), (0, 528), "dưới");
    assert_eq!(at(Area::new(0, 0, 48, 40), Area::new(0, 0, 1366, 40)), (0, 40), "trên");
    assert_eq!(at(Area::new(0, 0, 62, 40), Area::new(0, 0, 62, 768)), (62, 0), "trái");
    assert_eq!(at(Area::new(1304, 0, 1366, 40), Area::new(1304, 0, 1366, 768)), (1004, 0), "phải");
}

#[test]
fn the_menu_stays_on_its_monitor() {
    let left = Area::new(-1920, 0, 0, 1080);
    let bar = Area::new(-1920, 1040, 0, 1080);
    assert_eq!(menu_corner(&Area::new(-1920, 1040, -1872, 1080), &bar, &left, 300, 200), (-1920, 840));
    assert_eq!(menu_corner(&Area::new(-48, 1040, 0, 1080), &bar, &left, 300, 200), (-300, 840), "nút ở mép phải");
    assert_eq!(menu_corner(&Area::new(-48, 1040, 0, 1080), &bar, &left, 5000, 5000), (-1920, 0));
}
