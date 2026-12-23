//! So chỉ mục với danh sách file mà hệ điều hành liệt kê. Chỉ dùng để kiểm tra.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use qc_core::engine::SearchEngine;

use crate::live::VolumeIndex;

#[derive(Debug, Default)]
pub struct Report {
    /// Số mục giống nhau ở hai bên.
    pub same: usize,
    pub only_on_disk: Vec<String>,
    pub only_in_index: Vec<String>,
    /// File có dung lượng hoặc ngày sửa khác nhau.
    pub different: Vec<String>,
    /// Thư mục hệ điều hành không cho đọc; mọi thứ bên trong không được so.
    pub unreadable: Vec<String>,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.only_on_disk.is_empty() && self.only_in_index.is_empty() && self.different.is_empty()
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Khớp: {} mục", self.same)?;
        let groups = [
            ("Có trên ổ, thiếu trong chỉ mục", &self.only_on_disk),
            ("Thừa trong chỉ mục", &self.only_in_index),
            ("Sai dung lượng hoặc ngày", &self.different),
            ("Thư mục không đọc được (bỏ qua)", &self.unreadable),
        ];
        for (title, items) in groups {
            writeln!(f, "{title}: {}", items.len())?;
            for i in items.iter().take(10) {
                writeln!(f, "  {i}")?;
            }
        }
        Ok(())
    }
}

type Listing = BTreeMap<Vec<u8>, (bool, u64, u32)>;

#[cfg(windows)]
fn name_bytes(name: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    qc_core::text::wtf8_from_utf16(&name.encode_wide().collect::<Vec<_>>())
}

#[cfg(unix)]
fn name_bytes(name: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    name.as_bytes().to_vec()
}

fn walk(dir: &Path, at: &[u8], out: &mut Listing, unreadable: &mut Vec<Vec<u8>>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        unreadable.push(at.to_vec());
        return;
    };
    for e in entries {
        let Ok(e) = e else {
            unreadable.push(at.to_vec());
            return;
        };
        let mut path = at.to_vec();
        path.push(b'\\');
        path.extend(name_bytes(&e.file_name()));
        let Ok(meta) = e.metadata() else { continue };
        let time = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        // Liên kết thư mục (junction) là một mục, không đi vào trong.
        let is_dir = meta.is_dir();
        if is_dir {
            walk(&e.path(), &path, out, unreadable);
        }
        out.insert(path, (is_dir, meta.len(), time.map_or(0, |t| t.as_secs() as u32)));
    }
}

/// `mount` là nơi hệ điều hành thấy gốc ổ, ví dụ `E:\`.
pub fn compare(volume: &VolumeIndex, mount: &Path) -> io::Result<Report> {
    let (mut disk, mut unreadable) = (Listing::new(), Vec::new());
    std::fs::read_dir(mount)?;
    walk(mount, b"", &mut disk, &mut unreadable);

    let mut report = Report::default();
    let show = |p: &[u8]| String::from_utf8_lossy(p).into_owned();
    let hidden =
        |p: &[u8]| unreadable.iter().any(|u| p.strip_prefix(u.as_slice()).is_some_and(|rest| rest.starts_with(b"\\")));
    for id in volume.index().ids() {
        let Some(info) = volume.engine.info(id) else {
            report.only_in_index.push(format!("mục {id} mất thư mục cha"));
            continue;
        };
        // Bỏ phần `E:`; riêng gốc ổ thì không so.
        let start = info.path.iter().position(|b| *b == b'\\').unwrap_or(0);
        let path = &info.path[start..];
        if path == b"\\" {
            continue;
        }
        match disk.remove(path) {
            Some((is_dir, size, time)) => {
                let same = is_dir == info.is_dir && (is_dir || (size, time) == (info.size, info.mtime));
                if same {
                    report.same += 1;
                } else {
                    let (a, b) = (info.size, info.mtime);
                    report.different.push(format!("{}: chỉ mục {a}, {b}; ổ {size}, {time}", show(path)));
                }
            }
            None if hidden(path) => {}
            None => report.only_in_index.push(show(path)),
        }
    }
    report.only_on_disk = disk.keys().map(|p| show(p)).collect();
    report.unreadable = unreadable.iter().map(|p| show(p)).collect();
    Ok(report)
}
