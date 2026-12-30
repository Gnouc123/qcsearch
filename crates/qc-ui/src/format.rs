//! Cách viết dung lượng, ngày, số đếm và đường dẫn trên giao diện.

/// Nhóm hàng nghìn bằng dấu chấm: `1.234.567`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(d);
    }
    out
}

/// 1 KB = 1024 byte, giống File Explorer.
pub fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{} byte", count(bytes));
    }
    let mut value = bytes as f64;
    let mut unit = "";
    for next in ["KB", "MB", "GB", "TB", "PB"] {
        value /= 1024.0;
        unit = next;
        // Làm tròn trước khi so, để không hiện "1024 KB".
        if (value * 10.0).round() < 10_240.0 {
            break;
        }
    }
    let tenths = (value * 10.0).round() as u64;
    match tenths % 10 {
        0 => format!("{} {unit}", tenths / 10),
        t => format!("{},{t} {unit}", tenths / 10),
    }
}

/// `ngày/tháng/năm` theo giờ địa phương.
pub fn date(utc_seconds: u32, utc_offset: i32) -> String {
    let days = (i64::from(utc_seconds) + i64::from(utc_offset)).div_euclid(86_400);
    // Đổi số ngày sang lịch Gregory; năm tính từ tháng 3 để ngày nhuận nằm ở cuối năm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{day:02}/{month:02}/{year}")
}

/// Tên và thư mục chứa. Thư mục gốc giữ dấu `\` cuối.
pub fn split_path(path: &[u8]) -> (&[u8], &[u8]) {
    match path.iter().rposition(|b| *b == b'\\') {
        Some(2) => (&path[3..], &path[..3]),
        Some(i) => (&path[i + 1..], &path[..i]),
        None => (path, b""),
    }
}

/// Tách "3 kết quả   Enter: mở" thành các cặp phím, việc và phần chữ còn lại.
pub fn footer_parts(text: &str) -> (Vec<(&str, &str)>, Vec<&str>) {
    const KEYS: [&str; 9] = ["Enter", "Tab", "Esc", "Delete", "Ctrl", "Shift", "↑", "dấu phẩy", "Chuột phải"];
    let (mut keys, mut notes) = (Vec::new(), Vec::new());
    for part in text.split("   ").map(str::trim).filter(|part| !part.is_empty()) {
        match part.split_once(": ") {
            Some((name, action)) if name.split('+').all(|key| KEYS.contains(&key)) => keys.push((name, action)),
            _ => notes.push(part),
        }
    }
    (keys, notes)
}
