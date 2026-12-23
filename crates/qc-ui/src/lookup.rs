//! Tra từ điển ở luồng nền, vì lần đầu đọc một trang có thể phải chờ ổ đĩa.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use qc_core::dictionary::Dictionary;

use crate::mail::{Event, Mailbox};
use crate::map::Map;

const LIMIT: usize = 40;

/// Gửi số của lượt tra và chữ cần tra vào kênh trả về. File chỉ được mở khi tra lần đầu.
pub fn start(file: Option<PathBuf>, mail: Arc<Mailbox>) -> mpsc::Sender<(u32, String)> {
    let (ask, asked) = mpsc::channel::<(u32, String)>();
    std::thread::spawn(move || {
        let mut dictionary = None;
        while let Ok(mut last) = asked.recv() {
            // Chỉ câu mới nhất còn có ích.
            while let Ok(newer) = asked.try_recv() {
                last = newer;
            }
            if dictionary.is_none() {
                dictionary = file.as_ref().and_then(|f| Map::open(f).ok()).and_then(Dictionary::new);
            }
            let found = dictionary.as_ref().map(|d| d.find(&last.1, LIMIT));
            mail.post(Event::Words(last.0, found));
        }
    });
    ask
}
