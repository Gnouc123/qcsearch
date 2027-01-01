//! Dính cửa sổ vào mép màn hình. Chỉ là phép tính, không gọi Windows.

use qc_look::shapes::Area;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Whole,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Place {
    pub const ALL: [Self; 7] =
        [Self::Whole, Self::Left, Self::Right, Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    /// Khung trong vùng làm việc `w`.
    pub fn area(self, w: &Area) -> Area {
        let (x, y) = ((w.left + w.right) / 2, (w.top + w.bottom) / 2);
        let (left, right) = match self {
            Self::Whole => (w.left, w.right),
            Self::Left | Self::TopLeft | Self::BottomLeft => (w.left, x),
            Self::Right | Self::TopRight | Self::BottomRight => (x, w.right),
        };
        let (top, bottom) = match self {
            Self::TopLeft | Self::TopRight => (w.top, y),
            Self::BottomLeft | Self::BottomRight => (y, w.bottom),
            _ => (w.top, w.bottom),
        };
        Area::new(left, top, right, bottom)
    }

    /// Cửa sổ có khung `a` đang dính ở đâu. Cho lệch vài điểm vì có cửa sổ không nhận đúng cỡ được giao.
    pub fn of(a: &Area, work: &Area) -> Option<Self> {
        const NEAR: i32 = 4;
        let near = |x: i32, y: i32| (x - y).abs() <= NEAR;
        Self::ALL.into_iter().find(|p| {
            let b = p.area(work);
            near(a.left, b.left) && near(a.top, b.top) && near(a.right, b.right) && near(a.bottom, b.bottom)
        })
    }

    /// Thả chuột ở `(x, y)` sau khi kéo cửa sổ. Mép trên là phóng to, góc là một phần tư.
    pub fn dropped((x, y): (i32, i32), screen: &Area) -> Option<Self> {
        const EDGE: i32 = 2;
        let (left, right) = (x <= screen.left + EDGE, x >= screen.right - 1 - EDGE);
        let corner = screen.height() / 8;
        let (top, bottom) = (y < screen.top + corner, y >= screen.bottom - corner);
        match (left, right) {
            (true, _) if top => Some(Self::TopLeft),
            (true, _) if bottom => Some(Self::BottomLeft),
            (true, _) => Some(Self::Left),
            (_, true) if top => Some(Self::TopRight),
            (_, true) if bottom => Some(Self::BottomRight),
            (_, true) => Some(Self::Right),
            _ => (y <= screen.top + EDGE).then_some(Self::Whole),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrow {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    To(Place),
    /// Về cỡ cũ.
    Free,
    Minimize,
}

/// Win và mũi tên, như Windows 10. `now` là chỗ đang dính; `None` là cửa sổ thường.
pub fn step(now: Option<Place>, arrow: Arrow) -> Step {
    use Arrow::{Down, Left, Right, Up};
    use Place::{BottomLeft, BottomRight, TopLeft, TopRight, Whole};
    match (now, arrow) {
        (Some(Place::Right), Left) | (Some(Place::Left), Right) => Step::Free,
        (Some(TopRight), Left) | (Some(Place::Left), Up) => Step::To(TopLeft),
        (Some(BottomRight), Left) | (Some(Place::Left), Down) => Step::To(BottomLeft),
        (Some(TopLeft), Right) | (Some(Place::Right), Up) => Step::To(TopRight),
        (Some(BottomLeft), Right) | (Some(Place::Right), Down) => Step::To(BottomRight),
        (Some(BottomLeft), Up) | (Some(TopLeft), Down) => Step::To(Place::Left),
        (Some(BottomRight), Up) | (Some(TopRight), Down) => Step::To(Place::Right),
        (_, Left) => Step::To(Place::Left),
        (_, Right) => Step::To(Place::Right),
        (_, Up) => Step::To(Whole),
        (Some(Whole), Down) => Step::Free,
        (_, Down) => Step::Minimize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Area = Area { left: 0, top: 0, right: 1920, bottom: 1033 };
    const SCREEN: Area = Area { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn every_place_is_recognised_and_halves_meet() {
        for p in Place::ALL {
            assert_eq!(Place::of(&p.area(&WORK), &WORK), Some(p));
        }
        assert_eq!(Place::Left.area(&WORK).right, Place::Right.area(&WORK).left);
        assert_eq!(Place::TopLeft.area(&WORK).bottom, Place::BottomLeft.area(&WORK).top);
        assert_eq!(Place::of(&Area::new(100, 100, 700, 500), &WORK), None);
    }

    #[test]
    fn dropping_at_an_edge() {
        let at = |x, y| Place::dropped((x, y), &SCREEN);
        assert_eq!(at(0, 500), Some(Place::Left));
        assert_eq!(at(1919, 500), Some(Place::Right));
        assert_eq!(at(0, 10), Some(Place::TopLeft));
        assert_eq!(at(1919, 1079), Some(Place::BottomRight));
        assert_eq!(at(900, 0), Some(Place::Whole));
        assert_eq!(at(900, 500), None);
        // Mép dưới là thanh tác vụ.
        assert_eq!(at(900, 1079), None);
    }

    #[test]
    fn arrows_follow_windows_10() {
        assert_eq!(step(None, Arrow::Left), Step::To(Place::Left));
        assert_eq!(step(Some(Place::Left), Arrow::Right), Step::Free);
        assert_eq!(step(Some(Place::Left), Arrow::Up), Step::To(Place::TopLeft));
        assert_eq!(step(Some(Place::Whole), Arrow::Down), Step::Free);
        assert_eq!(step(None, Arrow::Down), Step::Minimize);
    }
}
