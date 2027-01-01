//! Chia chỗ trên thanh. Mọi số trả về đã nhân mức phóng.

use qc_look::scale;
use qc_look::shapes::Area;

/// Thanh thấp hơn mức này (ở 96 DPI) thì mọi thứ nhỏ lại, như taskbar cỡ nhỏ của Windows.
const SMALL: i32 = 36;

/// Cỡ của từng thứ ở 96 DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sizes {
    pub start: i32,
    pub task: i32,
    /// Nút co lại tới mức này khi có nhiều cửa sổ.
    pub task_least: i32,
    /// Cạnh hình của ứng dụng.
    pub icon: i32,
    pub tray: i32,
    /// Đồng hồ viết một dòng thay vì hai.
    pub one_line: bool,
}

impl Sizes {
    pub fn of(height: i32, dpi: u32) -> Self {
        if height < scale(SMALL, dpi) {
            Self { start: 44, task: 42, task_least: 28, icon: 20, tray: 26, one_line: true }
        } else {
            Self { start: 48, task: 48, task_least: 32, icon: 24, tray: 28, one_line: false }
        }
    }
}

/// Mấy ô của QCsearch tự lo, đứng trước đồng hồ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    Network,
    Volume,
    Battery,
}

/// Những gì nằm bên phải.
#[derive(Debug, Clone, Default)]
pub struct Right {
    /// Mũi tên mở ngăn biểu tượng ẩn.
    pub drawer: bool,
    /// Số biểu tượng của ứng dụng.
    pub icons: usize,
    pub status: Vec<Status>,
    /// Bề rộng của đồng hồ, đã nhân mức phóng.
    pub clock: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Task(usize),
    /// Các cửa sổ không đủ chỗ hiện nút.
    More,
    Drawer,
    Tray(usize),
    Status(Status),
    Clock,
    /// Dải hẹp ở mép phải: hiện màn hình nền.
    Desktop,
}

/// Bề rộng của dải đó ở 96 DPI.
const DESKTOP: i32 = 8;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub start: Area,
    /// Theo thứ tự từ trái sang phải.
    pub spots: Vec<(Spot, Area)>,
    /// Số nút cửa sổ có chỗ hiện.
    pub shown: usize,
}

impl Layout {
    pub fn new(width: i32, height: i32, dpi: u32, tasks: usize, right: &Right) -> Self {
        let px = |n| scale(n, dpi);
        let sizes = Sizes::of(height, dpi);
        let area = |left, right| Area::new(left, 0, right, height);
        let start = area(0, px(sizes.start));

        let mut end = width;
        let mut tail = Vec::new();
        let mut take = |spot, wide: i32| {
            tail.push((spot, area(end - wide, end)));
            end -= wide;
        };
        take(Spot::Desktop, px(DESKTOP));
        take(Spot::Clock, right.clock);
        for s in right.status.iter().rev() {
            take(Spot::Status(*s), px(sizes.tray));
        }
        for i in (0..right.icons).rev() {
            take(Spot::Tray(i), px(sizes.tray));
        }
        if right.drawer {
            take(Spot::Drawer, px(sizes.tray));
        }
        tail.reverse();

        let left = start.right + px(4);
        let room = (end - px(8) - left).max(0);
        let least = px(sizes.task_least);
        let fits = |count: usize| count as i32 * least <= room;
        let (shown, more) = if fits(tasks) {
            (tasks, false)
        } else {
            // Chừa một ô cho nút "còn nữa".
            ((room / least - 1).max(0) as usize, room >= least)
        };
        let cells = shown + usize::from(more);
        let wide = if cells == 0 { 0 } else { (room / cells as i32).min(px(sizes.task)) };
        let cell = |i: usize| area(left + i as i32 * wide, left + (i as i32 + 1) * wide);
        let mut spots: Vec<_> = (0..shown).map(|i| (Spot::Task(i), cell(i))).collect();
        if more {
            spots.push((Spot::More, cell(shown)));
        }
        spots.extend(tail);
        Self { start, spots, shown }
    }

    pub fn at(&self, x: i32, y: i32) -> Option<Spot> {
        self.spots.iter().find(|(_, a)| a.contains(x, y)).map(|(s, _)| *s)
    }

    pub fn area(&self, spot: Spot) -> Option<Area> {
        self.spots.iter().find(|(s, _)| *s == spot).map(|(_, a)| *a)
    }

    /// Thả một biểu tượng ở đây thì nó đứng thứ mấy trong các biểu tượng đang hiện. `None`: không phải chỗ của chúng.
    pub fn tray_place(&self, x: i32) -> Option<usize> {
        let icons: Vec<&Area> = self.spots.iter().filter(|(s, _)| matches!(s, Spot::Tray(_))).map(|(_, a)| a).collect();
        let first = self.spots.iter().find(|(s, _)| matches!(s, Spot::Tray(_) | Spot::Status(_) | Spot::Clock))?.1;
        let last = icons.last().map_or(first.right, |a| a.right);
        // Rộng tay hai bên một chút cho dễ thả.
        let slack = first.height() / 2;
        (first.left - slack / 2..last + slack)
            .contains(&x)
            .then(|| icons.iter().filter(|a| (a.left + a.right) / 2 < x).count())
    }
}
