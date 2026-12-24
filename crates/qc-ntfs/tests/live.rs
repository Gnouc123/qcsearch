//! Theo dõi thay đổi: chỉ mục cập nhật dần phải giống hệt chỉ mục quét lại từ đầu.

mod common;

use std::sync::Mutex;

use common::*;
use qc_ntfs::disk::Disk;
use qc_ntfs::live::*;
use qc_ntfs::scan::scan;
use qc_ntfs::usn::reason;

fn fresh(f: &Fake) -> Vec<String> {
    listing(&scan(&Disk::open(Image(f.image())).unwrap(), "X:").unwrap().volume)
}

fn sample() -> Fake {
    let mut f = Fake::new();
    f.records.insert(30, dir(5, "Kho"));
    f.records.insert(31, dir(30, "Con"));
    f.records.insert(32, file(31, "a.txt", 10, 10));
    f.records.insert(33, file(5, "b.txt", 10, 10));
    f
}

fn start(f: &Fake) -> (Mutex<VolumeIndex>, Position) {
    let (v, at) = build(f, "X:").unwrap();
    (Mutex::new(v), at)
}

/// Xử lý mọi thay đổi đang có.
fn sync(f: &Fake, v: &Mutex<VolumeIndex>, at: &mut Position) {
    assert_eq!(follow(f, v, at, |_| ()).unwrap(), Ended::Stopped);
}

#[test]
fn create_rename_move_delete_are_followed() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    f.create(40, file(31, "Mới.txt", 5, 5));
    f.relink(30, 5, "Kho đổi tên");
    f.relink(33, 31, "b chuyển.txt");
    f.delete(32);
    sync(&f, &v, &mut at);
    let got = listing(&v.lock().unwrap());
    assert_eq!(
        got,
        [
            r"X:\Kho đổi tên\Con\Mới.txt|5|5",
            r"X:\Kho đổi tên\Con\b chuyển.txt|10|10",
            r"X:\Kho đổi tên\Con|0|7",
            r"X:\Kho đổi tên|0|7",
            r"X:\|0|0"
        ]
    );
    assert_eq!(got, fresh(&f));
}

#[test]
fn a_renamed_file_keeps_its_id() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    let id = |v: &Mutex<VolumeIndex>, name: &str| {
        let v = v.lock().unwrap();
        v.index().ids().find(|id| v.index().name(*id) == name.as_bytes()).unwrap()
    };
    let before = id(&v, "a.txt");
    f.relink(32, 5, "z.txt");
    sync(&f, &v, &mut at);
    assert_eq!(id(&v, "z.txt"), before);
}

#[test]
fn size_changes_are_picked_up_when_the_file_is_closed() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    f.records.get_mut(&32).unwrap().size = Some(1 << 33);
    f.log(32, reason::DATA_EXTEND);
    sync(&f, &v, &mut at);
    assert_ne!(listing(&v.lock().unwrap()), fresh(&f), "chưa đóng file thì chưa đọc lại");
    f.log(32, reason::DATA_EXTEND | reason::CLOSE);
    sync(&f, &v, &mut at);
    assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
}

#[test]
fn hard_links_come_and_go() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    for links in [vec![(5, WIN32, "b.txt"), (31, WIN32, "c.txt"), (30, WIN32, "d.txt")], vec![(30, WIN32, "d.txt")]] {
        f.records.get_mut(&33).unwrap().links = links.into_iter().map(|(p, n, s)| (p, n, s.to_string())).collect();
        f.log(33, reason::HARD_LINK_CHANGE | reason::CLOSE);
        sync(&f, &v, &mut at);
        assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
    }
}

#[test]
fn a_reused_record_number_is_a_different_file() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    f.delete(31);
    f.delete(32);
    f.create(31, Rec { seq: 3, ..file(5, "dùng lại số 31", 1, 1) });
    sync(&f, &v, &mut at);
    assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
}

#[test]
fn a_file_seen_before_its_new_folder_waits_for_the_folder() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    // Nhật ký chỉ nhắc tới file; hai thư mục cha mới chưa có trong chỉ mục.
    f.records.insert(50, dir(5, "ngoai"));
    f.records.insert(49, dir(50, "trong"));
    f.create(48, file(49, "f.txt", 1, 1));
    sync(&f, &v, &mut at);
    assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
}

#[test]
fn a_deleted_file_stays_deleted_even_if_its_record_still_looks_alive() {
    let f = sample();
    let (v, mut at) = start(&f);
    f.log(33, reason::FILE_DELETE | reason::CLOSE);
    sync(&f, &v, &mut at);
    assert!(!listing(&v.lock().unwrap()).iter().any(|l| l.contains("b.txt")));
}

