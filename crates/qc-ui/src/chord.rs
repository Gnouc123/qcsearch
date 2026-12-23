//! Quyết định với từng lần bấm phím cách khi đang nghe Win+Space.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Để Windows xử lý như thường.
    Pass,
    /// Giấu phím này khỏi Windows và các chương trình khác.
    Swallow,
    /// Giấu phím và mở hoặc ẩn cửa sổ.
    Fire,
}

#[derive(Default)]
pub struct Chord {
    /// Lần bấm đang giữ, và nó có bị giấu không.
    held: Option<bool>,
}

impl Chord {
    /// `down`: bấm hay nhả phím cách. `win`: chỉ có phím Win đang được giữ, không kèm Ctrl, Alt, Shift.
    /// Đã giấu lúc bấm thì phải giấu đến khi nhả, kể cả khi Win được nhả trước.
    pub fn space(&mut self, down: bool, win: bool) -> Verdict {
        let hidden = match (down, self.held) {
            (true, None) => {
                self.held = Some(win);
                return if win { Verdict::Fire } else { Verdict::Pass };
            }
            (true, Some(hidden)) => hidden,
            (false, _) => self.held.take() == Some(true),
        };
        if hidden { Verdict::Swallow } else { Verdict::Pass }
    }
}
