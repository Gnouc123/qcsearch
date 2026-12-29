//! Đọc các ô đang ghim ở menu Start của Windows, từ file XML do lệnh `Export-StartLayout` ghi ra.

use crate::apps::{APPS_FOLDER, App};
use crate::history::Item;
use crate::pins::{FIRST_GROUP, Pins};

/// Một ô: đường dẫn để mở, và chỗ đứng trong nhóm.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Tile {
    row: i32,
    column: i32,
    /// `None` với các ô không mở được như một ứng dụng, ví dụ trang web ghim từ Edge.
    path: Option<String>,
}

/// Tên nhóm và các ô, đúng thứ tự trên màn hình.
type Groups = Vec<(String, Vec<Tile>)>;

/// Kết quả nhập.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    /// Các ô không có ứng dụng tương ứng trong máy.
    pub skipped: usize,
}

/// Ghim thêm vào `pins` các ứng dụng trong `file`. Mục đã ghim thì giữ nguyên chỗ.
/// `None` nếu không phải file bố cục của menu Start.
pub fn import(file: &[u8], apps: &[App], pins: &mut Pins) -> Option<Imported> {
    let mut done = Imported::default();
    for (name, tiles) in read(&decode(file)?)? {
        for tile in tiles {
            let app = tile.path.and_then(|path| find(apps, &path));
            let Some(app) = app else {
                done.skipped += 1;
                continue;
            };
            if pins.position(&app.path).is_some() {
                continue;
            }
            let group = pins.group(if name.trim().is_empty() { FIRST_GROUP } else { &name });
            pins.add(group, Item { path: app.path.clone(), app: Some(app.name.clone()), is_dir: false });
            done.added += 1;
        }
    }
    Some(done)
}

/// Mã ứng dụng của Windows không phân biệt chữ hoa, chữ thường.
fn find<'a>(apps: &'a [App], path: &str) -> Option<&'a App> {
    apps.iter().find(|a| a.path.eq_ignore_ascii_case(path.as_bytes()))
}

fn decode(file: &[u8]) -> Option<String> {
    match file {
        [0xFF, 0xFE, rest @ ..] => {
            let units = rest.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b));
            String::from_utf16(&units.collect::<Vec<_>>()).ok()
        }
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        _ => String::from_utf8(file.to_vec()).ok(),
    }
}

fn read(text: &str) -> Option<Groups> {
    let mut groups: Groups = Vec::new();
    let mut is_layout = false;
    // Ô nằm trong thư mục thì đứng ở chỗ của thư mục.
    let mut folder = None;
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = &comment[comment.find("-->")? + 3..];
            continue;
        }
        let tag = &rest[..end_of_tag(rest)?];
        rest = &rest[tag.len() + 1..];
        let (name, attributes) = tag.split_once(|c: char| c.is_whitespace()).unwrap_or((tag, ""));
        let closed_at_once = tag.ends_with('/');
        // Bỏ tiền tố như `start:`, vì nó có thể đổi theo cách khai.
        let name = name.trim_end_matches('/');
        let (closing, name) = name.strip_prefix('/').map_or((false, name), |n| (true, n));
        let name = name.rsplit(':').next().unwrap_or_default();
        let get = |key| attribute(attributes, key);
        let at = || {
            let number = |key| get(key).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            folder.unwrap_or_else(|| (number("Row"), number("Column")))
        };
        match (name, closing) {
            ("LayoutModificationTemplate", false) => is_layout = true,
            ("Group" | "AppendGroup", false) => groups.push((get("Name").unwrap_or_default(), Vec::new())),
            ("Folder", true) => folder = None,
            ("Folder", false) if !closed_at_once => folder = Some(at()),
            ("Tile" | "DesktopApplicationTile" | "SecondaryTile", false) => {
                let id = match name {
                    "Tile" => get("AppUserModelID"),
                    "DesktopApplicationTile" => get("DesktopApplicationID"),
                    _ => None,
                };
                let (row, column) = at();
                if groups.is_empty() {
                    groups.push(Default::default());
                }
                let path = id.filter(|id| !id.is_empty()).map(|id| format!("{APPS_FOLDER}{id}"));
                groups.last_mut()?.1.push(Tile { row, column, path });
            }
            _ => {}
        }
    }
    for (_, tiles) in &mut groups {
        // Giữ thứ tự của các ô cùng nằm trong một thư mục.
        tiles.sort_by_key(|t| (t.row, t.column));
    }
    is_layout.then_some(groups)
}

/// Chỗ của dấu `>` đóng thẻ, không kể dấu nằm trong giá trị.
fn end_of_tag(text: &str) -> Option<usize> {
    let mut quote = None;
    text.char_indices().find_map(|(i, c)| match (quote, c) {
        (None, '>') => Some(i),
        (None, '"' | '\'') => {
            quote = Some(c);
            None
        }
        (Some(q), _) if q == c => {
            quote = None;
            None
        }
        _ => None,
    })
}

fn attribute(mut text: &str, wanted: &str) -> Option<String> {
    loop {
        let (key, after) = text.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| ['"', '\''].contains(c))?;
        let (value, next) = after[1..].split_once(quote)?;
        if key.trim() == wanted {
            return Some(plain(value));
        }
        text = next;
    }
}

/// Đổi các mã như `&amp;`, `&#7871;` về chữ. Mã lạ thì để nguyên.
fn plain(mut text: &str) -> String {
    let mut out = String::new();
    while let Some(at) = text.find('&') {
        out += &text[..at];
        text = &text[at + 1..];
        let known = text.split_once(';').and_then(|(code, rest)| {
            let c = match code {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => {
                    let number = code.strip_prefix('#')?;
                    let hex = number.strip_prefix(['x', 'X']).map(|h| u32::from_str_radix(h, 16));
                    char::from_u32(hex.unwrap_or_else(|| number.parse()).ok()?)?
                }
            };
            Some((c, rest))
        });
        match known {
            Some((c, rest)) => {
                out.push(c);
                text = rest;
            }
            None => out.push('&'),
        }
    }
    out + text
}
