//! Bấm đúp là chạy, không cài gì.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    println!("File thử chỉ chạy trên Windows.");
}

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    use thu_nut_start::panel;
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match &args[..] {
        [ask, way, file] if ask == panel::ASK_LAST => panel::ask_last(&way.to_string_lossy(), file.as_ref()),
        _ => panel::run(),
    }
}
