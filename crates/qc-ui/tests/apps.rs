//! Tìm ứng dụng theo tên.

use qc_ui::apps::{App, SHOWN, find, without_repeats};

fn apps(names: &[&str]) -> Vec<App> {
    names.iter().map(|n| App::new((*n).into(), format!("shell:AppsFolder\\{n}").into())).collect()
}

fn found(names: &[&str], text: &str) -> Vec<String> {
    let all = apps(names);
    find(&all, text, SHOWN, |_| 0).into_iter().map(|i| all[i].name.clone()).collect()
}

const SOME: &[&str] = &[
    "Uninstall Zalo",
    "Zalo",
    "Visual Studio Code",
    "Máy tính",
    "Google Chrome",
    "PowerPoint",
    "Weather",
    "7-Zip File Manager",
    "Notepad++",
    "Đồng hồ",
];

#[test]
fn an_app_is_found_by_the_start_of_any_word() {
    assert_eq!(found(SOME, "chr"), ["Google Chrome"]);
    assert_eq!(found(SOME, "code vis"), ["Visual Studio Code"], "không cần đúng thứ tự");
    assert_eq!(found(SOME, "powerpoint"), ["PowerPoint"]);
    assert_eq!(found(SOME, "point"), ["PowerPoint"]);
    assert_eq!(found(SOME, "7zip"), ["7-Zip File Manager"]);
    assert_eq!(found(SOME, "notepad++"), ["Notepad++"]);
    assert!(found(SOME, "the").is_empty(), "giữa từ thì không tính, để chừa chỗ cho file");
}

#[test]
fn an_app_is_found_by_its_initials() {
    assert_eq!(found(SOME, "vsc"), ["Visual Studio Code"]);
    assert_eq!(found(SOME, "vs"), ["Visual Studio Code"]);
    assert_eq!(found(SOME, "gc"), ["Google Chrome"]);
    assert!(found(SOME, "sc").is_empty(), "phải từ chữ cái đầu tiên");
}

#[test]
fn vietnamese_names_match_with_or_without_marks() {
    assert_eq!(found(SOME, "may tinh"), ["Máy tính"]);
    assert_eq!(found(SOME, "máy"), ["Máy tính"]);
    assert_eq!(found(SOME, "dong ho"), ["Đồng hồ"]);
    assert!(found(SOME, "mảy").is_empty(), "đã gõ dấu thì dấu phải đúng");
}

#[test]
fn the_closest_name_comes_first() {
    assert_eq!(found(SOME, "zalo"), ["Zalo", "Uninstall Zalo"]);
    assert_eq!(found(&["Word Counter", "Word", "WordPad"], "word"), ["Word", "WordPad", "Word Counter"]);
}

#[test]
fn often_opened_apps_come_first_among_equals() {
    let all = apps(&["Word", "WordPad", "WordArt"]);
    assert_eq!(find(&all, "wor", SHOWN, |a| if a.name == "WordPad" { 900 } else { 0 }), [1, 0, 2]);
}

#[test]
fn the_list_stays_short() {
    let names: Vec<_> = (0..20).map(|i| format!("App {i}")).collect();
    assert_eq!(found(&names.iter().map(String::as_str).collect::<Vec<_>>(), "app").len(), 4);
}

#[test]
fn only_plain_words_look_for_apps() {
    for text in
        ["", "  ", "zalo ext:pdf", "!zalo", "zalo | code", "zal*", "nd:zalo", "g zalo", "td zalo", "size:abc", "++"]
    {
        assert!(found(SOME, text).is_empty(), "{text}");
    }
    assert_eq!(found(SOME, "\"google chrome\""), ["Google Chrome"]);
}

#[test]
fn a_shortcut_to_an_app_already_listed_is_dropped() {
    let shortcut = |n: &str| App::new(n.into(), format!("C:\\Start\\{n}.lnk").into());
    let all = without_repeats(apps(&["Zalo", "Máy tính"]), vec![shortcut("ZALO"), shortcut("Kho"), shortcut("kho")]);
    assert_eq!(all.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Zalo", "Máy tính", "Kho"]);
}
