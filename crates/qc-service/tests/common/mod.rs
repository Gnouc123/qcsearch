use std::sync::{Arc, Mutex};

use qc_core::index::{Index, NewEntry};
use qc_ntfs::live::VolumeIndex;
use qc_ntfs::map::FileMap;
use qc_service::catalog::Catalog;

/// Hai ổ C, D đã có chỉ mục; ổ E đang quét.
pub fn catalog() -> Catalog {
    let c = Catalog::new(['C', 'D', 'E']);
    for (drive, files) in c.drives.iter().zip([vec![("hoa don.txt", 1), ("khac.txt", 2)], vec![("Hóa đơn.pdf", 9)]])
    {
        let mut ix = Index::new();
        let root = ix.add_root(&format!("{}:", drive.letter)).unwrap();
        for (name, mtime) in files {
            ix.add(NewEntry { parent: Some(root), name: name.as_bytes(), is_dir: false, size: 5, mtime }).unwrap();
        }
        drive.publish(Arc::new(Mutex::new(VolumeIndex::new(ix, FileMap::default()))));
    }
    c
}
