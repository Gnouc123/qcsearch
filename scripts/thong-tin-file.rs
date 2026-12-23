// Dùng chung cho build.rs của hai chương trình: phần "Chi tiết" khi xem thuộc tính file .exe.

const AUTHOR: &str = env!("CARGO_PKG_AUTHORS");

/// Ghi file .rc gồm `extra` và thông tin phiên bản, rồi gắn vào `program`.
fn embed(program: &str, description: &str, extra: &str) {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../scripts/thong-tin-file.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let numbers = format!("{},0", version.replace('.', ","));
    let text = format!(
        r#"#pragma code_page(65001)
{extra}
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "042A04B0"
    BEGIN
      VALUE "CompanyName", "{AUTHOR}"
      VALUE "FileDescription", "{description}"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "{program}"
      VALUE "LegalCopyright", "© 2026 {AUTHOR}"
      VALUE "OriginalFilename", "{program}.exe"
      VALUE "ProductName", "QCsearch"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x042A, 0x04B0
  END
END
"#
    );
    let file = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join(format!("{program}.rc"));
    std::fs::write(&file, text).unwrap();
    embed_resource::compile_for(&file, [program], embed_resource::NONE).manifest_required().unwrap();
}