#[test]
fn changes_not_yet_flushed_to_disk_are_not_missed() {
    let mut f = sample();
    // Đĩa còn bản cũ, thay đổi mới chỉ ở bộ nhớ đệm và nhật ký, trước lúc quét.
    f.on_disk = Some(f.image());
    f.create(40, file(5, "vừa tạo.txt", 1, 1));
    f.relink(33, 30, "vừa chuyển.txt");
    let (v, _) = start(&f);
    f.on_disk = None;
    assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
}

#[test]
fn old_journal_entries_are_not_reread_after_a_scan() {
    let mut f = sample();
    f.now -= 3600 * 10_000_000;
    for _ in 0..500 {
        f.log(33, reason::DATA_EXTEND | reason::CLOSE);
    }
    // Nếu bị đọc lại, tên này sẽ xuất hiện.
    f.on_disk = Some(f.image());
    f.records.get_mut(&33).unwrap().links[0].2 = "đọc lại.txt".into();
    f.now += 3600 * 10_000_000;
    let (v, _) = start(&f);
    assert!(listing(&v.lock().unwrap()).iter().any(|l| l.contains("b.txt")));
}

#[test]
fn torn_records_are_reread_after_the_scan() {
    let mut f = sample();
    f.records.get_mut(&33).unwrap().torn = true;
    let (v, _) = start(&f);
    assert!(listing(&v.lock().unwrap()).iter().any(|l| l.contains("b.txt")));
}

#[test]
fn a_lost_journal_asks_for_a_rescan() {
    let mut f = sample();
    let (v, mut at) = start(&f);
    f.create(40, file(5, "x", 1, 1));
    f.create(41, file(5, "y", 1, 1));
    f.first_usn = 200;
    assert_eq!(follow(&f, &v, &mut at, |_| ()).unwrap(), Ended::Lost);
    f.first_usn = 0;
    f.journal_id = 78;
    assert_eq!(follow(&f, &v, &mut at, |_| ()).unwrap(), Ended::Lost);
}

#[test]
fn a_snapshot_resumes_from_where_it_stopped() {
    let mut f = sample();
    let (v, at) = start(&f);
    let mut bytes = Vec::new();
    v.lock().unwrap().save(&at, f.geometry.serial, &mut bytes).unwrap();
    f.create(40, file(31, "lúc tắt máy.txt", 1, 1));
    f.delete(33);
    let reads = f.reads.get();
    let (back, mut pos) = resume(&f, "X:", &bytes[..], bytes.len() as u64).unwrap();
    let back = Mutex::new(back);
    sync(&f, &back, &mut pos);
    assert_eq!(f.reads.get(), reads, "không quét lại ổ");
    assert_eq!(listing(&back.lock().unwrap()), fresh(&f));
}

#[test]
fn unusable_snapshots_are_refused() {
    let f = sample();
    let (v, at) = start(&f);
    let mut bytes = Vec::new();
    v.lock().unwrap().save(&at, f.geometry.serial, &mut bytes).unwrap();
    let ok = |f: &Fake, b: &[u8], root| resume(f, root, b, b.len() as u64).is_ok();
    assert!(ok(&f, &bytes, "X:"));
    assert!(!ok(&f, &bytes, "Y:"), "ổ đã đổi chữ cái");
    assert!(!ok(&f, &[], "X:"));
    assert!(!ok(&f, &bytes[..bytes.len() - 1], "X:"));
    for i in 0..bytes.len() {
        let mut bad = bytes.clone();
        bad[i] ^= 0x10;
        assert!(!ok(&f, &bad, "X:"), "byte {i}");
    }
    let mut other = f.clone();
    other.journal_id = 78;
    assert!(!ok(&other, &bytes, "X:"), "nhật ký đã bị tạo lại");
    let mut other = f.clone();
    other.first_usn = 1000;
    assert!(!ok(&other, &bytes, "X:"), "nhật ký đã bị ghi đè");
    let mut other = f.clone();
    other.geometry.serial = 1;
    assert!(!ok(&other, &bytes, "X:"), "ổ đã bị thay");
}

