use qc_core::protocol::FileHit;
use qc_ui::icon::IconKey;

fn key(path: &str, is_dir: bool) -> IconKey {
    IconKey::of(&FileHit { path: path.as_bytes().to_vec(), is_dir, size: 0, mtime: 0 })
}

#[test]
fn files_of_one_type_share_an_icon() {
    assert_eq!(key(r"C:\a.PDF", false), IconKey::Type("pdf".into()));
    assert_eq!(key(r"C:\a.b\khongduoi", false), IconKey::Type(String::new()));
    assert_eq!(key(r"C:\a.pdf", true), IconKey::Folder);
}

#[test]
fn programs_and_shortcuts_have_their_own_icon() {
    for path in [r"shell:AppsFolder\Zalo.a", r"C:\a.exe", r"C:\a.LNK", r"C:\a.ico"] {
        assert_eq!(key(path, false), IconKey::File(path.as_bytes().to_vec()));
    }
}
