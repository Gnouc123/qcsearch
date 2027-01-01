//! Gói biểu tượng: đúng, cụt, dài, rác; và chỗ của biểu tượng.

use qc_bar::glyph::Glyph;
use qc_bar::shelf::{Owner, Shelf};
use qc_bar::tray_message::*;
use qc_look::shapes::Picture;

const SIZE: usize = 964;

fn packet(what: u32, window: u32, number: u32, flags: u32) -> Vec<u8> {
    let mut d = vec![0u8; SIZE];
    for (at, n) in [(0, 0x3475_3423), (4, what), (8, 956), (12, window), (16, number), (20, flags)] {
        put(&mut d, at, n);
    }
    d
}

fn put(d: &mut [u8], at: usize, n: u32) {
    d[at..at + 4].copy_from_slice(&n.to_le_bytes());
}

fn put_text(d: &mut [u8], at: usize, text: &str) {
    for (i, u) in text.encode_utf16().enumerate() {
        d[at + 2 * i..at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
    }
}

#[test]
fn a_full_packet_is_read() {
    let mut d = packet(0, 0x1234, 7, 1 | 2 | 4 | 8 | 16);
    put(&mut d, 24, 0x401);
    put(&mut d, 28, 0xABCD);
    put_text(&mut d, 32, "Bộ gõ");
    put(&mut d, 288, 1);
    put(&mut d, 292, 1);
    put_text(&mut d, 296, "Lời");
    put_text(&mut d, 812, "Tiêu đề");
    let Some(Message::Add(id, c)) = parse(&d) else { panic!() };
    assert_eq!(id, Id { window: 0x1234, number: 7, guid: 0 });
    assert_eq!(
        (c.callback, c.icon, c.tip.as_deref(), c.hidden),
        (Some(0x401), Some(0xABCD), Some("Bộ gõ"), Some(true))
    );
    assert_eq!(c.balloon, Some(("Tiêu đề".into(), "Lời".into())));
    // Cờ không bật thì phần đó không được đọc.
    put(&mut d, 20, 0);
    assert_eq!(parse(&d), Some(Message::Add(id, Change::default())));
}

#[test]
fn text_without_an_end_stops_at_its_box() {
    let mut d = packet(1, 1, 1, 4);
    put_text(&mut d, 32, &"x".repeat(128));
    put(&mut d, 288, 0x0041_0041);
    let Some(Message::Modify(_, c)) = parse(&d) else { panic!() };
    assert_eq!(c.tip.unwrap(), "x".repeat(128));
}

#[test]
fn wrong_packets_are_dropped_whole() {
    let good = packet(0, 1, 1, 0xFFFF_FFFF);
    assert!(parse(&good).is_some());
    for len in [0, 3, 24, 288, 808, 944, 959] {
        assert_eq!(parse(&good[..len]), None, "{len} byte");
    }
    assert_eq!(parse(&[good.clone(), vec![0; 5000]].concat()), None);
    assert_eq!(parse(&packet(9, 1, 1, 0)), None);
    let mut d = good;
    put(&mut d, 0, 1);
    assert_eq!(parse(&d), None);
    assert_eq!(parse_place(&d), None);
}

/// Kế hoạch đòi một triệu gói ngẫu nhiên.
#[test]
fn a_million_random_packets_do_no_harm() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut d = packet(0, 1, 1, 0);
    let mut shelf = Shelf::default();
    let mut read = 0;
    for i in 0..1_000_000u32 {
        for _ in 0..4 {
            let n = next();
            let at = (n >> 8) as usize % d.len();
            d[at] = n as u8;
        }
        put(&mut d, 0, 0x3475_3423);
        put(&mut d, 4, next() as u32 % 6);
        put(&mut d, 12, next() as u32 % 50);
        let len = if i % 5 == 0 { next() as usize % d.len() } else { d.len() };
        _ = parse_place(&d[..len]);
        if let Some(m) = parse(&d[..len]) {
            read += 1;
            let owner = |w| (w % 3 != 0).then(|| Owner { process: w, program: format!("p{w}.exe") });
            shelf.apply(m, owner, |_| None);
        }
        if i % 1000 == 0 {
            shelf.sweep(|w| w % 2 == 0);
            _ = Shelf::load(&shelf.save());
        }
    }
    assert!(read > 500_000, "{read}");
}

#[test]
fn clicks_speak_the_version_the_app_asked_for() {
    let at = (100, 1060);
    assert_eq!(mouse_messages(0, 7, Mouse::RightUp, at), [(7, 0x205)]);
    assert_eq!(mouse_messages(3, 7, Mouse::RightUp, at), [(7, 0x205), (7, 0x7B)]);
    let place = 1060 << 16 | 100;
    assert_eq!(mouse_messages(4, 7, Mouse::LeftUp, at), [(place, 7 << 16 | 0x202), (place, 7 << 16 | 0x400)]);
    assert_eq!(mouse_messages(4, 7, Mouse::LeftDouble, at), [(place, 7 << 16 | 0x203)]);
}

