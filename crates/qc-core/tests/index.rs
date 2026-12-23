//! Chỉ mục: lưu tên, dựng đường dẫn, và cập nhật từng bản ghi.

use qc_core::index::*;
use qc_core::text::wtf8_from_utf16;

fn dir(ix: &mut Index, parent: EntryId, name: &str) -> EntryId {
    ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir: true, size: 0, mtime: 0 }).unwrap()
}

fn file(ix: &mut Index, parent: EntryId, name: &str) -> EntryId {
    ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir: false, size: 1, mtime: 1 }).unwrap()
}

fn path(ix: &Index, id: EntryId) -> Option<String> {
    ix.path(id).map(|p| String::from_utf8(p).unwrap())
}

#[test]
fn names_keep_case_and_marks() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let names = ["readme.txt", "README.md", "Hóa Đơn 01.PDF", "", "A", "ảnh.jpg", "MiXeD-CaSe_12345678.TXT"];
    // Đủ nhiều để đi qua nhiều khối của bảng vị trí.
    let ids: Vec<_> = (0..500).map(|i| file(&mut ix, c, names[i % names.len()])).collect();
    ix.finish();
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(ix.name(*id), names[i % names.len()].as_bytes());
    }
}

#[test]
fn invalid_utf16_names_survive() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let raw = wtf8_from_utf16(&[0x41, 0xD800, 0x42]);
    let id = ix.add(NewEntry { parent: Some(c), name: &raw, is_dir: false, size: 0, mtime: 0 }).unwrap();
    assert_eq!(ix.name(id), raw);
}

#[test]
fn path_is_built_from_parents() {
    let mut ix = Index::new();
    let d = ix.add_root("D:").unwrap();
    let kho = dir(&mut ix, d, "Kho");
    let f = file(&mut ix, kho, "Hóa đơn.pdf");
    assert_eq!(path(&ix, f).unwrap(), r"D:\Kho\Hóa đơn.pdf");
    assert_eq!(path(&ix, d).unwrap(), r"D:\");
}

#[test]
fn children_may_be_added_before_their_parent() {
    let mut ix = Index::new();
    let f = ix.add(NewEntry { parent: None, name: b"a.txt", is_dir: false, size: 0, mtime: 0 }).unwrap();
    assert_eq!(path(&ix, f), None);
    let c = ix.add_root("C:").unwrap();
    let docs = dir(&mut ix, c, "Docs");
    ix.set_parent(f, docs);
    ix.finish();
    assert_eq!(path(&ix, f).unwrap(), r"C:\Docs\a.txt");
}

#[test]
fn renaming_a_folder_changes_its_childrens_paths() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let old = dir(&mut ix, c, "Cu");
    let f = file(&mut ix, old, "a.txt");
    ix.finish();
    ix.rename(old, "Mới".as_bytes()).unwrap();
    assert_eq!(path(&ix, f).unwrap(), r"C:\Mới\a.txt");
    ix.rename(old, b"Lan 2").unwrap();
    assert_eq!(path(&ix, f).unwrap(), r"C:\Lan 2\a.txt");
}

#[test]
fn a_parent_loop_has_no_path_and_does_not_hang() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let a = dir(&mut ix, c, "a");
    let b = dir(&mut ix, a, "b");
    ix.set_parent(a, b);
    ix.finish();
    assert_eq!(path(&ix, b), None);
}

#[test]
fn removed_entries_disappear() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let d = dir(&mut ix, c, "d");
    let f = file(&mut ix, d, "f.txt");
    assert_eq!(ix.len(), 3);
    ix.remove(d);
    ix.remove(d);
    assert_eq!(ix.len(), 2);
    assert!(!ix.contains(d));
    assert_eq!(path(&ix, f), None);
}

#[test]
fn sizes_above_4_gib_are_exact() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let f = file(&mut ix, c, "phim.mkv");
    for size in [0, 5, u64::from(u32::MAX) - 1, u64::from(u32::MAX), 50 << 30, 7] {
        ix.set_meta(f, size, 99);
        assert_eq!((ix.size(f), ix.mtime(f)), (size, 99));
    }
}

#[test]
fn many_updates_keep_every_other_name_intact() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let mut want: Vec<(EntryId, String)> = (0..30_000)
        .map(|i| {
            let name = format!("Tệp {i}.txt");
            (file(&mut ix, c, &name), name)
        })
        .collect();
    ix.finish();
    for (i, (id, name)) in want.iter_mut().enumerate() {
        if i % 2 == 0 {
            *name = format!("Renamed {i}.TXT");
            ix.rename(*id, name.as_bytes()).unwrap();
        } else if i % 5 == 0 {
            ix.remove(*id);
            name.clear();
        }
    }
    want.retain(|(_, n)| !n.is_empty());
    for i in 0..500 {
        let name = format!("Moi {i}");
        want.push((file(&mut ix, c, &name), name));
    }
    assert_eq!(ix.len(), want.len() + 1);
    for (id, name) in &want {
        assert_eq!(ix.name(*id), name.as_bytes());
    }
}

#[test]
fn deleting_and_creating_files_forever_does_not_grow_the_index() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    for i in 0..1000 {
        file(&mut ix, c, &format!("{i}"));
    }
    ix.finish();
    let before = ix.heap_bytes();
    for i in 0..200_000 {
        let f = file(&mut ix, c, &format!("tam-{i}.tmp"));
        ix.remove(f);
    }
    assert!(ix.heap_bytes() < before + 100_000, "{} -> {}", before, ix.heap_bytes());
}

#[test]
fn overlong_names_are_rejected() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let name = vec![b'a'; 70_000];
    let e = NewEntry { parent: Some(c), name: &name, is_dir: false, size: 0, mtime: 0 };
    assert_eq!(ix.add(e), Err(IndexError::NameTooLong));
}

#[test]
fn files_are_located_by_their_exact_path() {
    let mut ix = Index::new();
    let root = ix.add_root("D:").unwrap();
    let mut add = |parent, name: &str, is_dir| {
        ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir, size: 0, mtime: 0 }).unwrap()
    };
    let (a, b) = (add(root, "Kho", true), add(root, "Khác", true));
    let (in_a, in_b) = (add(a, "Hóa đơn.pdf", false), add(b, "Hóa đơn.pdf", false));
    let moved = add(b, "cu.txt", false);
    ix.rename(moved, "Mới.txt".as_bytes()).unwrap();
    let wanted =
        [r"D:\Khác\Hóa đơn.pdf", r"D:\Kho\Hóa đơn.pdf", r"D:\Khác\Mới.txt", r"D:\Khác\cu.txt", r"D:\Kho", "", "D:"];
    let found = ix.locate(&wanted.map(str::as_bytes));
    assert_eq!(found, [Some(in_b), Some(in_a), Some(moved), None, Some(a), None, None]);
}
