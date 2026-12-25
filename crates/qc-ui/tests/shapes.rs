//! Góc bo và các ô tô màu.

use qc_ui::shapes::{Area, Picture, mix};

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
