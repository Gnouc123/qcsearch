include!("../../scripts/thong-tin-file.rs");

fn main() {
    let res = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../qc-ui/res");
    println!("cargo::rerun-if-changed=../qc-ui/res");
    let path = |name| res.join(name).to_str().unwrap().replace('\\', "/");
    let extra = format!("1 ICON \"{}\"\n1 24 \"{}\"", path("qcsearch.ico"), path("qcsearch.manifest"));
    embed("qcshell", "QCsearch - canh thanh tác vụ", &extra);
}
