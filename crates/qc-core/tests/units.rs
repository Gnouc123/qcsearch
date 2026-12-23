//! Đổi đơn vị (SPEC mục 10.4).

use qc_core::units::convert;

fn result(text: &str) -> String {
    convert(text).unwrap_or_else(|| panic!("{text}: không hiểu")).main.replace('\u{A0}', " ")
}

#[test]
fn every_group_converts() {
    for (text, want) in [
        ("5 ft sang m", "1,524 m"),
        ("5 ft to m", "1,524 m"),
        ("5ft=m", "1,524 m"),
        ("5 FT = M", "1,524 m"),
        ("1 dặm sang km", "1,609344 km"),
        ("12 inch sang cm", "30,48 cm"),
        ("12\" sang cm", "30,48 cm"),
        ("1 lb sang kg", "0,45359237 kg"),
        ("1,5 tấn sang kg", "1 500 kg"),
        ("2 tạ sang yến", "20 yến"),
        ("3 lạng sang g", "300 g"),
        ("1 m3 sang lít", "1 000 lít"),
        ("1 m³ sang l", "1 000 lít"),
        ("1 gallon sang l", "3,785411784 lít"),
        ("1 ha sang m2", "10 000 m²"),
        ("100 F sang C", "≈ 37,78 °C"),
        ("-40 °C sang °F", "-40 °F"),
        ("0 độ C sang K", "273,15 K"),
        ("36 km/h sang m/s", "10 m/s"),
        ("1 knot sang km/h", "1,852 km/h"),
        ("90 phút sang giờ", "1,5 giờ"),
        ("1 tuần sang giờ", "168 giờ"),
        ("1.000.000 g sang kg", "1 000 kg"),
        ("1 GB sang MB", "1 000 MB"),
        ("1 GiB sang MiB", "1 024 MiB"),
        ("1 gib sang mb", "1 073,741824 MB"),
        ("1 byte sang bit", "8 bit"),
    ] {
        assert_eq!(result(text), want, "{text}");
    }
}

#[test]
fn the_note_names_both_units_and_tells_mb_from_mib() {
    let note = |t| convert(t).unwrap().note.replace('\u{A0}', " ");
    assert_eq!(note("5 ft sang m"), "5 ft (foot) sang m (mét)");
    let data = note("1 mib sang mb");
    assert!(data.contains("1 MiB = 1 048 576 byte") && data.contains("1 MB = 1 000 000 byte"), "{data}");
}

#[test]
fn the_number_alone_is_copied() {
    assert_eq!(convert("1,5 tấn sang kg").unwrap().copy.unwrap(), "1500");
}

#[test]
fn impossible_conversions_are_explained() {
    for (text, why) in [("5 kg sang m", "khối lượng"), ("-300 C sang F", "độ không tuyệt đối")] {
        let r = convert(text).unwrap();
        assert!(r.main.contains(why), "{text}: {}", r.main);
        assert_eq!(r.copy, None);
    }
}

#[test]
fn other_text_is_left_alone() {
    for text in [
        "",
        "5 ft",
        "5 ft sang",
        "sang m",
        "ft sang m",
        "5 xyz sang m",
        "5 m sang nha",
        "2 to 3",
        "a=b",
        "=",
        "5+3=",
        "1.2.3 m sang cm",
    ] {
        assert_eq!(convert(text), None, "{text}");
    }
}
