//! Mỗi ổ một luồng: nạp snapshot hoặc quét, rồi bám theo thay đổi.

use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use qc_ntfs::live::{Ended, LiveVolume, Position, VolumeIndex, build, follow, resume};
use qc_ntfs::win::{Event, Volume};

use crate::catalog::{Drive, locked};

/// Nghỉ giữa hai đợt cập nhật, để gộp các thay đổi liên tiếp. Phải dưới 1 giây (SPEC mục 3).
const GATHER: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_secs(30);
/// Nhật ký đi quá mức này thì ghi lại snapshot, để lần khởi động sau vẫn nối tiếp được.
/// Nhật ký mặc định của Windows dài 32 MB.
const SAVE_EVERY: i64 = 16 << 20;

pub fn snapshot_path(folder: &Path, letter: char) -> PathBuf {
    folder.join(format!("{letter}.qcsnap"))
}

/// Chạy cho đến khi `stop` bật. `wake` bật khi `stop` bật, và khi ổ được bật hay tắt.
pub fn run(drive: &Drive, folder: &Path, stop: &Event, wake: &Arc<Event>) {
    let snapshot = snapshot_path(folder, drive.letter);
    let mut fresh = false;
    loop {
        // Tắt chuông trước rồi mới xem có gì đổi, để không bỏ sót lần đổi đến ngay sau đó.
        wake.reset();
        if stop.is_set() {
            return;
        }
        if !drive.is_on() {
            // Bật lại thì quét mới; giữ danh sách file của ổ đã tắt trên đĩa là thừa.
            _ = fs::remove_file(&snapshot);
            while !wake.wait(Duration::MAX) {}
            continue;
        }
        match once(drive, &snapshot, wake, fresh) {
            Ok(Ended::Stopped) => {}
            // Snapshot cũ không còn dùng được: lần sau quét lại từ đầu.
            Ok(Ended::Lost) => {
                fresh = true;
                wake.wait(GATHER);
            }
            Err(e) if !wake.is_set() => {
                drive.failed(e.to_string());
                fresh = true;
                wake.wait(RETRY);
            }
            // Lỗi do bị ngắt giữa chừng.
            Err(_) => {}
        }
    }
}

fn once(drive: &Drive, snapshot: &Path, stop: &Arc<Event>, fresh: bool) -> io::Result<Ended> {
    drive.scanning();
    let volume = Volume::open(drive.letter, Arc::clone(stop))?;
    let root = format!("{}:", drive.letter);
    let loaded = if fresh { None } else { load(&volume, &root, snapshot) };
    let is_new = loaded.is_none();
    let (index, mut at) = match loaded {
        Some(l) => l,
        None => build(&volume, &root)?,
    };
    let index = Arc::new(Mutex::new(index));
    let serial = volume.geometry().serial;
    let mut saved = at.next;
    // Ghi hỏng (đầy ổ chẳng hạn) chỉ làm lần khởi động sau chậm hơn, không ảnh hưởng việc tìm.
    let save = |at: &Position| _ = save(&index, at, serial, snapshot);
    if is_new {
        save(&at);
    }
    drive.publish(Arc::clone(&index));
    let ended = follow(&volume, &index, &mut at, |at| {
        if at.next - saved > SAVE_EVERY {
            save(at);
            saved = at.next;
        }
        stop.wait(GATHER);
    })?;
    if ended == Ended::Stopped {
        save(&at);
    }
    Ok(ended)
}

fn load(volume: &Volume, root: &str, path: &Path) -> Option<(VolumeIndex, Position)> {
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    resume(volume, root, file, len).ok()
}

/// Ghi file tạm rồi đổi tên, để mất điện giữa chừng không làm hỏng bản cũ.
fn save(index: &Mutex<VolumeIndex>, at: &Position, serial: u64, path: &Path) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    let mut out = BufWriter::new(File::create(&temp)?);
    locked(index).save(at, serial, &mut out)?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    fs::rename(&temp, path)
}
