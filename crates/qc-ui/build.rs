include!("../../scripts/thong-tin-file.rs");

fn main() {
    println!("cargo::rerun-if-changed=res");
    let res = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("res");
    let path = |name| res.join(name).to_str().unwrap().replace('\\', "/");
    let extra = format!("1 ICON \"{}\"\n1 24 \"{}\"", path("qcsearch.ico"), path("qcsearch.manifest"));
    embed("qcsearch", "QCsearch - tìm file", &extra);
}
