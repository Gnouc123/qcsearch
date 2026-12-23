//! Máy tính: phân tích biểu thức rồi tính, không chạy mã nào từ chữ người dùng gõ (SPEC mục 10.3).

use crate::number::{Figure, parse, show};
use crate::text::fold;

const DIGITS: usize = 12;
/// Số lớp ngoặc lồng nhau tối đa, để câu dài bất thường không làm tràn ngăn xếp.
const DEPTH: usize = 64;

/// `None` nếu chữ này không phải phép tính.
pub fn calculate(text: &str) -> Option<Figure> {
    let text = text.trim();
    let text = text.strip_suffix('=').unwrap_or(text).trim_end();
    if looks_like_a_name(text) {
        return None;
    }
    let mut p = Parser { rest: text, steps: 0, depth: 0, problem: None };
    let sum = p.sum()?;
    if !p.rest.trim_start().is_empty() || p.steps == 0 {
        return None;
    }
    let problem = p.problem.or_else(|| (!sum.value.is_finite()).then_some("Kết quả quá lớn"));
    if let Some(why) = problem {
        return Some(Figure { main: why.into(), note: sum.text, copy: None });
    }
    let shown = show(sum.value, DIGITS);
    let sign = if shown.rounded { '≈' } else { '=' };
    Some(Figure { main: format!("{sign} {}", shown.text), note: sum.text, copy: Some(shown.plain) })
}

/// Ngày tháng, khoảng năm như `2023-2024`: người dùng đang tìm file.
fn looks_like_a_name(text: &str) -> bool {
    let parts: Vec<&str> = text.split(['-', '/']).collect();
    if !parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let is_year = |p: &str| p.len() == 4 && (p.starts_with("19") || p.starts_with("20"));
    match parts[..] {
        [a, b] => is_year(a) && is_year(b) && text.contains('-'),
        [a, b, c] => (is_year(a) && c.len() <= 2 || is_year(c) && a.len() <= 2) && b.len() <= 2,
        _ => false,
    }
}

struct Value {
    value: f64,
    /// Viết lại phần đã hiểu.
    text: String,
    percent: bool,
}

struct Parser<'a> {
    rest: &'a str,
    /// Số phép tính và hàm đã gặp. Bằng 0 nghĩa là chỉ gõ một con số.
    steps: usize,
    depth: usize,
    problem: Option<&'static str>,
}

