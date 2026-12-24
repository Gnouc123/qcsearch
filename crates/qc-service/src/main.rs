//! Dịch vụ nền của QCsearch.

#[cfg(not(windows))]
fn main() {
    println!("Dịch vụ này chỉ chạy trên Windows.");
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    match windows::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Lỗi: {e}");
            // Mã lỗi của Windows, để giao diện báo lại được lý do.
            std::process::exit(e.raw_os_error().filter(|c| *c != 0).unwrap_or(1))
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::time::Instant;

    use qc_core::protocol::{Answer, Ask, Request};
    use qc_service::pipe::{Client, PIPE_NAME};
    use qc_service::security::{Sid, is_elevated};
    use qc_service::{service, setup};

    const HELP: &str = "Dịch vụ nền của QCsearch.
  --install           cài và chạy dịch vụ (Windows sẽ hỏi quyền admin)
  --uninstall         gỡ sạch dịch vụ
  --start             chạy lại dịch vụ đã cài
  --status            xem trạng thái từng ổ
  --query <chữ cần tìm>  tìm thử";

    pub fn run() -> io::Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["--service", sid] => service::run(Sid::parse(sid)?, setup::data_folder()?),
            // Lấy mã tài khoản trước khi xin quyền admin: người dùng thường có thể nhập tài khoản admin khác.
            ["--install"] if !is_elevated()? => elevate(&format!("--install {}", Sid::current()?.as_str())),
            ["--install"] => install(&Sid::current()?),
            ["--install", sid] => install(&Sid::parse(sid)?),
            ["--uninstall"] if !is_elevated()? => elevate("--uninstall"),
            ["--uninstall"] => {
                let left = setup::uninstall()?;
                println!("Đã gỡ dịch vụ.");
                left.iter().for_each(|l| println!("{l}"));
                Ok(())
            }
            ["--start"] if !is_elevated()? => elevate("--start"),
            ["--start"] => setup::start(),
            ["--status"] => ask(Ask::Status),
            ["--query", text] => ask(Ask::Search { limit: 20, utc_offset: 7 * 3600, text: (*text).to_owned() }),
            _ => {
                println!("{HELP}");
                Ok(())
            }
        }
    }

    fn install(user: &Sid) -> io::Result<()> {
        setup::install(user)?;
        println!("Đã cài và chạy dịch vụ.");
        Ok(())
    }

    fn elevate(parameters: &str) -> io::Result<()> {
        match setup::run_elevated(&std::env::current_exe()?, parameters)? {
            0 => {
                println!("Xong.");
                Ok(())
            }
            _ => Err(io::Error::other("không thành công; mở Terminal bằng quyền admin rồi chạy lại để xem lý do")),
        }
    }

    fn ask(body: Ask) -> io::Result<()> {
        let client = Client::connect(PIPE_NAME)?;
        let started = Instant::now();
        client.send(&Request { id: 1, body })?;
        let answer = client.receive()?.body;
        let time = started.elapsed().as_secs_f64() * 1000.0;
        match answer {
            Answer::Files { total, updating, hits } => {
                println!("{total} kết quả trong {time:.1} ms{}", if updating { " (đang cập nhật)" } else { "" });
                for h in hits {
                    println!("  {}", String::from_utf8_lossy(&h.path));
                }
            }
            // Công cụ này không hỏi những thứ đó.
            Answer::Candidates { .. } | Answer::Scope { .. } | Answer::Similar(_) => {}
            Answer::BadQuery(why) => println!("{why}"),
            Answer::Status(drives) => {
                for d in drives {
                    println!("{}: {:?}, {} mục {}", d.letter, d.state, d.entries, d.problem);
                }
            }
        }
        Ok(())
    }
}
