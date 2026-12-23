//! Địa chỉ tìm trên web và gợi ý (SPEC mục 10.6).
//!
//! Các địa chỉ gợi ý không phải API chính thức nên có thể ngừng hoạt động. Khi đó chỉ mất gợi ý; muốn thay thì
//! sửa trong file này.

use std::fmt::Write;

/// Công cụ tìm web.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    Google = 0,
    Bing = 1,
    DuckDuckGo = 2,
}

impl Engine {
    pub const ALL: [Self; 3] = [Self::Google, Self::Bing, Self::DuckDuckGo];

    pub fn from_u32(n: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|e| *e as u32 == n)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::DuckDuckGo => "DuckDuckGo",
        }
    }

    pub fn search_url(self, text: &str) -> String {
        let start = match self {
            Self::Google => "https://www.google.com/search?q=",
            Self::Bing => "https://www.bing.com/search?q=",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
        };
        format!("{start}{}", encode(text))
    }

    /// Máy chủ và đường dẫn để lấy gợi ý.
    #[cfg(windows)]
    fn suggestions(self, text: &str) -> (&'static str, String) {
        let text = encode(text);
        match self {
            Self::Google => (
                "suggestqueries.google.com",
                format!("/complete/search?client=firefox&hl=vi&ie=utf-8&oe=utf-8&q={text}"),
            ),
            Self::Bing => ("api.bing.com", format!("/osjson.aspx?query={text}")),
            Self::DuckDuckGo => ("duckduckgo.com", format!("/ac/?type=list&q={text}")),
        }
    }
}

/// Hỏi gợi ý, chờ tối đa khoảng 1,5 giây. Không có mạng thì trả về rỗng.
#[cfg(windows)]
pub fn suggest(engine: Engine, text: &str) -> Vec<String> {
    let (host, path) = engine.suggestions(text);
    crate::http::get(host, &path).map_or_else(|_| Vec::new(), |body| read_suggestions(&body))
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b.into());
        } else {
            _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Đọc câu trả lời dạng `["chữ đã hỏi", ["gợi ý", ...], ...]`. Sai dạng thì coi như không có gợi ý.
pub fn read_suggestions(body: &[u8]) -> Vec<String> {
    let read = || {
        let mut json = Json(std::str::from_utf8(body).ok()?);
        json.expect('[')?;
        json.string()?;
        json.expect(',')?;
        json.expect('[')?;
        let mut list = Vec::new();
        if json.expect(']').is_some() {
            return Some(list);
        }
        loop {
            list.push(json.string()?);
            if json.expect(',').is_none() {
                json.expect(']')?;
                return Some(list);
            }
        }
    };
    read().unwrap_or_default()
}

struct Json<'a>(&'a str);

impl Json<'_> {
    fn expect(&mut self, c: char) -> Option<()> {
        self.0 = self.0.trim_start().strip_prefix(c)?;
        Some(())
    }

    fn string(&mut self) -> Option<String> {
        self.expect('"')?;
        // Gom theo UTF-16 vì `\u` có thể là nửa ký tự.
        let mut units: Vec<u16> = Vec::new();
        let mut chars = self.0.chars();
        loop {
            let c = match chars.next()? {
                '"' => break,
                '\\' => match chars.next()? {
                    'u' => {
                        let digits = chars.as_str().get(..4)?;
                        units.push(u16::from_str_radix(digits, 16).ok()?);
                        chars = chars.as_str()[4..].chars();
                        continue;
                    }
                    'n' | 'r' | 't' | 'b' | 'f' => ' ',
                    c @ ('"' | '\\' | '/') => c,
                    _ => return None,
                },
                c => c,
            };
            units.extend(c.encode_utf16(&mut [0; 2]).iter());
        }
        self.0 = chars.as_str();
        String::from_utf16(&units).ok()
    }
}