#[test]
fn random_changes_always_match_a_fresh_scan() {
    let mut seed = 7u64;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut f = sample();
    let (v, mut at) = start(&f);
    for step in 0..4000u32 {
        let live = |f: &Fake, dirs: bool| -> Vec<u32> {
            f.records.iter().filter(|(n, r)| !r.deleted && **n >= 24 && (r.is_dir || !dirs)).map(|(n, _)| *n).collect()
        };
        let all = live(&f, false);
        let dirs = live(&f, true);
        let parent = if dirs.is_empty() || rnd(4) == 0 { 5 } else { dirs[rnd(dirs.len() as u64) as usize] };
        // Không chuyển thư mục vào trong chính nó.
        let inside = |f: &Fake, mut p: u32, of: u32| loop {
            if p == of {
                return true;
            }
            if p == 5 {
                return false;
            }
            p = f.records[&p].links[0].0;
        };
        match rnd(10) {
            0..=3 => {
                let n = 24 + rnd(120) as u32;
                let seq = match f.records.get(&n) {
                    Some(r) if !r.deleted => continue,
                    Some(r) => r.seq,
                    None => 1,
                };
                let name = format!("Tệp {step}");
                let rec = if rnd(4) == 0 { dir(parent, &name) } else { file(parent, &name, rnd(1 << 34), step) };
                f.create(n, Rec { seq, ..rec });
            }
            4 | 5 if !all.is_empty() => {
                let n = all[rnd(all.len() as u64) as usize];
                if !f.records.values().any(|r| !r.deleted && r.links.iter().any(|l| l.0 == n)) {
                    f.delete(n);
                }
            }
            6 | 7 if !all.is_empty() => {
                let n = all[rnd(all.len() as u64) as usize];
                if !inside(&f, parent, n) {
                    f.relink(n, parent, &format!("Đổi {step}"));
                }
            }
            8 if !all.is_empty() => {
                let n = all[rnd(all.len() as u64) as usize];
                let r = f.records.get_mut(&n).unwrap();
                if !r.is_dir && r.links.len() < 4 {
                    r.links.push((parent, WIN32, format!("link {step}")));
                    f.log(n, reason::HARD_LINK_CHANGE | reason::CLOSE);
                }
            }
            _ => {}
        }
        if rnd(6) == 0 {
            sync(&f, &v, &mut at);
            assert_eq!(listing(&v.lock().unwrap()), fresh(&f), "bước {step}");
        }
    }
}

#[test]
fn a_torn_folder_does_not_take_its_contents_with_it() {
    let good = sample();
    for torn in [&[30][..], &[31], &[30, 31], &[30, 31, 32, 33]] {
        let mut f = good.clone();
        for n in torn {
            f.records.get_mut(n).unwrap().torn = true;
        }
        let (v, _) = start(&f);
        assert_eq!(listing(&v.lock().unwrap()), fresh(&good), "{torn:?}");
    }
}

#[test]
fn a_folder_moved_into_one_not_yet_on_disk_keeps_its_contents() {
    let mut f = sample();
    f.create(40, dir(5, "Mới"));
    f.relink(30, 40, "Kho");
    // Trên đĩa, `Kho` đã trỏ tới thư mục mới nhưng bản ghi của thư mục mới chưa được ghi xuống.
    let mut disk = f.clone();
    disk.records.remove(&40);
    f.on_disk = Some(disk.image());
    let (v, _) = start(&f);
    f.on_disk = None;
    assert_eq!(listing(&v.lock().unwrap()), fresh(&f));
}

#[test]
fn a_name_in_a_torn_extension_record_is_reread() {
    let mut good = sample();
    for (n, rec) in [(34, file(30, "dài.txt", 9, 9)), (36, dir(30, "Dài"))] {
        let links = rec.links.clone();
        good.records.insert(n, Rec { links: Vec::new(), list: vec![n + 1], ..rec });
        good.records.insert(n + 1, Rec { seq: 1, base: Some((n, 1)), links, ..Rec::default() });
    }
    good.records.insert(38, file(36, "trong.txt", 9, 9));
    let mut f = good.clone();
    f.records.get_mut(&35).unwrap().torn = true;
    f.records.get_mut(&37).unwrap().torn = true;
    let (v, _) = start(&f);
    let got = listing(&v.lock().unwrap());
    assert_eq!(got, fresh(&good));
    assert!(got.iter().any(|l| l.contains(r"Dài\trong.txt")), "{got:?}");
}

#[test]
fn files_of_a_deleted_folder_do_not_come_back() {
    let mut f = sample();
    f.records.get_mut(&31).unwrap().deleted = true;
    let (v, _) = start(&f);
    assert!(!listing(&v.lock().unwrap()).iter().any(|l| l.contains("a.txt")));
}
