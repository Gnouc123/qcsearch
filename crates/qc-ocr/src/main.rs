//! Nhận dạng chữ trong ảnh và PDF quét, theo lời của giao diện (xem `qc_core::picture`).
//!
//! Là chương trình riêng để file hỏng chỉ làm sập nó, không làm sập cửa sổ tìm; và để bộ nhớ dùng khi nhận dạng
//! được trả lại hết khi xong việc. Nó chạy với quyền của người dùng, không ghi file và không dùng mạng.

#[cfg(windows)]
mod engine;
#[cfg(windows)]
mod image;

#[cfg(not(windows))]
fn main() {
    println!("Chương trình này chỉ chạy trên Windows.");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    // Lỗi ở đây chỉ có nghĩa là bên kia đã đóng hoặc không nạp được bộ nhận dạng; bên kia tự biết.
    if serve().is_ok() { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}

#[cfg(windows)]
fn serve() -> std::io::Result<()> {
    use qc_core::picture::{Ask, Reply};

    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    let engine = engine::Engine::new()?;
    let opener = image::Opener::new()?;
    Reply::Ready.send(&mut to)?;
    let mut file = None;
    while let Some(ask) = Ask::receive(&mut from)? {
        let reply = match ask {
            Ask::Open { path, letters } => {
                file = None;
                match opener.open(&path) {
                    Ok(f) => {
                        let pages = f.wanted_pages(letters);
                        file = (pages > 0).then_some((f, pages));
                        Reply::Pages(pages)
                    }
                    Err(_) => Reply::Bad,
                }
            }
            Ask::Page(n) => {
                let page = file.as_ref().map(|(f, _)| f.page(n));
                // Đóng ngay sau trang cuối, để người dùng xóa hay đổi tên được file.
                file = file.filter(|&(_, pages)| n + 1 < pages);
                match page {
                    Some(Ok(Some(image))) => engine.read(&image).map_or(Reply::Bad, Reply::Text),
                    Some(Ok(None)) => Reply::Text(String::new()),
                    Some(Err(_)) | None => Reply::Bad,
                }
            }
            // Câu hỏi dành cho chương trình đọc PDF.
            Ask::Words(_) | Ask::More | Ask::Enough => Reply::Bad,
        };
        reply.send(&mut to)?;
    }
    Ok(())
}
