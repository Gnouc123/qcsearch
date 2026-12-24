//! Đo tốc độ và RAM của lõi tìm kiếm trên dữ liệu giả lập.
//!
//! `qc-bench [số mục] [số luồng]`; mặc định 1.000.000 mục và số nhân trừ 1.

mod data;

use std::hint::black_box;
use std::time::{Duration, Instant};

use qc_core::engine::{LocalEngine, Request, SearchEngine};
use qc_core::index::Index;
use qc_core::query::{Clock, Input, Query, parse, with_words};
use qc_core::store::{Loader, Saver};

const CLOCK: Clock = Clock { now: 1_796_000_000, utc_offset: 7 * 3600 };
const LIMIT: usize = 50;
const REPEATS: usize = 100;

/// Truy vấn chạy "nguội": không dùng lại kết quả của lần trước.
const QUERIES: &[(&str, &str)] = &[
    ("a", "1 ký tự, khớp rất nhiều"),
    ("e", "1 ký tự, khớp rất nhiều"),
    ("1", "1 chữ số, khớp nhiều"),
    ("in", "2 ký tự, khớp nhiều"),
    ("hoa don", "tiếng Việt không dấu"),
    ("hóa đơn", "tiếng Việt có dấu"),
    ("hoà", "có dấu, không file nào đúng dấu"),
    ("á", "1 ký tự có dấu"),
    ("invoice budget 12", "3 từ"),
    ("khongcofilenaonhuthe", "không có kết quả"),
    ("windows | hoa don", "hoặc"),
    ("bao cao !pdf", "loại trừ"),
    ("img*2024*.jpg", "ký tự đại diện"),
    ("*1*", "ký tự đại diện, khớp nhiều"),
    ("ext:pdf", "chỉ bộ lọc đuôi file"),
    ("loai:tailieu", "chỉ bộ lọc loại"),
    ("size:>1gb", "chỉ bộ lọc dung lượng"),
    ("path:\"D:\\Công việc\" hoa don", "đường dẫn + chữ"),
    ("loai:anh ngay:30ngay", "loại + ngày"),
];

/// Gõ từng chữ một, như người dùng thật.
const TYPED: &[&str] = &[
    "hoa don thang 12",
    "hóa đơn công ty",
    "bao cao quy ext:pdf",
    "invoice",
    "img_2024",
    "readme",
    "windows update",
    "package.json",
    "a b c",
    "report final !draft",
];

/// Ghi chỉ mục ra file tạm rồi nạp lại, như khi dịch vụ khởi động lại.
fn snapshot(mut engine: LocalEngine) -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::temp_dir().join(format!("qc-bench-{}.tmp", std::process::id()));
    let start = Instant::now();
    let mut out = Saver::new(std::io::BufWriter::new(std::fs::File::create(&path)?));
    engine.index_mut().save(&mut out)?;
    drop(out.finish()?);
    let saved = start.elapsed();
    drop(engine);
    let size = std::fs::metadata(&path)?.len();
    let start = Instant::now();
    let mut from = Loader::new(std::fs::File::open(&path)?, size);
    Index::load(&mut from)?;
    from.finish()?;
    println!(
        "Snapshot {:.1} MB: ghi {} ms, nạp {} ms",
        mb(size as usize),
        saved.as_millis(),
        start.elapsed().as_millis()
    );
    std::fs::remove_file(&path)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let count = args.next().map_or(Ok(1_000_000), |a| a.parse())?;
    let cores = std::thread::available_parallelism()?.get();
    let threads = args.next().map_or(Ok(cores.saturating_sub(1).max(1)), |a| a.parse())?;

    let before = anonymous_ram();
    let start = Instant::now();
    let index = data::build(count, 2026)?;
    let built = start.elapsed();
    println!("Số mục: {}; nhân CPU: {cores}; luồng tìm: {threads}", index.len());
    println!("Sinh dữ liệu và dựng chỉ mục: {} ms", built.as_millis());
    let heap = index.heap_bytes();
    println!("RAM chỉ mục (tự tính): {:.1} MB", mb(heap));
    if let (Some(a), Some(b)) = (before, anonymous_ram()) {
        println!("RAM tiến trình tăng thêm (hệ điều hành báo): {:.1} MB", mb(b - a));
    }

    let mut engine = LocalEngine::with_threads(index, threads);
    println!("\n| Truy vấn | Loại | Kết quả | p50 (ms) | p95 (ms) | Chậm nhất (ms) |");
    println!("|---|---|---:|---:|---:|---:|");
    for (text, note) in QUERIES {
        let query = files(text)?;
        let mut total = 0;
        let mut times: Vec<_> = (0..REPEATS)
            .map(|_| {
                engine.index_mut(); // bỏ kết quả đã nhớ
                let (time, found) = measure(&mut engine, &query);
                total = found;
                time
            })
            .collect();
        println!("| `{}` | {note} | {total} | {} |", text.replace('|', "\\|"), summary(&mut times));
    }

    println!("\n| Gõ từng chữ | p50 (ms) | p95 (ms) | Chậm nhất (ms) |");
    println!("|---|---:|---:|---:|");
    let mut all = Vec::new();
    for text in TYPED {
        let mut times = Vec::new();
        for _ in 0..REPEATS / 5 {
            engine.index_mut();
            for (end, c) in text.char_indices() {
                // Bộ lọc đang gõ dở báo lỗi ngay, không cần tìm.
                if let Ok(query) = files(&text[..end + c.len_utf8()]) {
                    times.push(measure(&mut engine, &query).0);
                }
            }
        }
        println!("| `{text}` | {} |", summary(&mut times));
        all.append(&mut times);
    }
    println!("| **Tất cả** | {} |", summary(&mut all));

    similar(&mut engine)?;
    opened(&engine);
    updates(&mut engine)?;
    if let (Some(a), Some(b)) = (before, anonymous_ram()) {
        println!("\nRAM tiến trình sau khi đo xong: {:.1} MB", mb(b - a));
    }
    snapshot(engine)?;
    Ok(())
}

