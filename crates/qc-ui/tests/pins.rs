//! Bảng ghim: thêm bớt, đổi chỗ, đọc ghi file.

use std::path::PathBuf;

use qc_ui::history::Item;
use qc_ui::pins::*;

fn app(name: &str) -> Item {
    Item { path: format!(r"shell:AppsFolder\{name}").into(), app: Some(name.into()), is_dir: false }
}

fn file(path: &str) -> Item {
    Item { path: path.into(), app: None, is_dir: false }
}

fn sample() -> Pins {
    let mut p = Pins::default();
    let work = p.group("Công việc");
    p.add(work, app("Excel"));
    p.add(work, file(r"D:\Kho\Nhập xuất.xlsx"));
    let mine = p.group("App\tcủa\\tôi");
    p.add(mine, Item { path: r"D:\Kho".into(), app: None, is_dir: true });
    p
}

fn names(p: &Pins) -> Vec<&str> {
    p.all().map(|p| p.name.as_str()).collect()
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("QCsearch-ghim-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn pins_move_between_and_inside_groups() {
    let mut p = sample();
    assert_eq!(names(&p), ["Excel", "Nhập xuất.xlsx", "Kho"]);
    assert_eq!(p.group(" Công việc "), 0, "cùng tên là cùng nhóm");
    p.add(1, app("Excel"));
    assert_eq!((names(&p), p.sizes()), (vec!["Nhập xuất.xlsx", "Kho", "Excel"], vec![1, 2]), "không ghim hai lần");
    assert_eq!(p.shift(2, false), 1);
    assert_eq!(names(&p), ["Nhập xuất.xlsx", "Excel", "Kho"]);
    assert_eq!(p.shift(1, false), 1, "đầu nhóm thì đứng yên");
    assert_eq!(p.shift(2, true), 2, "cuối nhóm thì đứng yên");
    assert_eq!(p.shift(9, true), 9);
    assert_eq!(p.remove(0).unwrap().name, "Nhập xuất.xlsx");
    assert_eq!(p.sizes(), [0, 2]);
    assert_eq!(p.find(0), Some((1, 0)));
    assert!(p.remove(5).is_none());
}

#[test]
fn a_shortcut_is_shown_without_its_ending() {
    assert_eq!(Pin::new(file(r"C:\Menu\QCfile.lnk")).name, "QCfile");
}

#[test]
fn the_file_reads_back_the_same() {
    let p = sample();
    assert_eq!(Pins::parse(&p.encode()), Some(p.clone()));
    let windows = String::from_utf8(p.encode()).unwrap().replace('\n', "\r\n");
    assert_eq!(Pins::parse(windows.as_bytes()), Some(p), "Notepad ghi lại");
    assert_eq!(Pins::parse(&Pins::default().encode()), Some(Pins::default()));
}

#[test]
fn a_cut_file_is_never_taken_for_a_whole_one() {
    let data = sample().encode();
    for n in 0..data.len() - 1 {
        assert_eq!(Pins::parse(&data[..n]), None, "cắt còn {n} byte");
    }
}

#[test]
fn unknown_lines_and_columns_survive() {
    let text = "phien-ban\t1\nmau\txanh\nnhom\tA\napp\tx\tX\tto\nweb\thttp://a\nnhom\tB\nhet\n";
    let mut p = Pins::parse(text.as_bytes()).unwrap();
    assert_eq!(String::from_utf8(p.encode()).unwrap(), text);
    p.add(1, app("Y"));
    let new = String::from_utf8(p.encode()).unwrap();
    assert!(new.contains("mau\txanh\n") && new.contains("app\tx\tX\tto\nweb\thttp://a\n"));
    assert_eq!(Pins::parse(b"phien-ban\t2\nhet\n"), None, "file của bản mới hơn không được đụng tới");
    let loose = Pins::parse(b"phien-ban\t1\napp\tx\tX\nhet\n").unwrap();
    assert_eq!(loose.groups[0].name, FIRST_GROUP);
}

/// File tạm thời không đọc được lúc mở: lần ghim sau không được làm mất các mục trong đó.
#[test]
fn a_file_that_could_not_be_read_is_set_aside() {
    let folder = folder("cat");
    let path = folder.join("ghim.txt");
    set_aside(&path).unwrap();
    write(&path, &sample().encode()).unwrap();
    set_aside(&path).unwrap();
    for _ in 0..2 {
        write(&path, &Pins::default().encode()).unwrap();
    }
    assert_eq!(std::fs::read(folder.join("ghim-hong.txt")).unwrap(), sample().encode());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_broken_file_is_kept_and_the_last_copy_is_used() {
    let folder = folder("hong");
    let path = folder.join("ghim.txt");
    assert_eq!(load(&path), (Pins::default(), None), "chưa ghim gì");
    let first = sample();
    write(&path, &first.encode()).unwrap();
    let mut second = first.clone();
    second.remove(0);
    write(&path, &second.encode()).unwrap();
    assert_eq!(load(&path), (second.clone(), None));
    std::fs::write(&path, b"phien-ban\t1\nnhom\tdo dang").unwrap();
    let (found, problem) = load(&path);
    assert_eq!(found, first);
    assert!(problem.is_some());
    // Ghi tiếp thì file hỏng được cất đi, bản lưu vẫn còn.
    write(&path, &second.encode()).unwrap();
    assert_eq!(std::fs::read(folder.join("ghim-hong.txt")).unwrap(), b"phien-ban\t1\nnhom\tdo dang");
    assert_eq!(Pins::parse(&std::fs::read(folder.join("ghim.bak")).unwrap()), Some(first));
    assert_eq!(load(&path), (second, None));
    assert!(files(&path).iter().all(|f| f.exists()));
    std::fs::remove_dir_all(folder).unwrap();
}
