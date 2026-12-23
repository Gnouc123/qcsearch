//! Quét bảng file trên ổ giả.

mod common;

use common::*;
use qc_ntfs::disk::{Disk, RecordSource};
use qc_ntfs::scan::scan;

fn scanned(f: &Fake) -> Vec<String> {
    let disk = Disk::open(Image(f.image())).unwrap();
    listing(&scan(&disk, "X:").unwrap().volume)
}

#[test]
fn paths_sizes_and_dates_are_read() {
    let mut f = Fake::new();
    // Con đứng trước cha trong bảng file.
    f.records.insert(30, file(40, "Hóa đơn.pdf", 5_000_000_000, 1_700_000_000));
    f.records.insert(40, dir(5, "Kho"));
    f.records.insert(41, file(5, "nho.txt", 3, 1));
    assert_eq!(
        scanned(&f),
        [r"X:\Kho\Hóa đơn.pdf|5000000000|1700000000", r"X:\Kho|0|7", r"X:\nho.txt|3|1", r"X:\|0|0"]
    );
}

#[test]
fn short_dos_names_are_skipped_and_hard_links_kept() {
    let mut f = Fake::new();
    let mut r = file(5, "Tai lieu dai.docx", 100, 9);
    r.links.push((5, DOS, "TAILIE~1.DOC".into()));
    r.links.push((40, WIN32, "ban sao.docx".into()));
    f.records.insert(30, r);
    f.records.insert(40, dir(5, "d"));
    assert_eq!(scanned(&f), [r"X:\Tai lieu dai.docx|100|9", r"X:\d\ban sao.docx|100|9", r"X:\d|0|7", r"X:\|0|0"]);
}

#[test]
fn deleted_records_are_skipped() {
    let mut f = Fake::new();
    f.records.insert(30, Rec { deleted: true, ..file(5, "cu.txt", 1, 1) });
    assert_eq!(scanned(&f), [r"X:\|0|0"]);
}

#[test]
fn torn_records_are_reported_for_rereading() {
    let mut f = Fake::new();
    f.records.insert(30, Rec { torn: true, ..file(5, "dang ghi.txt", 1, 1) });
    let disk = Disk::open(Image(f.image())).unwrap();
    let s = scan(&disk, "X:").unwrap();
    assert_eq!(s.torn, [30]);
    assert_eq!(listing(&s.volume), [r"X:\|0|0"]);
}

#[test]
fn names_and_size_in_extension_records_are_found() {
    let mut f = Fake::new();
    // Bản ghi mở rộng nằm cả trước lẫn sau bản ghi gốc.
    f.records.insert(29, Rec { base: Some((30, 1)), ..file(5, "ten 2.txt", 0, 0) });
    f.records.get_mut(&29).unwrap().size = None;
    f.records.insert(30, Rec { size: None, list: vec![29, 31], ..file(5, "ten 1.txt", 0, 8) });
    f.records.insert(31, Rec { seq: 1, base: Some((30, 1)), size: Some(70_000), ..Rec::default() });
    // Bản ghi mở rộng của một file đã bị xóa.
    f.records.insert(32, Rec { base: Some((30, 9)), ..file(5, "ma.txt", 0, 0) });
    let want = [r"X:\ten 1.txt|70000|8", r"X:\ten 2.txt|70000|8", r"X:\|0|0"];
    assert_eq!(scanned(&f), want);
}

#[test]
fn ntfs_internal_files_are_left_out() {
    let mut f = Fake::new();
    f.records.insert(8, file(5, "$BadClus", 9, 9));
    f.records.insert(24, dir(11, "$RmMetadata"));
    f.records.insert(25, dir(24, "$Txf"));
    f.records.insert(26, file(25, "x", 1, 1));
    assert_eq!(scanned(&f), [r"X:\|0|0"]);
}

#[test]
fn a_file_whose_folder_was_replaced_is_left_out() {
    let mut f = Fake::new();
    f.records.insert(40, dir(5, "cu"));
    f.records.insert(41, file(40, "mo coi.txt", 1, 1));
    let mut img = f.clone();
    img.records.get_mut(&40).unwrap().seq = 2;
    // Chỉ thay bản ghi thư mục, file con vẫn trỏ tới số thứ tự cũ.
    let (old, new) = (f.image(), img.image());
    let at = 20 * CLUSTER + (40 / 4 - 6) * CLUSTER;
    let mut mixed = old;
    mixed[at..at + RECORD].copy_from_slice(&new[at..at + RECORD]);
    let s = scan(&Disk::open(Image(mixed)).unwrap(), "X:").unwrap();
    assert_eq!(listing(&s.volume), [r"X:\cu|0|7", r"X:\|0|0"]);
}

#[test]
fn single_records_can_be_read_from_an_image() {
    let mut f = Fake::new();
    f.records.insert(50, file(5, "a", 1, 1));
    let disk = Disk::open(Image(f.image())).unwrap();
    let mut buf = Vec::new();
    assert!(disk.record(50, &mut buf).unwrap());
    assert!(!disk.record(51, &mut buf).unwrap());
    assert!(!disk.record(4_000_000, &mut buf).unwrap());
}

#[test]
fn damaged_volumes_give_an_error_or_a_partial_list_but_never_crash() {
    let mut f = Fake::new();
    for i in 24..60 {
        let mut r = file(5, &format!("tệp {i}.txt"), i as u64 * 7, 1);
        r.list = vec![i + 100];
        f.records.insert(i, r);
        f.records.insert(i + 100, Rec { base: Some((i, 1)), ..file(5, "mở rộng", 9, 9) });
    }
    let good = f.image();
    let mut seed = 1u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..3000 {
        let mut img = good.clone();
        for _ in 0..1 + next() % 20 {
            // Một nửa số lần phá vào 200 byte đầu của bản ghi, nơi có các độ dài và vị trí.
            let at = if next() % 2 == 0 {
                next() as usize % img.len()
            } else {
                16384 + (next() as usize % 160) * RECORD + next() as usize % 200
            };
            let at = at % img.len();
            img[at] = next() as u8;
        }
        if round % 10 == 0 {
            img.truncate(next() as usize % good.len());
        }
        if let Ok(disk) = Disk::open(Image(img))
            && let Ok(s) = scan(&disk, "X:")
        {
            for n in 0..200 {
                let _ = qc_ntfs::file::load(&disk, n);
            }
            listing_len(&s.volume);
        }
    }
}

fn listing_len(v: &qc_ntfs::live::VolumeIndex) -> usize {
    v.index().ids().filter_map(|id| v.index().path(id)).count()
}

#[test]
fn a_file_whose_only_name_is_in_an_extension_record_is_found() {
    let mut f = Fake::new();
    f.records.insert(30, Rec { links: vec![], list: vec![31], ..dir(5, "") });
    f.records.insert(31, Rec { base: Some((30, 1)), size: None, ..file(5, "Tên ở xa", 0, 0) });
    f.records.insert(32, file(30, "con.txt", 1, 1));
    let disk = Disk::open(Image(f.image())).unwrap();
    let s = scan(&disk, "X:").unwrap();
    assert_eq!(listing(&s.volume), [r"X:\Tên ở xa\con.txt|1|1", r"X:\Tên ở xa|0|7", r"X:\|0|0"]);
    assert!(s.torn.is_empty());
}
