//! Những thứ mã nguồn không bao giờ được dùng.

use std::fs;
use std::path::Path;

fn sources(folder: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push((path.to_string_lossy().replace('\\', "/"), fs::read_to_string(&path).unwrap()));
        }
    }
}

#[test]
fn nothing_forces_programs_to_close_or_touches_other_processes() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut all = Vec::new();
    for name in fs::read_dir(crates).unwrap() {
        let src = name.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut all);
        }
    }
    assert!(all.len() > 50, "chỉ thấy {} file", all.len());
    let banned = [
        "SHUTDOWN_FORCE",
        "SHUTDOWN_GRACE_OVERRIDE",
        "EWX_FORCE",
        "CreateRemoteThread",
        "WriteProcessMemory",
        "Image File Execution Options",
    ];
    for (path, text) in &all {
        for word in banned {
            assert!(!text.contains(word), "{path} có {word}");
        }
        // `taskbar.rs` chỉ hỏi tên tiến trình để biết menu Start của Windows có đang mở không.
        let reads_only = path.ends_with("qc-ui/src/taskbar.rs") && !text.contains("TerminateProcess");
        assert!(reads_only || !text.contains("StartMenuExperienceHost"), "{path} nhắc tới menu Start của Windows");
    }
}