fn add(shelf: &mut Shelf, window: u32, program: &str) -> Id {
    let d = packet(0, window, 1, 0);
    let owner = |process| Some(Owner { process, program: program.into() });
    assert!(shelf.apply(parse(&d).unwrap(), owner, |_| None));
    Id { window, number: 1, guid: 0 }
}

fn names(shelf: &Shelf, shown: bool) -> Vec<&str> {
    shelf.list(shown).into_iter().map(|i| i.key.split('|').next().unwrap()).collect()
}

#[test]
fn places_survive_restarts() {
    let mut s = Shelf::default();
    let ids = [(1, "a"), (2, "b"), (3, "c")].map(|(w, p)| add(&mut s, w, p));
    assert_eq!(names(&s, true), ["a", "b", "c"]);
    assert!(s.place(&ids[2], true, 0));
    assert_eq!(names(&s, true), ["c", "a", "b"]);
    assert!(s.place(&ids[0], false, 0));
    assert_eq!((names(&s, true), names(&s, false)), (vec!["c", "b"], vec!["a"]));
    assert!(!s.place(&ids[2], true, 0), "thả lại đúng chỗ");

    let mut again = Shelf::load(&(s.save() + "hỏng\nan\t\n"));
    for (w, p) in [(11, "a"), (12, "b"), (13, "c"), (14, "d")] {
        add(&mut again, w, p);
    }
    assert_eq!((names(&again, true), names(&again, false)), (vec!["c", "b", "d"], vec!["a"]));
}

#[test]
fn icons_come_and_go() {
    let mut s = Shelf::default();
    let id = add(&mut s, 5, "a");
    let hide = |on: u32| {
        let mut d = packet(1, 5, 1, 8);
        put(&mut d, 288, on);
        put(&mut d, 292, 1);
        parse(&d).unwrap()
    };
    assert!(s.apply(hide(1), |_| None, |_| None));
    assert!(s.list(true).is_empty());
    assert!(s.apply(hide(0), |_| None, |_| None));
    assert_eq!(s.list(true).len(), 1);
    assert!(s.apply(parse(&packet(2, 5, 1, 0)).unwrap(), |_| None, |_| None));
    assert!(s.find(&id).is_none());

    // Sửa một biểu tượng có từ trước khi thanh chạy thì coi như thêm.
    let owner = |process| Some(Owner { process, program: "cũ".into() });
    assert!(s.apply(parse(&packet(1, 9, 1, 2)).unwrap(), owner, |_| None));
    assert!(s.sweep(|_| false) && s.list(true).is_empty());
}

#[test]
fn the_speaker_of_windows_is_not_shown_twice() {
    let mut d = packet(0, 5, 1, 32);
    let guid = [0x73, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
    d[944..960].copy_from_slice(&guid);
    let mut s = Shelf::default();
    let owner = |process| Some(Owner { process, program: "explorer.exe".into() });
    assert!(!s.apply(parse(&d).unwrap(), owner, |_| None));
    d[944] = 0x78;
    assert!(s.apply(parse(&d).unwrap(), owner, |_| None), "rút USB an toàn vẫn hiện");
}

#[test]
fn glyphs_keep_their_color_when_resized() {
    let red = Glyph::new(32, &[0xFFFF_0000; 32 * 32], None).unwrap();
    for side in [16, 24, 30, 36, 48] {
        let g = red.resized(side);
        assert_eq!(g.side(), side);
        let mut p = Picture::new(side, side, 0x00_FFFF);
        g.draw(&mut p, 0, 0);
        assert!(p.pixels.iter().all(|c| *c == 0xFF_0000), "cạnh {side}");
    }
    // Hình kiểu cũ: không có độ đậm, mặt nạ cho biết chỗ trong suốt.
    let old = Glyph::new(2, &[0x00FF00; 4], Some(&[true, false, false, false])).unwrap();
    let mut p = Picture::new(3, 3, 0x12_3456);
    old.draw(&mut p, 2, 2);
    old.draw(&mut p, -1, 0);
    assert_eq!(p.pixels, [0x00FF00, 0x123456, 0x123456, 0x00FF00, 0x123456, 0x123456, 0x123456, 0x123456, 0x123456]);
    assert_eq!(Glyph::new(3, &[0; 4], None), None);
}

/// Cỡ gói đo được trên Windows 10 (19044).
#[test]
fn packets_from_windows_10_are_longer_and_still_read() {
    let mut data = vec![0u8; 1484];
    data[..4].copy_from_slice(&0x3475_3423u32.to_le_bytes());
    data[12..16].copy_from_slice(&7u32.to_le_bytes());
    data[20..24].copy_from_slice(&1u32.to_le_bytes());
    data[24..28].copy_from_slice(&0x8001u32.to_le_bytes());
    let Some(Message::Add(id, change)) = parse(&data) else { panic!("không đọc được") };
    assert_eq!((id.window, change.callback), (7, Some(0x8001)));
}
