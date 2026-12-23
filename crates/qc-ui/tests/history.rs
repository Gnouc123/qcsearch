//! Lịch sử: ghi, xóa, giới hạn, và file hỏng.

use qc_ui::history::{History, Item, MAX_OPENED, MAX_QUERIES, Past, Saver, load};

fn file(path: &str) -> Item {
    Item { path: path.as_bytes().to_vec(), app: None, is_dir: false }
}

fn app(name: &str) -> Item {
    Item { path: format!("shell:AppsFolder\\{name}").into_bytes(), app: Some(name.into()), is_dir: false }
}

fn shown(h: &History) -> Vec<String> {
    let text = |p: Past| match p {
        Past::Query(q) => format!("? {q}"),
        Past::Opened(i, _) => i.app.unwrap_or_else(|| String::from_utf8_lossy(&i.path).into_owned()),
    };
    h.recent().into_iter().map(text).collect()
}

#[test]
fn the_newest_comes_first_and_nothing_repeats() {
    let mut h = History::default();
    h.add("hoa don", file(r"D:\a.pdf"), 100);
    h.add("zalo", app("Zalo"), 200);
    h.add("", file(r"D:\b.pdf"), 300);
    h.add(" hoa don ", file(r"D:\a.pdf"), 400);
    assert_eq!(shown(&h), [r"D:\a.pdf", "? hoa don", r"D:\b.pdf", "Zalo", "? zalo"]);
}

#[test]
fn often_and_recently_opened_items_get_a_bonus() {
    let mut h = History::default();
    h.add("", file(r"D:\a.pdf"), 1000);
    h.add("", app("Zalo"), 1000);
    let once = h.boost(br"D:\a.pdf", 1000);
    h.add("", file(r"D:\a.pdf"), 1000);
    assert!(once > 0 && h.boost(br"D:\a.pdf", 1000) > once);
    assert_eq!(h.boost(br"D:\la.pdf", 1000), 0);
    // Đồng hồ bị chỉnh lùi cũng không sao.
    assert!(h.boost(br"D:\a.pdf", 5) > 0);
    let usage = h.usage(1000);
    assert_eq!(usage, [(br"D:\a.pdf".to_vec(), h.boost(br"D:\a.pdf", 1000))], "ứng dụng không gửi cho dịch vụ");
}

#[test]
fn old_entries_make_room_for_new_ones() {
    let mut h = History::default();
    for i in 0..MAX_OPENED as u64 + 10 {
        h.add(&format!("q{i}"), file(&format!(r"D:\{i}")), i);
    }
    let all = shown(&h);
    assert_eq!(all.len(), MAX_OPENED + MAX_QUERIES);
    assert_eq!(all[0], format!(r"D:\{}", MAX_OPENED + 9));
    assert!(!all.contains(&r"D:\9".to_owned()) && all.contains(&r"D:\10".to_owned()));
}

#[test]
fn entries_can_be_removed_one_by_one_or_all_at_once() {
    let mut h = History::default();
    h.add("a", file(r"D:\a"), 1);
    h.add("b", file(r"D:\b"), 2);
    for past in h.recent() {
        if matches!(&past, Past::Query(q) if q == "a") || matches!(&past, Past::Opened(i, _) if i.path == br"D:\b") {
            h.remove(&past);
        }
    }
    assert_eq!(shown(&h), ["? b", r"D:\a"]);
    h.clear();
    assert!(h.is_empty());
}

#[test]
fn the_history_survives_saving() {
    let mut h = History::default();
    h.add("số lô\t42 \\n", file("D:\\Kho\\Hóa đơn.pdf"), 1_800_000_000);
    h.add("", app("Máy tính"), 5_000_000_000);
    h.add("", Item { path: b"D:\\\xED\xA0\x80 \n\t\\".to_vec(), app: None, is_dir: true }, 7);
    assert_eq!(History::parse(&h.encode()), h);
    assert_eq!(History::parse(&History::default().encode()), History::default());
}

#[test]
fn a_damaged_file_never_crashes_and_keeps_what_is_readable() {
    let mut h = History::default();
    h.add("mot", file(r"D:\a"), 1);
    h.add("hai", file(r"D:\b"), 2);
    let good = h.encode();
    for i in 0..good.len() {
        for v in [0, b'\n', b'\t', b'\\', 0xFF] {
            let mut bad = good.clone();
            bad[i] = v;
            _ = History::parse(&bad);
        }
        _ = History::parse(&good[..i]);
    }
    let mut bad = good.clone();
    bad.extend(b"o\tx\ty\n\xFF\xFE\n");
    assert_eq!(History::parse(&bad), h);
    assert!(History::parse(b"MZ\0\0 khong phai lich su").is_empty());
}

#[test]
fn the_file_is_written_in_the_background_and_read_back() {
    let folder = std::env::temp_dir().join(format!("QCsearch-lich-su-{}", std::process::id()));
    let path = folder.join("con cua no").join("history.txt");
    assert!(load(&path).is_empty(), "chưa có file");
    let mut h = History::default();
    let saver = Saver::new(path.clone());
    for i in 0..50 {
        h.add(&format!("q{i}"), file(r"D:\a"), i);
        saver.save(h.encode());
    }
    // Thoát chương trình phải chờ ghi xong bản cuối.
    drop(saver);
    assert_eq!(load(&path), h);
    assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "không để lại file tạm");
    std::fs::write(&path, [0xFF; 100]).unwrap();
    assert!(load(&path).is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}
