//! Đọc và viết số theo kiểu Việt Nam.

/// Ngăn hàng nghìn bằng khoảng trắng không ngắt dòng: dấu chấm dễ nhầm với dấu thập phân.
const GROUP: char = '\u{A0}';

/// Kết quả của máy tính hoặc đổi đơn vị.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    pub main: String,
    /// Điều QCsearch đã hiểu.
    pub note: String,
    /// Số để sao chép, dùng dấu phẩy thập phân. `None` nếu không tính được.
    pub copy: Option<String>,
}

/// Một dấu chấm hay phẩy là dấu thập phân; lặp lại thì ngăn hàng nghìn; có cả hai thì dấu cuối là thập phân.
pub fn parse(s: &str) -> Option<f64> {
    if !s.ends_with(|c: char| c.is_ascii_digit()) || !s.chars().all(|c| c.is_ascii_digit() || ".,".contains(c)) {
        return None;
    }
    let last = s.rfind(['.', ',']);
    let several = |mark: char| s.matches(mark).count() > 1;
    let (whole, decimals) = match last {
        Some(i) if !several(s[i..].chars().next()?) => (&s[..i], &s[i + 1..]),
        _ => (s, ""),
    };
    let mut groups = whole.split(['.', ',']);
    let first = groups.next()?;
    let mut digits = first.to_owned();
    if whole.contains(['.', ',']) {
        let mixed = whole.contains('.') && whole.contains(',');
        if mixed || !(1..=3).contains(&first.len()) {
            return None;
        }
        for g in groups {
            if g.len() != 3 {
                return None;
            }
            digits += g;
        }
    }
    format!("0{digits}.{decimals}0").parse().ok()
}

/// Một số đã làm tròn, sẵn sàng để hiện.
pub struct Shown {
    /// Để đọc: có ngăn hàng nghìn.
    pub text: String,
    /// Để sao chép.
    pub plain: String,
    pub rounded: bool,
}

/// Viết `v` với tối đa `digits` chữ số có nghĩa. Số nguyên dưới một triệu tỷ luôn viết đủ.
pub fn show(v: f64, digits: usize) -> Shown {
    // Bỏ dấu của số 0 âm.
    let v = if v == 0.0 { 0.0 } else { v };
    let scientific = format!("{v:.*e}", digits - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if v != 0.0 && !(-6..15).contains(&exponent) {
        let mantissa = trim(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };
        return Shown {
            text: format!("{mantissa} × 10^{exponent}"),
            plain: format!("{mantissa}E{sign}{:02}", exponent.abs()),
            rounded: differs(scientific.parse(), v),
        };
    }
    let places = if v.fract() == 0.0 { 0 } else { (digits as i32 - 1 - exponent).max(0) as usize };
    fixed(v, places)
}

/// Viết `v` với tối đa `places` chữ số thập phân.
pub fn fixed(v: f64, places: usize) -> Shown {
    let written = format!("{v:.places$}");
    let rounded = differs(written.parse(), v);
    let plain = match trim(&written) {
        zero if zero == "-0" => "0".to_owned(),
        other => other,
    };
    let (whole, decimals) = plain.split_at(plain.find(',').unwrap_or(plain.len()));
    let (sign, whole) = whole.split_at(usize::from(whole.starts_with('-')));
    let mut text = sign.to_owned();
    for (i, d) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            text.push(GROUP);
        }
        text.push(d);
    }
    Shown { text: text + decimals, plain, rounded }
}

/// Sai số của phép tính số thực không tính là làm tròn.
fn differs(written: Result<f64, std::num::ParseFloatError>, v: f64) -> bool {
    written.is_ok_and(|w| (w - v).abs() > v.abs() * 1e-14)
}

fn trim(s: &str) -> String {
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s };
    s.replace('.', ",")
}
