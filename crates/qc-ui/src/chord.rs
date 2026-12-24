//! Quyết định với từng phím khi đang nghe Win+Space, Win+S và phím Win bấm riêng.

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
    /// `down`: bấm hay nhả phím đi cùng Win. `win`: chỉ có phím Win đang được giữ, không kèm Ctrl, Alt, Shift.
    /// Đã giấu lúc bấm thì phải giấu đến khi nhả, kể cả khi Win được nhả trước.
    pub fn key(&mut self, down: bool, win: bool) -> Verdict {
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

/// Nhận ra lần bấm rồi nhả phím Win mà ở giữa không có phím nào khác.
#[derive(Default)]
pub struct Alone {
    /// Phím Win đang giữ, và đến giờ nó vẫn được bấm một mình.
    held: Option<(u32, bool)>,
}

impl Alone {
    /// `key`: phím Win trái hay phải. `clean`: không có phím nào khác đang giữ sẵn.
    /// `fresh`: Windows thấy phím này vừa được bấm xuống, không phải đang lặp vì giữ lâu.
    pub fn press(&mut self, key: u32, fresh: bool, clean: bool) {
        match &mut self.held {
            // Sau Win+L, lần nhả phím nằm ở màn hình khóa nên không tới đây: phải tính lại từ đầu.
            Some((held, _)) if *held == key && !fresh => {}
            Some((held, alone)) if *held != key => *alone = false,
            _ => self.held = Some((key, clean)),
        }
    }

    /// Có phím khác được bấm.
    pub fn disturb(&mut self) {
        if let Some((_, alone)) = &mut self.held {
            *alone = false;
        }
    }

    /// Nhả phím Win. Đúng khi nó vừa được bấm riêng.
    pub fn release(&mut self, key: u32) -> bool {
        self.held.take_if(|(held, _)| *held == key).is_some_and(|(_, alone)| alone)
    }
}
