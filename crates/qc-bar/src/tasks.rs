//! Danh sách nút cửa sổ: giữ thứ tự, gộp theo ứng dụng, và một cú bấm thì làm gì.

/// Handle của cửa sổ, chỉ để so sánh.
pub type Window = usize;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    window: Window,
    /// Các cửa sổ cùng mã này gộp chung một nút.
    app: String,
    flashing: bool,
}

#[derive(Debug, Default)]
pub struct Tasks {
    list: Vec<Entry>,
    active: Window,
    /// Mã của các ứng dụng đã ghim, theo thứ tự. Nút của chúng đứng đầu và luôn có mặt.
    pub pins: Vec<String>,
}

/// Một nút trên thanh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub app: String,
    /// Theo thứ tự mở. Trống nếu là ứng dụng ghim chưa mở.
    pub windows: Vec<Window>,
    pub active: bool,
    /// Ứng dụng đang gọi người dùng.
    pub flashing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// Mở ứng dụng ghim.
    Open,
    Show(Window),
    Minimize(Window),
    /// Hỏi người dùng muốn cửa sổ nào.
    Choose(Vec<Window>),
}

impl Tasks {
    /// Nhận danh sách cửa sổ mới nhất. Cửa sổ còn đó giữ nguyên chỗ, cửa sổ mới đứng sau cùng.
    /// `app_of` chỉ được hỏi cho cửa sổ mới. Trả về các cửa sổ mới, và có gì đổi hay không.
    pub fn sync(&mut self, now: &[Window], mut app_of: impl FnMut(Window) -> String) -> (Vec<Window>, bool) {
        let before = self.list.len();
        self.list.retain(|e| now.contains(&e.window));
        let gone = self.list.len() != before;
        let mut new = Vec::new();
        for w in now {
            if self.list.iter().all(|e| e.window != *w) {
                self.list.push(Entry { window: *w, app: app_of(*w), flashing: false });
                new.push(*w);
            }
        }
        let changed = gone || !new.is_empty();
        (new, changed)
    }

    pub fn contains(&self, window: Window) -> bool {
        self.list.iter().any(|e| e.window == window)
    }

    pub fn windows(&self) -> impl Iterator<Item = Window> {
        self.list.iter().map(|e| e.window)
    }

    /// Cửa sổ đang dùng; 0 nếu không phải cửa sổ nào có nút. Trả về đúng nếu có đổi.
    pub fn activate(&mut self, window: Window) -> bool {
        let window = if self.contains(window) { window } else { 0 };
        let mut changed = self.active != window;
        self.active = window;
        // Đã xem thì thôi nhấp nháy.
        for e in self.list.iter_mut().filter(|e| e.window == window && e.flashing) {
            e.flashing = false;
            changed = true;
        }
        changed
    }

    pub fn flash(&mut self, window: Window) -> bool {
        let active = self.active;
        match self.list.iter_mut().find(|e| e.window == window && window != active && !e.flashing) {
            Some(e) => {
                e.flashing = true;
                true
            }
            None => false,
        }
    }

    pub fn groups(&self) -> Vec<Group> {
        let empty = |app: &String| Group { app: app.clone(), windows: Vec::new(), active: false, flashing: false };
        let mut out: Vec<Group> = self.pins.iter().map(empty).collect();
        for e in &self.list {
            let at = out.iter().position(|g| g.app == e.app).unwrap_or_else(|| {
                out.push(empty(&e.app));
                out.len() - 1
            });
            out[at].windows.push(e.window);
            out[at].active |= e.window == self.active;
            out[at].flashing |= e.flashing;
        }
        out
    }

    /// Bấm chuột trái vào nút. `minimized` cho biết cửa sổ có đang thu nhỏ không.
    pub fn click(&self, group: &Group, minimized: impl Fn(Window) -> bool) -> Act {
        match group.windows[..] {
            [] => Act::Open,
            [one] if one == self.active && !minimized(one) => Act::Minimize(one),
            [one] => Act::Show(one),
            _ => Act::Choose(group.windows.clone()),
        }
    }
}
