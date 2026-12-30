use qc_ui::format::{count, date, size, split_path};
use qc_ui::lru::Lru;

#[test]
fn sizes_look_like_file_explorer() {
    let cases = [
        (0, "0 byte"),
        (1023, "1.023 byte"),
        (1024, "1 KB"),
        (1536, "1,5 KB"),
        (1024 * 1024 - 1, "1 MB"),
        (10 << 20, "10 MB"),
        (1288490189, "1,2 GB"),
        (5 << 40, "5 TB"),
    ];
    for (n, want) in cases {
        assert_eq!(size(n), want, "{n}");
    }
}

#[test]
fn dates_are_day_month_year_in_local_time() {
    assert_eq!(date(0, 0), "01/01/1970");
    // 31/12/2026 17:00 UTC là 01/01/2027 ở Việt Nam.
    assert_eq!(date(1_798_736_400, 25200), "01/01/2027");
    assert_eq!(date(1_709_164_800, 0), "29/02/2024");
    assert_eq!(date(0, -3600), "31/12/1969");
}

#[test]
fn counts_are_grouped_by_thousands() {
    assert_eq!([count(0), count(999), count(1000), count(1_234_567)], ["0", "999", "1.000", "1.234.567"]);
}

#[test]
fn paths_split_into_name_and_folder() {
    assert_eq!(split_path(br"D:\Kho\a.txt"), (&br"a.txt"[..], &br"D:\Kho"[..]));
    assert_eq!(split_path(br"D:\a.txt"), (&br"a.txt"[..], &br"D:\"[..]));
    assert_eq!(split_path(br"D:"), (&br"D:"[..], &b""[..]));
}

#[test]
fn the_cache_forgets_the_least_recently_used() {
    let mut c = Lru::new(2);
    c.put("a", 1);
    c.put("b", 2);
    assert_eq!(c.get(&"a").copied(), Some(1));
    c.put("c", 3);
    assert_eq!((c.get(&"b").copied(), c.get(&"a").copied(), c.get(&"c").copied()), (None, Some(1), Some(3)));
    c.put("a", 9);
    assert_eq!((c.get(&"a").copied(), c.get(&"c").copied()), (Some(9), Some(3)));
}

#[test]
fn footer_keys_and_notes_are_told_apart() {
    use qc_ui::format::footer_parts;
    let (keys, notes) = footer_parts("3 kết quả   Enter: mở   Ctrl+Enter: mở thư mục chứa   (đang đọc ổ D:)");
    assert_eq!(keys, [("Enter", "mở"), ("Ctrl+Enter", "mở thư mục chứa")]);
    assert_eq!(notes, ["3 kết quả", "(đang đọc ổ D:)"]);
    let (keys, notes) = footer_parts("Gõ để tìm   Chuột phải: sắp xếp, bỏ ghim   ↑: lịch sử   Ctrl+dấu phẩy: Cài đặt");
    assert_eq!(keys, [("Chuột phải", "sắp xếp, bỏ ghim"), ("↑", "lịch sử"), ("Ctrl+dấu phẩy", "Cài đặt")]);
    assert_eq!(notes, ["Gõ để tìm"]);
    assert_eq!(footer_parts("Enter: chép nghĩa   Dữ liệu: FVDP, OVDP").1, ["Dữ liệu: FVDP, OVDP"]);
    assert_eq!(footer_parts("(không đọc được ổ D: ổ bị khóa)").1, ["(không đọc được ổ D: ổ bị khóa)"]);
}
