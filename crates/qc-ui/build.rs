fn main() {
    println!("cargo::rerun-if-changed=res");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        // Chỉ gắn vào qcsearch.exe, không gắn vào bài kiểm tra.
        embed_resource::compile_for("res/qcsearch.rc", ["qcsearch"], embed_resource::NONE).manifest_required().unwrap();
    }
}
