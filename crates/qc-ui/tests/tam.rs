#![cfg(windows)]
#![allow(unsafe_code)]
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::time::Instant;
use windows_sys::Win32::System::Threading::*;

fn run(name: &str, mode: i32, batch: usize, ahead: bool) {
    let d = std::env::temp_dir();
    let open = |n: &str| {
        let p = d.join(n);
        _ = std::fs::remove_file(&p);
        std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(true).share_mode(0).open(p).unwrap()
    };
    let (a, b) = (open("tam-a"), open("tam-b"));
    let data = vec![0x61u8; 64 << 20];
    unsafe { SetThreadPriority(GetCurrentThread(), mode) };
    let t = Instant::now();
    let mut at = 0;
    let mut slow = 0;
    while at < 90 << 20 {
        if ahead && at % (16 << 20) < batch {
            a.set_len((at + (32 << 20)) as u64).unwrap();
            b.set_len((at + (32 << 20)) as u64).unwrap();
        }
        let k = Instant::now();
        a.seek_write(&data[..batch], at as u64).unwrap();
        b.seek_write(&data[..batch], at as u64).unwrap();
        slow = slow.max(k.elapsed().as_micros());
        at += batch;
    }
    let ms = t.elapsed().as_millis();
    let end = if mode == THREAD_MODE_BACKGROUND_BEGIN { THREAD_MODE_BACKGROUND_END } else { THREAD_PRIORITY_NORMAL };
    unsafe { SetThreadPriority(GetCurrentThread(), end) };
    println!("TAM {name} batch {} KB ahead {ahead}: {ms} ms, cham nhat {slow} us", batch >> 10);
}

#[test]
#[ignore = "tạm"]
fn writes() {
    for _ in 0..2 {
        for (n, m) in [("nen", THREAD_MODE_BACKGROUND_BEGIN), ("thuong", THREAD_PRIORITY_NORMAL), ("thap", THREAD_PRIORITY_LOWEST)] {
            for batch in [30 << 10, 1 << 20, 4 << 20] {
                run(n, m, batch, false);
            }
        }
        run("nen", THREAD_MODE_BACKGROUND_BEGIN, 30 << 10, true);
    }
}