/// Đo việc tìm chữ gần giống, làm khi câu tìm không có kết quả.
fn similar(engine: &mut LocalEngine) -> Result<(), String> {
    println!("\n| Gõ sai | Gợi ý đầu tiên | p50 (ms) | p95 (ms) | Chậm nhất (ms) |");
    println!("|---|---|---:|---:|---:|");
    for text in ["hoa dno", "invocie", "hoadon", "windosw updaet", "bao caoo ext:pdf", "khongcofilenaonhuthe"] {
        let query = files(text)?;
        let mut first = String::new();
        let mut times: Vec<_> = (0..REPEATS / 5)
            .map(|_| {
                let start = Instant::now();
                let found = engine.similar(&query, None).unwrap_or_default();
                let time = start.elapsed();
                first = found.first().and_then(|n| with_words(text, &n.words)).unwrap_or_default();
                time
            })
            .collect();
        println!("| `{text}` | {first} | {} |", summary(&mut times));
    }
    Ok(())
}

/// Đo việc tìm chỗ của 500 mục hay mở, làm mỗi lần cửa sổ hiện.
fn opened(engine: &LocalEngine) {
    let index = engine.index();
    let ids: Vec<_> = index.ids().step_by((index.len() / 500).max(1)).take(500).collect();
    let paths: Vec<_> = ids.iter().filter_map(|id| index.path(*id)).collect();
    let paths: Vec<&[u8]> = paths.iter().map(Vec::as_slice).collect();
    let mut times = Vec::new();
    for _ in 0..REPEATS {
        let start = Instant::now();
        black_box(index.locate(&paths));
        times.push(start.elapsed());
    }
    println!("\n| Tìm chỗ {} mục hay mở | {} |", paths.len(), summary(&mut times));
}

/// Đo việc cập nhật chỉ mục khi file đổi tên.
fn updates(engine: &mut LocalEngine) -> Result<(), Box<dyn std::error::Error>> {
    let hits = engine.search(&Request::new(&files("hoa don")?, 10_000)).ok_or("bị hủy")?.hits;
    let mut times = Vec::new();
    for (n, hit) in hits.iter().enumerate() {
        let start = Instant::now();
        engine.index_mut().rename(hit.id, format!("Đã đổi tên {n}.pdf").as_bytes())?;
        times.push(start.elapsed());
    }
    println!("\n| Đổi tên {} file, mỗi file | {} |", hits.len(), summary(&mut times));
    Ok(())
}

/// Tìm và dựng thông tin cho các dòng kết quả, như giao diện sẽ cần.
fn measure(engine: &mut LocalEngine, query: &Query) -> (Duration, usize) {
    let start = Instant::now();
    let total = engine.search(&Request::new(query, LIMIT)).map_or(0, |r| {
        for hit in &r.hits {
            black_box(engine.info(hit.id));
        }
        r.total
    });
    (start.elapsed(), total)
}

fn files(text: &str) -> Result<Query, String> {
    match parse(text, &CLOCK) {
        Ok(Input::Files(q)) => Ok(q),
        Ok(_) => Err(format!("{text}: không phải truy vấn file")),
        Err(e) => Err(e.to_string()),
    }
}

fn summary(times: &mut [Duration]) -> String {
    times.sort_unstable();
    let at = |p: usize| times[(times.len() * p).div_ceil(100).max(1) - 1].as_secs_f64() * 1000.0;
    format!("{:.2} | {:.2} | {:.2}", at(50), at(95), at(100))
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / (1 << 20) as f64
}

/// RAM riêng của tiến trình theo hệ điều hành. Chỉ có trên Linux; trên Windows xem Task Manager.
fn anonymous_ram() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix("RssAnon:"))?;
    line.trim().strip_suffix("kB")?.trim().parse::<usize>().ok().map(|kb| kb * 1024)
}
