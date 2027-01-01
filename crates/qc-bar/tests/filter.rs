//! Cửa sổ nào có nút, theo bảng.

use qc_bar::filter::{Facts, has_button};

fn normal() -> Facts {
    Facts { visible: true, width: 800, height: 600, class: "Notepad".into(), ..Default::default() }
}

#[test]
fn buttons_follow_the_rules_of_windows() {
    let table = [
        ("cửa sổ thường", normal(), true),
        ("đang ẩn", Facts { visible: false, ..normal() }, false),
        ("app Store đang ngủ", Facts { cloaked: true, ..normal() }, false),
        ("hộp thoại con", Facts { owned: true, ..normal() }, false),
        ("hộp thoại đòi có nút", Facts { owned: true, app: true, ..normal() }, true),
        ("bảng công cụ", Facts { tool: true, ..normal() }, false),
        ("bảng công cụ đòi có nút", Facts { tool: true, app: true, ..normal() }, true),
        ("không nhận phím", Facts { no_activate: true, ..normal() }, false),
        ("không nhận phím nhưng đòi có nút", Facts { no_activate: true, app: true, ..normal() }, true),
        ("đã xin bỏ nút", Facts { removed: true, app: true, ..normal() }, false),
        ("một điểm ảnh", Facts { width: 1, height: 1, ..normal() }, false),
        ("menu Start của Windows", Facts { class: "Windows.UI.Core.CoreWindow".into(), ..normal() }, false),
        ("màn hình nền", Facts { class: "Progman".into(), ..normal() }, false),
        ("app đang treo", Facts { class: "Ghost".into(), ..normal() }, false),
        ("app Store", Facts { class: "ApplicationFrameWindow".into(), ..normal() }, true),
    ];
    for (name, facts, expected) in table {
        assert_eq!(has_button(&facts), expected, "{name}");
    }
}
