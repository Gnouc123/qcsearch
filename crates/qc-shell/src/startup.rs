//! Ứng dụng nào được tự chạy khi đăng nhập. Chỉ quyết định; đọc registry và mở ứng dụng nằm ở `run_apps.rs`.

/// Một mục tự chạy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub command: String,
}

/// Quản lý tác vụ ghi lựa chọn bật tắt ở `StartupApproved`: byte đầu lẻ là đã tắt. Không có gì là bật.
pub fn is_allowed(approved: Option<&[u8]>) -> bool {
    approved.and_then(|b| b.first()).is_none_or(|b| b % 2 == 0)
}

/// Bỏ mục đã tắt, mục của chính thanh (người canh đang chạy rồi), và lệnh trùng nhau.
pub fn choose(all: Vec<(Entry, Option<Vec<u8>>)>, ours: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (entry, approved) in all {
        let same = |e: &Entry| e.command.trim().eq_ignore_ascii_case(entry.command.trim());
        let skip = !is_allowed(approved.as_deref()) || entry.name.eq_ignore_ascii_case(ours);
        if !skip && !entry.command.trim().is_empty() && !out.iter().any(same) {
            out.push(entry);
        }
    }
    out
}

/// Tách chương trình và tham số, khi phải mở bằng cách khác.
pub fn split(command: &str) -> (&str, &str) {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split_once('"').map_or((rest, ""), |(program, args)| (program, args.trim()));
    }
    // Đường dẫn có dấu cách mà không có ngoặc kép: cắt ngay sau ".exe".
    let lower = command.to_ascii_lowercase();
    let end =
        lower.match_indices(".exe").map(|(i, _)| i + 4).find(|i| lower[*i..].chars().next().is_none_or(|c| c == ' '));
    let end = end.or_else(|| command.find(' ')).unwrap_or(command.len());
    (&command[..end], command[end..].trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, command: &str, approved: Option<&[u8]>) -> (Entry, Option<Vec<u8>>) {
        (Entry { name: name.into(), command: command.into() }, approved.map(<[u8]>::to_vec))
    }

    #[test]
    fn switched_off_ours_and_repeated_entries_are_left_out() {
        let all = vec![
            entry("Go", r"C:\go.exe", None),
            entry("Bat", r"C:\bat.exe", Some(&[2, 0, 0])),
            entry("Tat", r"C:\tat.exe", Some(&[3, 0, 0, 0, 9])),
            entry("QCsearchThanh", r"C:\qcshell.exe", None),
            entry("Go2", r" c:\GO.exe ", None),
            entry("Trong", "  ", None),
        ];
        let names: Vec<_> = choose(all, "QCsearchThanh").into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Go", "Bat"]);
    }

    #[test]
    fn commands_split_like_windows_does() {
        assert_eq!(split(r#""C:\A b\c.exe" --x "y""#), (r"C:\A b\c.exe", r#"--x "y""#));
        assert_eq!(split(r"C:\Program Files\a.exe /min"), (r"C:\Program Files\a.exe", "/min"));
        assert_eq!(split(r"C:\x.executor\a.exe"), (r"C:\x.executor\a.exe", ""));
        assert_eq!(split("rundll32 a,b"), ("rundll32", "a,b"));
        assert_eq!(split(r#""C:\a.exe"#), (r"C:\a.exe", ""));
    }
}
