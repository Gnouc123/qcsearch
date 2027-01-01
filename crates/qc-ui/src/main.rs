//! QCsearch: bấm Win+Space để tìm file.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    println!("QCsearch chỉ chạy trên Windows.");
}

#[cfg(windows)]
fn main() {
    if let Err(e) = windows::start() {
        qc_ui::setup::show_error(&format!("QCsearch gặp lỗi: {e}"));
        std::process::exit(1);
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::sync::Arc;

    use qc_service::pipe::PIPE_NAME;
    use qc_ui::app::{Options, run};
    use qc_ui::content::{pdf, pdf_helper};
    use qc_ui::{bar, open, settings, setup, start_menu};

    /// - không tham số: file vừa tải về thì mời cài; bản đã cài thì chạy và hiện cửa sổ
    /// - `--startup`: chạy ẩn khi đăng nhập
    /// - `--run`: chạy tại chỗ, không cài (để thử)
    /// - `--read-pdf`: đọc PDF cho QCsearch đang chạy, không có cửa sổ
    pub fn start() -> io::Result<()> {
        let argument = std::env::args().nth(1);
        let argument = argument.as_deref();
        if argument == Some(pdf_helper::ARGUMENT) {
            // Lỗi ở đây chỉ có nghĩa là bên hỏi đã đóng.
            _ = pdf::serve();
            return Ok(());
        }
        if argument != Some("--run") && !setup::is_installed_copy()? {
            return setup::install();
        }
        if setup::show_running() {
            return Ok(());
        }
        if argument != Some("--run") {
            bar::start_if_wanted();
        }
        run(Options {
            pipe: PIPE_NAME.into(),
            class: setup::CLASS.into(),
            choices: settings::load(),
            save: Arc::new(settings::save),
            show: argument != Some("--startup"),
            folders: settings::usual_folders(),
            apps: start_menu::list,
            history: settings::history_file(),
            pictures: settings::picture_file().zip(setup::picture_program()),
            documents: settings::document_file(),
            pdf_reader: std::env::current_exe()?,
            act: Arc::new(open::act),
        })
    }
}
