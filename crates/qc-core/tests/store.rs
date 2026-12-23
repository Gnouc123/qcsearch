//! Lưu chỉ mục ra file và nạp lại; file hỏng không được gây crash.

use qc_core::index::*;
use qc_core::store::{Loader, Saver};

fn sample() -> (Index, Vec<EntryId>) {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let mut add = |parent, name: &str, is_dir, size, mtime| {
        ix.add(NewEntry { parent: Some(parent), name: name.as_bytes(), is_dir, size, mtime }).unwrap()
    };
    let kho = add(c, "Kho", true, 0, 5);
    let mut ids = vec![c, kho];
    for i in 0..100 {
        ids.push(add(kho, &format!("Hóa đơn {i}.PDF"), false, i << 30, i as u32));
    }
    ix.finish();
    ix.rename(ids[5], "Tên mới.txt".as_bytes()).unwrap();
    ix.remove(ids[7]);
    (ix, ids)
}

fn save(ix: &mut Index) -> Vec<u8> {
    let mut s = Saver::new(Vec::new());
    ix.save(&mut s).unwrap();
    s.finish().unwrap()
}

fn load(bytes: &[u8]) -> std::io::Result<Index> {
    let mut l = Loader::new(bytes, bytes.len() as u64);
    let ix = Index::load(&mut l)?;
    l.finish()?;
    Ok(ix)
}

#[test]
fn a_saved_index_loads_back_identical() {
    let (mut ix, ids) = sample();
    let back = load(&save(&mut ix)).unwrap();
    assert_eq!(back.len(), ix.len());
    for id in ids {
        assert_eq!(back.contains(id), ix.contains(id));
        if ix.contains(id) {
            assert_eq!(back.path(id), ix.path(id));
            assert_eq!((back.size(id), back.mtime(id), back.is_dir(id)), (ix.size(id), ix.mtime(id), ix.is_dir(id)));
        }
    }
}

#[test]
fn a_loaded_index_can_still_be_updated() {
    let (mut ix, ids) = sample();
    let mut back = load(&save(&mut ix)).unwrap();
    let new = back.add(NewEntry { parent: Some(ids[1]), name: b"moi.txt", is_dir: false, size: 1, mtime: 1 }).unwrap();
    assert_eq!(new, ids[7], "chỗ của file đã xóa được dùng lại");
    assert_eq!(back.path(new).unwrap(), b"C:\\Kho\\moi.txt");
    back.rename(ids[1], b"Kho 2").unwrap();
    assert_eq!(back.path(ids[5]).unwrap(), "C:\\Kho 2\\Tên mới.txt".as_bytes());
}

#[test]
fn slots_of_deleted_folders_are_reused_after_loading() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    let d = ix.add(NewEntry { parent: Some(c), name: b"d", is_dir: true, size: 0, mtime: 0 }).unwrap();
    ix.remove(d);
    let mut back = load(&save(&mut ix)).unwrap();
    assert_eq!(back.add(NewEntry { parent: Some(c), name: b"e", is_dir: false, size: 0, mtime: 0 }), Ok(d));
}

#[test]
fn every_flipped_bit_and_every_cut_is_detected() {
    let mut ix = Index::new();
    let c = ix.add_root("C:").unwrap();
    for name in ["a", "Hoa Don.pdf", "Hóa đơn.pdf"] {
        ix.add(NewEntry { parent: Some(c), name: name.as_bytes(), is_dir: false, size: 5 << 32, mtime: 1 }).unwrap();
    }
    let good = save(&mut ix);
    for i in 0..good.len() {
        assert!(load(&good[..i]).is_err(), "cắt ở {i}");
        for bit in 0..8 {
            let mut bad = good.clone();
            bad[i] ^= 1 << bit;
            assert!(load(&bad).is_err(), "byte {i} bit {bit}");
        }
    }
}