/// `None` ở mọi hàm nghĩa là không phải phép tính.
impl Parser<'_> {
    fn eat(&mut self, marks: &[char]) -> Option<char> {
        let rest = self.rest.trim_start();
        let c = rest.chars().next().filter(|c| marks.contains(c))?;
        self.rest = &rest[c.len_utf8()..];
        Some(c)
    }

    fn fail(&mut self, why: &'static str) {
        self.problem.get_or_insert(why);
    }

    fn sum(&mut self) -> Option<Value> {
        let mut left = self.product()?;
        while let Some(c) = self.eat(&['+', '-', '−', '–']) {
            self.steps += 1;
            let right = self.product()?;
            let (sign, name) = if c == '+' { (1.0, '+') } else { (-1.0, '−') };
            let (amount, of) = if right.percent {
                (left.value * right.value, format!(" của {}", show(left.value, DIGITS).text))
            } else {
                (right.value, String::new())
            };
            left = Value {
                value: left.value + sign * amount,
                text: format!("{} {name} {}{of}", left.text, right.text),
                percent: false,
            };
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Value> {
        let mut left = self.signed()?;
        while let Some(c) = self.eat(&['*', '×', '/', '÷']) {
            self.steps += 1;
            let right = self.signed()?;
            let (value, name) = if matches!(c, '*' | '×') {
                (left.value * right.value, '×')
            } else {
                if right.value == 0.0 {
                    self.fail("Không chia được cho 0");
                }
                (left.value / right.value, '÷')
            };
            left = Value { value, text: format!("{} {name} {}", left.text, right.text), percent: false };
        }
        Some(left)
    }

    /// Dấu đứng trước số. `-2^2` là `-(2^2)`.
    fn signed(&mut self) -> Option<Value> {
        match self.eat(&['-', '−', '+']) {
            None => self.power(),
            Some(c) => {
                let v = self.nested(Self::signed)?;
                Some(if c == '+' { v } else { Value { value: -v.value, text: format!("-{}", v.text), ..v } })
            }
        }
    }

    fn power(&mut self) -> Option<Value> {
        let base = self.percent()?;
        if self.eat(&['^']).is_none() {
            return Some(base);
        }
        self.steps += 1;
        let exponent = self.nested(Self::signed)?;
        let value = base.value.powf(exponent.value);
        if base.value == 0.0 && exponent.value < 0.0 {
            self.fail("Không chia được cho 0");
        } else if value.is_nan() {
            self.fail("Không tính được căn của số âm");
        }
        Some(Value { value, text: format!("{}^{}", base.text, exponent.text), percent: false })
    }

    fn percent(&mut self) -> Option<Value> {
        let mut v = self.atom()?;
        while self.eat(&['%']).is_some() {
            v = Value { value: v.value / 100.0, text: v.text + "%", percent: true };
        }
        Some(v)
    }

    fn nested(&mut self, f: fn(&mut Self) -> Option<Value>) -> Option<Value> {
        self.depth += 1;
        let v = if self.depth > DEPTH { None } else { f(self) };
        self.depth -= 1;
        v
    }

    /// Phần trong ngoặc, sau khi đã đọc dấu mở.
    fn group(&mut self) -> Option<Value> {
        let v = self.nested(Self::sum)?;
        self.eat(&[')'])?;
        Some(Value { text: format!("({})", v.text), ..v })
    }

    fn atom(&mut self) -> Option<Value> {
        if self.eat(&['(']).is_some() {
            return self.group();
        }
        let rest = self.rest.trim_start();
        let end = |is: fn(char) -> bool| rest.find(|c| !is(c)).unwrap_or(rest.len());
        let digits = end(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
        if digits > 0 {
            let number = &rest[..digits];
            // Mã số, số điện thoại, tháng 01...
            let bytes = number.as_bytes();
            if bytes[0] == b'0' && bytes.get(1).is_some_and(u8::is_ascii_digit) {
                return None;
            }
            self.rest = &rest[digits..];
            let value = parse(number)?;
            return Some(Value { value, text: show(value, DIGITS).text, percent: false });
        }
        let letters = if rest.starts_with('√') { '√'.len_utf8() } else { end(char::is_alphabetic) };
        let (word, after) = rest.split_at(letters);
        self.rest = after;
        let name = fold(word);
        if name == "pi" {
            return Some(Value { value: std::f64::consts::PI, text: "pi".into(), percent: false });
        }
        // Không có ngoặc thì chỉ nhận chữ "căn" có dấu: "can 2" có thể là tên file.
        let bare = word == "√" || matches!(word, "căn" | "Căn" | "CĂN");
        let inside = match self.eat(&['(']) {
            Some(_) => self.group()?,
            None if bare => self.nested(Self::percent)?,
            None => return None,
        };
        self.steps += 1;
        self.call(&name, inside)
    }

    fn call(&mut self, name: &str, x: Value) -> Option<Value> {
        let degrees = x.value.to_radians();
        // Sai số của số pi: sin(180°) phải đúng bằng 0.
        let clean = |v: f64| if v.abs() < 1e-15 { 0.0 } else { v };
        let (name, value) = match name {
            "√" | "can" | "sqrt" => {
                if x.value < 0.0 {
                    self.fail("Không tính được căn của số âm");
                }
                ("√", x.value.sqrt())
            }
            "abs" => ("abs", x.value.abs()),
            "sin" => ("sin", clean(degrees.sin())),
            "cos" => ("cos", clean(degrees.cos())),
            "tan" => {
                if clean(degrees.cos()) == 0.0 {
                    self.fail("Góc này không có tan");
                }
                ("tan", clean(degrees.tan()))
            }
            "log" | "ln" => {
                if x.value <= 0.0 {
                    self.fail("Chỉ tính được log của số dương");
                }
                if name == "log" { ("log", x.value.log10()) } else { ("ln", x.value.ln()) }
            }
            _ => return None,
        };
        let angle = matches!(name, "sin" | "cos" | "tan");
        let text = match x.text.strip_suffix(')') {
            Some(open) if angle => format!("{name}{open}°)"),
            _ => format!("{name}{}", x.text),
        };
        Some(Value { value, text, percent: false })
    }
}
