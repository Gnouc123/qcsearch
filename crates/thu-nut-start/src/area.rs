//! Tính khung: khi nào đặt ô đè, thế nào là toàn màn hình, menu thử nằm ở đâu.

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    pub fn covers(&self, other: &Self) -> bool {
        self.left <= other.left && self.top <= other.top && self.right >= other.right && self.bottom >= other.bottom
    }

    fn size(&self) -> i64 {
        if self.is_empty() { 0 } else { i64::from(self.width()) * i64::from(self.height()) }
    }

    fn common(&self, other: &Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

/// Taskbar tự ẩn chỉ chừa một vạch ở mép màn hình. Đè lên vạch đó thì taskbar không hiện ra được nữa,
/// nên chỉ đặt ô khi thấy ít nhất nửa nút.
pub fn is_reachable(button: &Area, monitor: &Area) -> bool {
    !button.is_empty() && button.common(monitor).size() * 2 >= button.size()
}

/// Cửa sổ này có đang chiếm cả màn hình không. Khi taskbar tự ẩn, cửa sổ phóng to bình thường cũng che hết
/// màn hình, nên phải loại nó ra. Các lớp dưới đây là của chính Windows: hình nền, menu Start, Alt+Tab.
pub fn is_full_screen(window: &Area, monitor: &Area, maximized_with_title: bool, class: &str) -> bool {
    const SHELL: [&str; 7] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
        "MultitaskingViewFrame",
        "ForegroundStaging",
    ];
    window.covers(monitor) && !maximized_with_title && !SHELL.contains(&class)
}

/// Góc trên bên trái của menu: sát taskbar, thẳng hàng với nút, không ra ngoài màn hình.
pub fn menu_corner(button: &Area, taskbar: &Area, monitor: &Area, width: i32, height: i32) -> (i32, i32) {
    let (x, y) = if taskbar.width() >= taskbar.height() {
        let at_top = taskbar.top - monitor.top < monitor.bottom - taskbar.bottom;
        (button.left, if at_top { taskbar.bottom } else { taskbar.top - height })
    } else {
        let at_left = taskbar.left - monitor.left < monitor.right - taskbar.right;
        (if at_left { taskbar.right } else { taskbar.left - width }, button.top)
    };
    // Màn hình nhỏ hơn menu thì ưu tiên thấy góc trên bên trái.
    (x.min(monitor.right - width).max(monitor.left), y.min(monitor.bottom - height).max(monitor.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Area = Area { left: 0, top: 0, right: 1366, bottom: 768 };

    #[test]
    fn hidden_taskbar_is_left_alone() {
        assert!(is_reachable(&Area::new(0, 728, 48, 768), &SCREEN));
        assert!(!is_reachable(&Area::new(0, 766, 48, 806), &SCREEN), "tự ẩn, còn 2 điểm ảnh");
        assert!(is_reachable(&Area::new(0, 748, 48, 788), &SCREEN), "đang trượt ra, thấy đúng nửa");
        assert!(!is_reachable(&Area::new(5, 5, 5, 40), &SCREEN), "khung rỗng");
        assert!(!is_reachable(&Area::new(2000, 728, 2048, 768), &SCREEN), "ngoài màn hình");
    }

    #[test]
    fn full_screen_is_told_from_maximized() {
        assert!(is_full_screen(&SCREEN, &SCREEN, false, "Chrome_WidgetWin_1"));
        assert!(!is_full_screen(&Area::new(-8, -8, 1374, 776), &SCREEN, true, "Chrome_WidgetWin_1"), "taskbar tự ẩn");
        assert!(!is_full_screen(&Area::new(0, 0, 1366, 728), &SCREEN, false, "Notepad"));
        assert!(!is_full_screen(&SCREEN, &SCREEN, false, "WorkerW"), "hình nền");
        let second = Area::new(1366, 0, 3286, 1080);
        assert!(!is_full_screen(&SCREEN, &second, false, "Game"), "game ở màn hình kia");
    }

    #[test]
    fn the_menu_sits_next_to_the_taskbar_on_every_edge() {
        let at = |button, taskbar| menu_corner(&button, &taskbar, &SCREEN, 300, 200);
        assert_eq!(at(Area::new(0, 728, 48, 768), Area::new(0, 728, 1366, 768)), (0, 528), "dưới");
        assert_eq!(at(Area::new(0, 0, 48, 40), Area::new(0, 0, 1366, 40)), (0, 40), "trên");
        assert_eq!(at(Area::new(0, 0, 62, 40), Area::new(0, 0, 62, 768)), (62, 0), "trái");
        assert_eq!(at(Area::new(1304, 0, 1366, 40), Area::new(1304, 0, 1366, 768)), (1004, 0), "phải");
    }

    #[test]
    fn the_menu_stays_on_its_monitor() {
        let left = Area::new(-1920, 0, 0, 1080);
        let bar = Area::new(-1920, 1040, 0, 1080);
        assert_eq!(menu_corner(&Area::new(-1920, 1040, -1872, 1080), &bar, &left, 300, 200), (-1920, 840));
        assert_eq!(menu_corner(&Area::new(-48, 1040, 0, 1080), &bar, &left, 300, 200), (-300, 840), "nút ở mép phải");
        assert_eq!(menu_corner(&Area::new(-48, 1040, 0, 1080), &bar, &left, 5000, 5000), (-1920, 0));
    }
}
