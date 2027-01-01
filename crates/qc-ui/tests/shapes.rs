//! Góc bo và các ô tô màu.

use qc_ui::shapes::{Area, Mark, Picture, mix};

const WHITE: u32 = 0xFF_FFFF;

fn near(a: u32, b: u32, most: u32) -> bool {
    [16, 8, 0].iter().all(|s| (a >> s & 0xFF).abs_diff(b >> s & 0xFF) <= most)
}

#[test]
fn the_outline_follows_the_corners_and_the_middle_does_not_change() {
    let mut p = Picture::new(100, 60, 0x20_2020);
    p.outline(14, WHITE, 100);
    let at = |x: usize, y: usize| p.pixels[y * 100 + x];
    let line = mix(0x20_2020, WHITE, 100);
    for (x, y) in [(0, 0), (99, 0), (0, 59), (99, 59), (50, 0), (50, 59), (0, 30), (99, 30)] {
        assert!(near(at(x, y), line, 1), "viền {x},{y}: {:06X}", at(x, y));
    }
    for (x, y) in [(50, 1), (1, 30), (98, 30), (14, 14), (50, 30)] {
        assert_eq!(at(x, y), 0x20_2020, "trong {x},{y}");
    }
}

#[test]
fn covering_stays_inside_the_picture() {
    let mut p = Picture::new(20, 20, 0);
    p.cover(Area { left: -5, top: 4, right: 40, bottom: 16 }, 4, WHITE, 255);
    assert_eq!((p.pixels[0], p.pixels[10 * 20 + 10]), (0, WHITE));
    let mut p = Picture::new(20, 20, 0);
    p.cover(Area { left: 0, top: 0, right: 20, bottom: 20 }, 8, WHITE, 255);
    assert_eq!((p.pixels[0], p.pixels[10], p.pixels[200]), (0, WHITE, WHITE));
}

/// Mỗi ký hiệu nằm trọn trong ô của nó, có nét và có chỗ trống; nút nguồn đối xứng hai bên.
#[test]
fn marks_are_drawn_inside_their_square() {
    let all = Area { left: 0, top: 0, right: 60, bottom: 60 };
    for (mark, side) in [Mark::Moon, Mark::Turn, Mark::Power].into_iter().flat_map(|m| [(m, 18), (m, 36), (m, 54)]) {
        let mut p = Picture::new(60, 60, 0);
        p.mark(mark, all, side, 1.9, WHITE);
        let at = |x: i32, y: i32| p.pixels[(y * 60 + x) as usize];
        let edge = (60 - side) / 2;
        let mut full = 0;
        for (x, y) in (0..60).flat_map(|y| (0..60).map(move |x| (x, y))) {
            let inside = [x, y].iter().all(|n| (edge..60 - edge).contains(n));
            assert!(inside || at(x, y) == 0, "{mark:?} {side}: tràn ra {x},{y}");
            full += i32::from(at(x, y) == WHITE);
            assert!(mark != Mark::Power || near(at(x, y), at(59 - x, y), 1), "{side}: lệch ở {x},{y}");
        }
        assert!((side * side / 20..side * side / 2).contains(&full), "{mark:?} {side}: {full} điểm");
    }
}
