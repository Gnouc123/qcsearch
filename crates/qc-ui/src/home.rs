//! Bảng ghim của menu Start: xếp lưới, đi bằng mũi tên. Không phụ thuộc Windows. Số đo ở 96 DPI.

use crate::shapes::Area;

pub const COLUMNS: usize = 7;
/// Chiều cao một dòng của danh sách, chung cho bảng ghim và danh sách kết quả.
pub const ROW: i32 = 48;
const WIDTH: i32 = 680;
const MARGIN: i32 = 12;
const TILE: i32 = 72;
/// Tên nhóm, và dòng "Mở gần đây".
const TITLE: i32 = 26;

pub fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

/// Chỗ của từng thứ, tính từ đầu bảng, chưa trừ phần đã cuộn.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// Tên từng nhóm. Chưa có nhóm nào thì là chỗ cho dòng chỉ cách ghim.
    pub titles: Vec<Area>,
    pub tiles: Vec<Area>,
    pub recent_title: Option<Area>,
    pub recents: Vec<Area>,
    pub height: i32,
}

/// `groups` là số mục của từng nhóm.
pub fn layout(groups: &[usize], recents: usize) -> Layout {
    let mut out = Layout::default();
    let mut y = 0;
    let line = |y: &mut i32, height| {
        let area = Area { left: 0, top: *y, right: WIDTH, bottom: *y + height };
        *y += height;
        area
    };
    for count in groups.iter().copied().chain(groups.is_empty().then_some(0)) {
        out.titles.push(line(&mut y, TITLE));
        for i in 0..count {
            let column = (i % COLUMNS) as i32;
            let edge = |c: i32| MARGIN + c * (WIDTH - 2 * MARGIN) / COLUMNS as i32;
            let top = y + (i / COLUMNS) as i32 * TILE;
            out.tiles.push(Area { left: edge(column), top, right: edge(column + 1), bottom: top + TILE });
        }
        y += count.div_ceil(COLUMNS) as i32 * TILE;
    }
    if recents > 0 {
        out.recent_title = Some(line(&mut y, TITLE));
        out.recents = (0..recents).map(|_| line(&mut y, ROW)).collect();
    }
    out.height = y;
    out
}

/// Số dòng mở gần đây còn đủ chỗ dưới lưới.
pub fn recent_room(groups: &[usize], room: i32) -> usize {
    ((room - layout(groups, 0).height - TITLE) / ROW).max(0) as usize
}

/// Phần đã cuộn, sửa vừa đủ để thấy trọn `area`.
pub fn follow(offset: i32, area: Area, room: i32) -> i32 {
    offset.min(area.top).max(area.bottom - room)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

/// Mục đang chọn trên bảng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Tile(usize),
    Recent(usize),
}

/// Mục kế tiếp theo hướng mũi tên; `None` nếu không còn gì ở hướng đó.
pub fn go(groups: &[usize], recents: usize, from: Place, arrow: Arrow) -> Option<Place> {
    let total: usize = groups.iter().sum();
    let i = match from {
        Place::Tile(i) => i,
        Place::Recent(i) => {
            return match arrow {
                Arrow::Down => (i + 1 < recents).then_some(Place::Recent(i + 1)),
                Arrow::Up if i > 0 => Some(Place::Recent(i - 1)),
                // Lên hàng cuối của lưới, ô đầu tiên.
                Arrow::Up => rows(groups).last().map(|r| Place::Tile(r.0)),
                Arrow::Left | Arrow::Right => None,
            };
        }
    };
    let rows = rows(groups);
    let row = rows.iter().position(|(first, len)| (*first..first + len).contains(&i))?;
    // Hàng ngắn hơn thì dừng ở ô cuối của nó.
    let beside = |r: &(usize, usize)| Place::Tile(r.0 + (i - rows[row].0).min(r.1 - 1));
    match arrow {
        Arrow::Left => i.checked_sub(1).map(Place::Tile),
        Arrow::Right => (i + 1 < total).then_some(Place::Tile(i + 1)),
        Arrow::Up => row.checked_sub(1).map(|r| beside(&rows[r])),
        Arrow::Down => rows.get(row + 1).map(beside).or((recents > 0).then_some(Place::Recent(0))),
    }
}

/// Ô đầu tiên và số ô của từng hàng, qua mọi nhóm.
fn rows(groups: &[usize]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut first = 0;
    for count in groups {
        for at in (0..*count).step_by(COLUMNS) {
            out.push((first + at, COLUMNS.min(count - at)));
        }
        first += count;
    }
    out
}
