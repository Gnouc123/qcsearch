//! Chỉ mục nhỏ cho các bài thử không cần dịch vụ thật.

use std::path::Path;
use std::sync::{Arc, Mutex};

use qc_core::index::{Index, NewEntry};
use qc_ntfs::live::VolumeIndex;
use qc_ntfs::map::FileMap;
use qc_service::catalog::Catalog;

/// Chỉ mục chỉ có `folder` và các file trong đó.
pub fn catalog(folder: &Path, files: &[&str]) -> Catalog {
    let text = folder.to_str().unwrap();
    let mut parts = text.split('\\');
    let drive = parts.next().unwrap();
    let c = Catalog::new(drive.chars().next());
    let mut ix = Index::new();
    let mut at = ix.add_root(drive).unwrap();
    for part in parts {
        let entry = NewEntry { parent: Some(at), name: part.as_bytes(), is_dir: true, size: 0, mtime: 0 };
        at = ix.add(entry).unwrap();
    }
    for (i, name) in files.iter().enumerate() {
        let mtime = 1_790_000_000 - i as u32;
        ix.add(NewEntry { parent: Some(at), name: name.as_bytes(), is_dir: false, size: 5, mtime }).unwrap();
    }
    c.drives[0].publish(Arc::new(Mutex::new(VolumeIndex::new(ix, FileMap::default()))));
    c
}
