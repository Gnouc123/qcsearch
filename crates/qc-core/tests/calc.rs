//! Máy tính (SPEC mục 10.3).

use qc_core::calc::calculate;

/// Kết quả đúng như hiện ra, khoảng trắng nhóm nghìn viết thành dấu cách thường.
fn result(text: &str) -> String {
    calculate(text).unwrap_or_else(|| panic!("{text}: không hiểu")).main.replace('\u{A0}', " ")
}

fn echo(text: &str) -> String {
    calculate(text).unwrap().note.replace('\u{A0}', " ")
}

#[test]
fn arithmetic_follows_the_usual_order() {
    for (text, want) in [
        ("15% * 200", "= 30"),
        ("2+3*4", "= 14"),
        ("(2+3)*4", "= 20"),
        ("10-4-3", "= 3"),
        ("100/5/2", "= 10"),
        ("2^3^2", "= 512"),
        ("-2^2", "= -4"),
        ("2^-1", "= 0,5"),
        ("2*-3", "= -6"),
        ("7 × 6", "= 42"),
        ("7 ÷ 2", "= 3,5"),
        ("5+3=", "= 8"),
        ("0,1+0,2", "= 0,3"),
        ("10/3", "≈ 3,33333333333"),
        ("999999*1000", "= 999 999 000"),
        ("2^100", "≈ 1,26765060023 × 10^30"),
        ("1-1", "= 0"),
    ] {
        assert_eq!(result(text), want, "{text}");
    }
}

#[test]
fn functions_work_in_degrees() {
    for (text, want) in [
        ("sqrt(16)", "= 4"),
        ("căn(16)", "= 4"),
        ("căn 16 + 1", "= 5"),
        ("√9", "= 3"),
        ("can(2*8)", "= 4"),
        ("abs(-5)", "= 5"),
        ("sin(30)", "= 0,5"),
        ("SIN(180)", "= 0"),
        ("cos(60)", "= 0,5"),
        ("tan(45)", "= 1"),
        ("log(1000)", "= 3"),
        ("ln(1)", "= 0"),
        ("2*pi", "≈ 6,28318530718"),
    ] {
        assert_eq!(result(text), want, "{text}");
    }
    assert!(echo("sin(30)").contains("30°"));
}

/// Bớt hay thêm phần trăm là phần trăm của số đứng trước, như máy tính bỏ túi.
#[test]
fn adding_a_percentage_means_of_what_came_before() {
    assert_eq!(result("200 + 10%"), "= 220");
    assert_eq!(echo("200 + 10%"), "200 + 10% của 200");
    assert_eq!(result("100 + 50 - 10%"), "= 135");
    assert_eq!(result("200 * 10% + 1"), "= 21");
}

#[test]
fn numbers_use_either_decimal_mark_and_the_reading_is_shown() {
    for (text, value, reading) in [
        ("1,5*2", "= 3", "1,5 × 2"),
        ("1.5*2", "= 3", "1,5 × 2"),
        ("1.000*2", "= 2", "1 × 2"),
        ("1.000.000*2", "= 2 000 000", "1 000 000 × 2"),
        ("1,000,000*2", "= 2 000 000", "1 000 000 × 2"),
        ("1.234,5*2", "= 2 469", "1 234,5 × 2"),
        ("1,234.5*2", "= 2 469", "1 234,5 × 2"),
        (",5*2", "= 1", "0,5 × 2"),
    ] {
        assert_eq!((result(text).as_str(), echo(text).as_str()), (value, reading), "{text}");
    }
}

#[test]
fn the_copied_number_has_no_grouping() {
    assert_eq!(calculate("1000*1000,5").unwrap().copy.unwrap(), "1000500");
    assert_eq!(calculate("1000*1,0005").unwrap().copy.unwrap(), "1000,5");
    assert_eq!(calculate("2^100").unwrap().copy.unwrap(), "1,26765060023E+30");
    assert_eq!(calculate("0-5").unwrap().copy.unwrap(), "-5");
}

#[test]
fn impossible_sums_are_explained_and_not_copied() {
    for (text, why) in
        [("5/0", "chia"), ("0/0", "chia"), ("sqrt(-1)", "âm"), ("ln(0)", "log"), ("10^999", "lớn"), ("tan(90)", "tan")]
    {
        let r = calculate(text).unwrap();
        assert!(r.main.contains(why), "{text}: {}", r.main);
        assert_eq!(r.copy, None, "{text}");
    }
}

/// Tìm file quan trọng hơn: thứ trông như tên file, ngày tháng, mã số thì không tính.
#[test]
fn ordinary_searches_are_not_sums() {
    let deep = "(".repeat(900) + "1+1" + &")".repeat(900);
    for text in [
        "",
        " ",
        "42",
        "-5",
        "(5)",
        "5%",
        "1.000.000",
        "+84",
        "pi",
        "hoa don",
        "a+b",
        "c++",
        "5+",
        "*",
        "*.pdf",
        "2(3)",
        "bao cao (2)",
        "2023-2024",
        "01-2026",
        "2026-12-23",
        "23/12/2026",
        "23-12-2026",
        "0912-345",
        "192.168.1.1+1",
        "1.23.456+1",
        "can 2",
        "log 5",
        "5 + + ",
        "5/0 abc",
        "1..2+1",
        "nd:1+1",
        &deep,
    ] {
        assert_eq!(calculate(text), None, "{text}");
    }
    assert_eq!(result("2024 - 2020"), "= 4");
}

#[test]
fn random_input_never_panics() {
    let parts =
        ["1", "0", ",", ".", "+", "-", "*", "/", "^", "%", "(", ")", "sin(", "căn", "√", " ", "=", "pi", "9e9", "đ"];
    let mut seed = 7u64;
    for _ in 0..200_000 {
        let mut text = String::new();
        for _ in 0..seed % 9 + 1 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            text += parts[(seed >> 40) as usize % parts.len()];
        }
        calculate(&text);
    }
}
