//! Thử trên ổ NTFS thật của Windows. Test này TẠO VÀ XÓA FILE, chỉ được chạy trên ổ ảo dùng một lần.
//!
//! Chạy qua `scripts/thu-tren-windows.ps1`: script tạo ổ ảo, đặt file đánh dấu và biến QC_TEST_DRIVE.
#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qc_ntfs::check::{Report, compare};
use qc_ntfs::live::*;
use qc_ntfs::win::{Event, Volume};

const MARKER: &str = "QCSEARCH-O-THU.txt";

struct Drive {
    letter: char,
    top: PathBuf,
}

fn drive() -> Drive {
    let letter = std::env::var("QC_TEST_DRIVE").expect("thiếu QC_TEST_DRIVE").chars().next().unwrap();
    let top = PathBuf::from(format!(r"{letter}:\"));
    assert!(top.join(MARKER).exists(), "ổ {letter}: không phải ổ thử, dừng lại");
    Drive { letter, top }
}

fn report(v: &Mutex<VolumeIndex>, top: &Path) -> Report {
    compare(&v.lock().unwrap(), top).unwrap()
}

/// Chờ chỉ mục khớp với ổ; quá giờ thì in chỗ khác nhau.
fn settle(v: &Mutex<VolumeIndex>, top: &Path) -> Duration {
    let started = Instant::now();
    loop {
        let r = report(v, top);
        if r.is_clean() {
            return started.elapsed();
        }
        assert!(started.elapsed() < Duration::from_secs(20), "không khớp:\n{r}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Chạy `work` trong lúc một luồng khác bám theo thay đổi.
fn while_following(vol: &Volume, stop: &Event, v: &Mutex<VolumeIndex>, at: &mut Position, work: impl FnOnce()) {
    std::thread::scope(|s| {
        let follower = s.spawn(|| follow(vol, v, at, |_| _ = stop.wait(Duration::from_millis(250))));
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        stop.set();
        let ended = follower.join().unwrap().unwrap();
        if let Err(e) = outcome {
            std::panic::resume_unwind(e);
        }
        assert_eq!(ended, Ended::Stopped);
    });
}

fn change_everything(top: &Path) {
    let base = top.join("Thử nghiệm");
    fs::create_dir_all(&base).unwrap();
    let dirs: Vec<_> = (0..20).map(|i| base.join(format!("Thư mục {i}"))).collect();
    dirs.iter().for_each(|d| fs::create_dir(d).unwrap());
    let file = |i: usize| dirs[i % 20].join(format!("Hóa đơn {i}.txt"));
    for i in 0..10_000 {
        fs::write(file(i), vec![b'x'; i % 3000]).unwrap();
    }
    for i in 0..10_000 {
        match i % 5 {
            0 => fs::remove_file(file(i)).unwrap(),
            1 => fs::rename(file(i), dirs[i % 20].join(format!("đổi tên {i}.pdf"))).unwrap(),
            2 => fs::rename(file(i), base.join(format!("chuyển {i}.txt"))).unwrap(),
            3 if i % 50 == 3 => fs::hard_link(file(i), base.join(format!("liên kết {i}.txt"))).unwrap(),
            _ => {}
        }
    }
    fs::rename(&dirs[3], base.join("Thư mục đã đổi tên")).unwrap();
    fs::rename(&dirs[4], dirs[5].join("nằm trong 5")).unwrap();
}

#[test]
#[ignore = "chỉ chạy trên ổ ảo, xem scripts/thu-tren-windows.ps1"]
fn index_matches_a_real_windows_volume() {
    let d = drive();
    let root = format!("{}:", d.letter);
    let open = || {
        let stop = Arc::new(Event::new().unwrap());
        (Volume::open(d.letter, Arc::clone(&stop)).unwrap(), stop)
    };

    // 1. Quét ngay sau khi tạo file, khi Windows có thể chưa ghi hết xuống đĩa.
    for i in 0..2000 {
        fs::write(d.top.join(format!("có trước {i}.txt")), b"abc").unwrap();
    }
    let (vol, stop) = open();
    let started = Instant::now();
    let (index, mut at) = build(&vol, &root).unwrap();
    println!("Quét: {} mục trong {} ms", index.index().len(), started.elapsed().as_millis());
    let v = Mutex::new(index);
    let r = report(&v, &d.top);
    assert!(r.is_clean(), "sau khi quét:\n{r}");

    // 2. Hàng loạt thay đổi, rồi đo độ trễ của từng file.
    while_following(&vol, &stop, &v, &mut at, || {
        change_everything(&d.top);
        println!("Khớp sau {} ms kể từ thay đổi cuối", settle(&v, &d.top).as_millis());
        let mut worst = Duration::ZERO;
        for i in 0..20 {
            let name = format!("đo trễ {i}.txt");
            fs::write(d.top.join(&name), b"1").unwrap();
            let started = Instant::now();
            loop {
                let v = v.lock().unwrap();
                if v.index().ids().any(|id| v.index().name(id) == name.as_bytes()) {
                    break;
                }
                drop(v);
                std::thread::sleep(Duration::from_millis(5));
            }
            worst = worst.max(started.elapsed());
        }
        println!("File mới xuất hiện chậm nhất sau {} ms", worst.as_millis());
        assert!(worst <= Duration::from_secs(1));
    });

    // 3. Snapshot: thay đổi trong lúc "tắt máy" vẫn được bắt kịp mà không quét lại.
    let mut bytes = Vec::new();
    v.lock().unwrap().save(&at, vol.geometry().serial, &mut bytes).unwrap();
    fs::remove_dir_all(d.top.join("Thử nghiệm").join("Thư mục 7")).unwrap();
    fs::write(d.top.join("lúc tắt.txt"), b"12345").unwrap();
    let (vol, stop) = open();
    let started = Instant::now();
    let (index, mut at) = resume(&vol, &root, &bytes[..], bytes.len() as u64).unwrap();
    println!("Nạp snapshot: {} ms", started.elapsed().as_millis());
    let v = Mutex::new(index);
    while_following(&vol, &stop, &v, &mut at, || _ = settle(&v, &d.top));

    // 4. Nhật ký bị xóa: phải báo mất, rồi quét lại được.
    let ok = Command::new("fsutil").args(["usn", "deletejournal", "/d", "/n", &root]).status().unwrap();
    assert!(ok.success());
    let (vol, _stop) = open();
    assert_eq!(follow(&vol, &v, &mut at, |_| ()).unwrap(), Ended::Lost);
    let (index, _) = build(&vol, &root).unwrap();
    let r = report(&Mutex::new(index), &d.top);
    assert!(r.is_clean(), "sau khi quét lại:\n{r}");
}
