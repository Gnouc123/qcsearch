//! Nền mờ và góc bo.

use qc_ui::glass::{Area, Picture, Tint, mix};

const WHITE: u32 = 0xFF_FFFF;

fn tint(color: u32, alpha: u32) -> Tint {
    Tint { color, alpha, sheen: 0, fade: 0 }
}

fn near(a: u32, b: u32, most: u32) -> bool {
    [16, 8, 0].iter().all(|s| (a >> s & 0xFF).abs_diff(b >> s & 0xFF) <= most)
}

#[test]
fn a_plain_background_only_takes_the_tint() {
    for (width, height, radius) in [(1, 1, 30), (7, 3, 30), (200, 90, 30), (131, 77, 60)] {
        let out = Picture::new(width, height, 0x80_8080).blurred(radius, tint(0, 128));
        assert_eq!((out.width, out.height, out.pixels.len()), (width, height, width * height));
        let want = mix(0x80_8080, 0, 128);
        assert!(out.pixels.iter().all(|p| near(*p, want, 1)), "{width}x{height}: {:06X}", out.pixels[0]);
    }
    assert!(Picture::new(0, 0, 0).blurred(30, tint(0, 128)).pixels.is_empty());
}

#[test]
fn light_falls_from_the_top_and_colours_get_livelier() {
    let light = Tint { color: 0x20_2020, alpha: 200, sheen: 40, fade: 50 };
    let out = Picture::new(40, 100, 0x30_60_C0).blurred(20, light);
    let row = |y: usize| Picture { width: 40, height: 4, pixels: out.pixels[y * 40..(y + 4) * 40].to_vec() }.average();
    assert!(row(0) & 0xFF > row(20) & 0xFF && row(20) & 0xFF > row(50) & 0xFF);
    assert!(near(row(50), row(90), 1), "dưới vùng sáng thì đều màu");
    let plain = mix(0x30_60_C0, 0x20_2020, 200);
    assert!(row(90) & 0xFF > plain & 0xFF, "{:06X} {plain:06X}", row(90));
    let white = Picture::new(8, 8, WHITE).blurred(20, Tint { color: WHITE, ..light });
    assert!(white.pixels.iter().all(|p| near(*p, WHITE, 1)), "không được tràn số");
}

#[test]
fn a_sharp_edge_becomes_a_gentle_slope() {
    let mut p = Picture::new(300, 60, 0);
    for row in p.pixels.chunks_mut(300) {
        row[150..].fill(WHITE);
    }
    let out = p.blurred(30, tint(0, 0));
    let row = &out.pixels[30 * 300..31 * 300];
    assert!(row.windows(2).all(|w| (w[1] & 0xFF) + 1 >= (w[0] & 0xFF) && (w[1] & 0xFF) < (w[0] & 0xFF) + 16));
    assert!(near(row[0], 0, 2) && near(row[299], WHITE, 2) && near(row[150], 0x80_8080, 16), "{:06X}", row[150]);
}

#[test]
fn corners_show_what_is_behind_and_the_middle_does_not_change() {
    let behind = Picture::new(100, 80, 0x00_FF00);
    let mut p = Picture::new(100, 60, 0x20_2020);
    p.round(14, (WHITE, 100, 100), Some(&behind));
    let at = |x: usize, y: usize| p.pixels[y * 100 + x];
    for (x, y) in [(0, 0), (99, 0), (0, 59), (99, 59)] {
        assert_eq!(at(x, y), 0x00_FF00, "góc {x},{y}");
    }
    let line = mix(0x20_2020, WHITE, 100);
    for (x, y) in [(50, 0), (50, 59), (0, 30), (99, 30)] {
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

#[test]
fn a_cut_part_keeps_its_size() {
    let mut p = Picture::new(4, 4, 1);
    p.pixels[5] = 9;
    let c = p.cut(Area { left: 1, top: 1, right: 6, bottom: 2 });
    assert_eq!((c.width, c.height, c.pixels), (5, 1, vec![9, 1, 1, 1, 1]));
    assert_eq!(Picture::new(3, 3, 0x10_2030).average(), 0x10_2030);
}
