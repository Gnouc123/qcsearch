include!("../../scripts/thong-tin-file.rs");

fn main() {
    // Dùng chung manifest với QCsearch: nét trên mọi độ phóng, không đòi quyền quản trị.
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../qc-ui/res/qcsearch.manifest");
    let manifest = manifest.to_str().unwrap().replace('\\', "/");
    println!("cargo::rerun-if-changed={manifest}");
    embed("thu-nut-start", "Thử bắt cú bấm nút Start", &format!("1 24 \"{manifest}\""));
}
