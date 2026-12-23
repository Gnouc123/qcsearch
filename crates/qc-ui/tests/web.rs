//! Tìm trên web và gợi ý (SPEC mục 10.6).

use qc_ui::web::{Engine, read_suggestions};

#[test]
fn the_address_carries_any_text_safely() {
    assert_eq!(Engine::Google.search_url("thời tiết"), "https://www.google.com/search?q=th%E1%BB%9Di%20ti%E1%BA%BFt");
    assert_eq!(Engine::Bing.search_url("a&b=\"c\" 100%"), "https://www.bing.com/search?q=a%26b%3D%22c%22%20100%25");
}

#[test]
fn every_engine_has_its_own_secure_address() {
    for e in Engine::ALL {
        assert!(e.search_url("x").starts_with("https://"), "{}", e.name());
        assert_eq!(Engine::from_u32(e as u32), Some(e));
    }
    assert_eq!(Engine::from_u32(99), None);
}

#[test]
fn suggestions_are_read_from_the_common_format() {
    let json = r#" ["th", ["thời tiết", "a \"b\" \\ \/ c", "\u0111\u01a1n", "\ud83d\ude00"], [], {"x": ["no"]}]"#;
    assert_eq!(read_suggestions(json.as_bytes()), ["thời tiết", "a \"b\" \\ / c", "đơn", "😀"]);
    assert_eq!(read_suggestions(br#"["q",[]]"#), Vec::<String>::new());
}

#[test]
fn a_wrong_answer_gives_no_suggestions() {
    let good = r#"["q",["a","\u0111"]]"#.as_bytes();
    for cut in 0..good.len() - 2 {
        assert!(read_suggestions(&good[..cut]).is_empty(), "{cut}");
    }
    for bad in ["", "<html>", "{}", "[]", r#"["q"]"#, r#"["q",["a",1]]"#, r#"["q",["\ud800"]]"#, r#"["q",["\x"]]"#] {
        assert!(read_suggestions(bad.as_bytes()).is_empty(), "{bad}");
    }
}

#[test]
#[cfg(windows)]
#[ignore = "cần mạng"]
fn real_suggestions_arrive() {
    for e in Engine::ALL {
        let started = std::time::Instant::now();
        let list = qc_ui::web::suggest(e, "thời tiết");
        println!("{}: {} ms, {list:?}", e.name(), started.elapsed().as_millis());
        assert!(!list.is_empty(), "{}", e.name());
    }
}
