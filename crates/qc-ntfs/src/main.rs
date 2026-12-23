//! Công cụ thử việc đọc ổ NTFS. Chỉ đọc, không ghi gì lên ổ.
//!
//! `qcscan <ổ hoặc file ảnh đĩa> [--so <thư mục gốc>] [--tim <truy vấn>] [--theo-doi]`

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Instant;

use qc_core::engine::{Request, SearchEngine};
use qc_core::query::{Clock, Input, parse};
use qc_ntfs::check::compare;
use qc_ntfs::disk::{Disk, ReadAt};
use qc_ntfs::live::VolumeIndex;
use qc_ntfs::scan::scan;

const HELP: &str = "Cách dùng: qcscan <C: hoặc file ảnh đĩa> [--so <thư mục gốc>] [--tim <truy vấn>] [--theo-doi]
  --so        so chỉ mục với danh sách file thật, ví dụ --so E:\\
  --tim       tìm thử, ví dụ --tim \"hoa don ext:pdf\"
  --theo-doi  (chỉ Windows) cập nhật khi file thay đổi, in số mục sau mỗi đợt, Ctrl+C để dừng";

type Failure = Box<dyn std::error::Error>;

/// File ảnh của một ổ NTFS.
struct Image(File);

impl ReadAt for Image {
    #[cfg(unix)]
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        std::os::unix::fs::FileExt::read_exact_at(&self.0, buf, offset)
    }

    #[cfg(windows)]
    fn read_at(&self, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
        while !buf.is_empty() {
            let n = std::os::windows::fs::FileExt::seek_read(&self.0, buf, offset)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

#[derive(Default)]
struct Options {
    target: String,
    check: Option<String>,
    find: Option<String>,
    watch: bool,
}

fn options() -> Option<Options> {
    let mut o = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--so" => o.check = Some(args.next()?),
            "--tim" => o.find = Some(args.next()?),
            "--theo-doi" => o.watch = true,
            _ if o.target.is_empty() && !a.starts_with("--") => o.target = a,
            _ => return None,
        }
    }
    Some(o).filter(|o| !o.target.is_empty())
}

fn drive_letter(target: &str) -> Option<char> {
    match target.trim_end_matches('\\').as_bytes() {
        [c, b':'] if c.is_ascii_alphabetic() => Some(c.to_ascii_uppercase() as char),
        _ => None,
    }
}

fn main() -> Result<(), Failure> {
    let Some(o) = options() else {
        println!("{HELP}");
        return Ok(());
    };
    match drive_letter(&o.target) {
        Some(letter) => run_drive(letter, &o),
        None => {
            let started = Instant::now();
            let disk = Disk::open(Image(File::open(&o.target)?))?;
            let found = scan(&disk, "X:")?;
            println!("Bảng file: {} bản ghi; bị ghi dở: {}", disk.records(), found.torn.len());
            let mut volume = found.volume;
            show(&mut volume, started, &o)
        }
    }
}

fn show(volume: &mut VolumeIndex, started: Instant, o: &Options) -> Result<(), Failure> {
    println!("Lập chỉ mục: {} mục trong {} ms", volume.index().len(), started.elapsed().as_millis());
    println!("RAM chỉ mục (tự tính): {:.1} MB", volume.heap_bytes() as f64 / 1e6);
    if let Some(text) = &o.find {
        find(volume, text)?;
    }
    if let Some(mount) = &o.check {
        let report = compare(volume, Path::new(mount))?;
        print!("{report}");
        if !report.is_clean() {
            return Err("chỉ mục không khớp với ổ".into());
        }
    }
    Ok(())
}

fn find(volume: &mut VolumeIndex, text: &str) -> Result<(), Failure> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs() as i64;
    let query = match parse(text, &Clock { now, utc_offset: 7 * 3600 }) {
        Ok(Input::Files(q)) => q,
        Ok(_) => return Err("công cụ này chỉ tìm tên file".into()),
        Err(e) => return Err(e.to_string().into()),
    };
    let started = Instant::now();
    let found = volume.engine.search(&Request::new(&query, 20)).ok_or("truy vấn bị hủy")?;
    println!("{} kết quả trong {:.2} ms", found.total, started.elapsed().as_secs_f64() * 1e3);
    for hit in found.hits {
        if let Some(info) = volume.engine.info(hit.id) {
            println!("  {}", String::from_utf8_lossy(&info.path));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_drive(_: char, _: &Options) -> Result<(), Failure> {
    Err("chỉ đọc được ổ đĩa trực tiếp trên Windows; ở đây hãy dùng file ảnh đĩa".into())
}

#[cfg(windows)]
fn run_drive(letter: char, o: &Options) -> Result<(), Failure> {
    use qc_ntfs::live::{build, follow};
    use qc_ntfs::win::{Event, Volume};
    use std::sync::{Arc, Mutex};

    let stop = Arc::new(Event::new()?);
    let started = Instant::now();
    let open = Volume::open(letter, stop)
        .map_err(|e| format!("không mở được ổ {letter}: (cần chạy bằng quyền admin): {e}"))?;
    let (mut volume, mut at) = build(&open, &format!("{letter}:"))?;
    show(&mut volume, started, o)?;
    if o.watch {
        let shared = Mutex::new(volume);
        let ended = follow(&open, &shared, &mut at, |_| {
            if let Ok(v) = shared.lock() {
                println!("{} mục", v.index().len());
            }
        })?;
        println!("Dừng theo dõi: {ended:?}");
    }
    Ok(())
}
