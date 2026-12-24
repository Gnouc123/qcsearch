//! File giữ chữ đã nhận dạng.

use std::path::PathBuf;

use qc_ui::content::texts::{Known, Stamp, Texts};

fn place(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("qcsearch-chu-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&p);
    p.join("chu.dat")
}

fn text(s: &str) -> Known {
    Known::Text(s.into())
}

const A: Stamp = Stamp { size: 1, time: 2 };
const B: Stamp = Stamp { size: 1, time: 3 };

#[test]
fn texts_are_remembered_until_the_file_changes() {
    let p = place("nho");
    let t = Texts::new(p.clone());
    assert_eq!(t.get(b"a", A), None);
    t.put(b"a", A, text("Số lô"));
    t.put("Ảnh".as_bytes(), A, text(""));
    t.put(b"c", A, Known::Bad);
    drop(t);
    let t = Texts::new(p.clone());
    assert_eq!(t.get(b"a", A), Some(text("Số lô")));
    assert_eq!(t.get("Ảnh".as_bytes(), A), Some(text("")));
    assert_eq!(t.get(b"c", A), Some(Known::Bad));
    assert_eq!(t.get(b"a", B), None);
    t.put(b"a", B, text("mới"));
    assert_eq!((t.get(b"a", A), t.get(b"a", B)), (None, Some(text("mới"))));
    drop(t);
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}

#[test]
fn an_entry_cut_short_does_not_spoil_the_others() {
    let p = place("cut");
    let t = Texts::new(p.clone());
    t.put(b"a", A, text("mot"));
    t.put(b"b", A, text("hai"));
    drop(t);
    let whole = std::fs::read(&p).unwrap();
    for cut in 1..10 {
        std::fs::write(&p, &whole[..whole.len() - cut]).unwrap();
        let t = Texts::new(p.clone());
        assert_eq!((t.get(b"a", A), t.get(b"b", A)), (Some(text("mot")), None));
        t.put(b"b", A, text("lai"));
        drop(t);
        assert_eq!(Texts::new(p.clone()).get(b"b", A), Some(text("lai")));
    }
    // File lạ thì bắt đầu lại.
    std::fs::write(&p, "khong phai cua QCsearch, dai hon phan dau").unwrap();
    let t = Texts::new(p.clone());
    t.put(b"a", A, text("x"));
    drop(t);
    assert_eq!(Texts::new(p.clone()).get(b"a", A), Some(text("x")));
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}

#[test]
fn deleted_files_leave_no_text_behind() {
    let p = place("don");
    let t = Texts::new(p.clone());
    t.put(b"a", A, text("cu ky"));
    t.put(b"a", B, text("moi"));
    t.put(b"b", A, text("bi mat"));
    t.tidy(|path| path != b"b").unwrap();
    assert_eq!((t.get(b"a", B), t.get(b"b", A)), (Some(text("moi")), None));
    drop(t);
    let raw = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
    assert!(raw.contains("moi") && !raw.contains("cu ky") && !raw.contains("bi mat"));

    let t = Texts::new(p.clone());
    assert!(t.has(b"a", B));
    t.forget().unwrap();
    t.put(b"a", B, text("x"));
    assert!(!p.exists() && !t.has(b"a", B), "đã tắt thì không ghi gì nữa");
    t.resume();
    t.put(b"a", B, text("x"));
    assert!(t.has(b"a", B));
    drop(t);
    std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
}
