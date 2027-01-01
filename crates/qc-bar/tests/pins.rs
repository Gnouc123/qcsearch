//! Ứng dụng ghim: nhận ra cửa sổ, lưu, thứ tự.

use qc_bar::pins::*;

fn pin(program: &str, id: &str) -> Pin {
    Pin { program: program.into(), id: id.into(), open: "mở".into(), name: "tên".into() }
}

#[test]
fn windows_go_to_the_right_pin() {
    let mut p = Pins::default();
    assert!(p.add(pin(r"C:\Chrome\chrome.exe", "Chrome")));
    assert!(p.add(pin(r"C:\Windows\Notepad.exe", "")));
    assert_eq!(p.owner(r"C:\Chrome\chrome.exe", "Chrome").as_deref(), Some("Chrome"));
    assert_eq!(p.owner(r"c:\chrome\CHROME.exe", "").as_deref(), Some("Chrome"));
    assert_eq!(p.owner(r"C:\Chrome\chrome.exe", "Chrome._crx_abc"), None, "app của trình duyệt là nút riêng");
    assert_eq!(p.owner(r"c:\windows\notepad.exe", "Notepad").as_deref(), Some(r"c:\windows\notepad.exe"));
    assert_eq!(p.owner("", ""), None);
}

#[test]
fn the_list_survives_saving() {
    let mut p = Pins::default();
    p.add(pin("a", ""));
    p.add(pin("b", "B"));
    assert!(!p.add(pin("khác", "B")), "đã ghim rồi");
    assert!(!p.add(pin("", "")));
    assert!(!p.add(Pin { open: String::new(), ..pin("c", "") }));
    p.add(Pin { name: "có\ttab\nvà dòng".into(), ..pin("c", "") });
    let again = Pins::load(&p.save());
    assert_eq!(again.keys(), ["a", "B", "c"]);
    assert_eq!(again.get("c").unwrap().name, "có tab và dòng");
    assert_eq!(Pins::load("hỏng\na\tb\n\n").keys(), Vec::<String>::new());
}

#[test]
fn pins_can_be_moved_and_removed() {
    let mut p = Pins::load("a\t\tx\tA\nb\t\tx\tB\nc\t\tx\tC\n");
    assert!(p.shift(0, 2));
    assert_eq!(p.keys(), ["b", "c", "a"]);
    assert!(p.shift(2, 0));
    assert_eq!(p.keys(), ["a", "b", "c"]);
    assert!(!p.shift(1, 1) && !p.shift(0, 3));
    assert_eq!(p.remove("b").unwrap().name, "B");
    assert!(p.remove("b").is_none());
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn shortcuts_follow_the_order_of_the_taskbar() {
    let band = utf16("\u{1}Microsoft Word.lnk\0\u{2}Zalo.lnk\0Word.lnk\0");
    let names = ["Khác.lnk", "Word.lnk", "Zalo.lnk", "Microsoft Word.lnk"].map(String::from);
    let link = |n: &str| Old::Link(n.into());
    assert_eq!(from_taskbar(&names, &band), ["Microsoft Word.lnk", "Zalo.lnk", "Word.lnk", "Khác.lnk"].map(link));
    assert_eq!(from_taskbar(&names, &[])[0], link("Khác.lnk"));
}

#[test]
fn store_apps_are_found_between_shortcuts() {
    // Chữ có thể nằm ở byte lẻ, và cùng một mã có thể lặp lại.
    let mut band = utf16("\u{1}A.lnk\0");
    band.push(7);
    band.extend(utf16("\u{1f}May.Tinh_abcdefghjkmnp!App\0May.Tinh_abcdefghjkmnp!App\0"));
    band.extend(utf16("B.lnk\0xin chào!\0ngắn_abc!App\0!\0_abcdefghjkmnp!App"));
    let found = from_taskbar(&["B.lnk".into(), "A.lnk".into()], &band);
    let store = Old::Store("May.Tinh_abcdefghjkmnp!App".into());
    assert_eq!(found, [Old::Link("A.lnk".into()), store, Old::Link("B.lnk".into())]);
    assert!(from_taskbar(&[], &[b'!', 0, b'a']).is_empty());
}
