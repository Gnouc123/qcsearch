//! Tìm ứng dụng theo tên. Danh sách lấy từ Windows ở `start_menu`.

use qc_core::query::{Clock, Input, Test, TextTerm, parse};
use qc_core::text::fold;
use unicode_normalization::UnicodeNormalization;

/// Mỗi ứng dụng có đường dẫn dạng `shell:AppsFolder\mã`, hoặc là một shortcut trong Start Menu.
pub const APPS_FOLDER: &str = r"shell:AppsFolder\";
/// Số ứng dụng hiện cùng lúc khi tìm mọi thứ. Phần còn lại của cửa sổ dành cho file.
pub const SHOWN: usize = 4;
const TIER: i32 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// WTF-8, mở được như đường dẫn file.
    pub path: Vec<u8>,
    /// Tên đã bỏ dấu, chỉ còn chữ và số, viết liền: `7-Zip File` thành `7zipfile`.
    joined: String,
    /// Chỗ bắt đầu của từng từ trong `joined`.
    starts: Vec<usize>,
    initials: String,
}

impl App {
    pub fn new(name: String, path: Vec<u8>) -> Self {
        let (mut joined, mut starts, mut initials) = (String::new(), Vec::new(), String::new());
        for word in words(&name) {
            let word = fold(&word);
            starts.push(joined.len());
            initials.extend(word.chars().next());
            joined += &word;
        }
        Self { name, path, joined, starts, initials }
    }

    fn has_word(&self, term: &str) -> bool {
        self.starts.iter().any(|s| self.joined[*s..].starts_with(term))
    }

    /// Càng cao càng khớp; `None` nếu không khớp.
    fn score(&self, terms: &[String]) -> Option<i32> {
        let tier = match terms {
            [one] if *one == self.joined => 4,
            _ if terms.concat() == self.joined => 4,
            _ if terms.iter().all(|t| self.has_word(t)) => {
                if self.joined.starts_with(&terms[0]) {
                    3
                } else {
                    2
                }
            }
            [one] if one.len() >= 2 && *one == self.initials => 2,
            [one] if one.len() >= 2 && self.initials.starts_with(one) => 1,
            _ => return None,
        };
        Some(tier * TIER - self.joined.len().min(255) as i32)
    }
}

/// Tách tên thành từ: theo dấu cách, dấu nối, và chỗ đổi kiểu chữ như `PowerPoint`, `Office365`.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last: Option<char> = None;
    for c in name.nfc() {
        if !c.is_alphanumeric() {
            last = None;
            continue;
        }
        let new = last.is_none_or(|l| (c.is_uppercase() && l.is_lowercase()) || (c.is_numeric() != l.is_numeric()));
        match out.last_mut() {
            Some(word) if !new => word.push(c),
            _ => out.push(c.into()),
        }
        last = Some(c);
    }
    out
}

/// Vị trí các ứng dụng khớp nhất, tối đa `most`, tốt nhất trước. Chỉ tìm khi `text` là chữ thường, không có bộ lọc.
pub fn find(apps: &[App], text: &str, most: usize, boost: impl Fn(&App) -> u16) -> Vec<usize> {
    let Some(terms) = plain_words(text) else { return Vec::new() };
    let folds: Vec<String> = terms.iter().map(|t| t.fold.chars().filter(|c| c.is_alphanumeric()).collect()).collect();
    if folds.is_empty() || folds.iter().any(String::is_empty) {
        return Vec::new();
    }
    let accents: Vec<_> = terms.iter().filter_map(|t| t.accent.as_ref()).collect();
    let mut found: Vec<(i32, usize)> = apps
        .iter()
        .enumerate()
        .filter_map(|(i, app)| Some((app.score(&folds)? + i32::from(boost(app)), i)))
        .filter(|(_, i)| accents.iter().all(|a| a.is_in(&apps[*i].name)))
        .collect();
    found.sort_by_key(|(score, _)| -score);
    found.truncate(most);
    found.into_iter().map(|(_, i)| i).collect()
}

/// Vị trí của mọi ứng dụng, theo thứ tự chữ cái, không phân biệt dấu.
pub fn by_name(apps: &[App]) -> Vec<usize> {
    let mut all: Vec<usize> = (0..apps.len()).collect();
    all.sort_by_cached_key(|i| (fold(&apps[*i].name), *i));
    all
}

fn plain_words(text: &str) -> Option<Vec<TextTerm>> {
    let Ok(Input::Files(query)) = parse(text, &Clock { now: 0, utc_offset: 0 }) else { return None };
    if query.content.is_some() || query.alternatives.len() != 1 {
        return None;
    }
    let atoms = query.alternatives.into_iter().flatten();
    atoms.map(|a| if let (false, Test::Text(t)) = (a.negated, a.test) { Some(t) } else { None }).collect()
}

/// Thêm vào `apps` các shortcut có tên chưa có.
pub fn without_repeats(mut apps: Vec<App>, shortcuts: Vec<App>) -> Vec<App> {
    for s in shortcuts {
        if !apps.iter().any(|a| fold(&a.name) == fold(&s.name)) {
            apps.push(s);
        }
    }
    apps
}
