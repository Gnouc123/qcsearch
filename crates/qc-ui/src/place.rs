//! Đặt ô đè lên nút Start và đặt menu sát taskbar. Không phụ thuộc Windows.

use crate::shapes::Area;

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

/// Góc trên bên trái của cửa sổ tìm: giữa màn hình, cách mép trên một phần tư. `tallest` là chiều cao khi đầy dòng.
pub fn search_corner(work: &Area, width: i32, tallest: i32) -> (i32, i32) {
    let x = work.left + (work.width() - width) / 2;
    let y = (work.top + work.height() / 4).min(work.bottom - tallest).max(work.top);
    (x, y)
}
