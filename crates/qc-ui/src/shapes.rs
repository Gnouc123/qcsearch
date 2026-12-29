//! Góc bo và các ô tô màu, tính trên mảng điểm ảnh `0x00RRGGBB`. Không phụ thuộc Windows.

/// Trộn `over` lên `under`; `alpha` từ 0 đến 255.
pub fn mix(under: u32, over: u32, alpha: u32) -> u32 {
    let part = |shift: u32| {
        let (u, o) = (under >> shift & 0xFF, over >> shift & 0xFF);
        ((u * (255 - alpha) + o * alpha + 127) / 255) << shift
    };
    part(16) | part(8) | part(0)
}

/// Ảnh có `width` điểm mỗi hàng.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// Vùng chữ nhật, tính `left`, `top`, không tính `right`, `bottom`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Picture {
    pub fn new(width: usize, height: usize, color: u32) -> Self {
        Self { width, height, pixels: vec![color; width * height] }
    }

    /// Viền một điểm ảnh theo mép bo góc. Phần ngoài góc bo giữ màu viền: cửa sổ được cắt sát mép đó.
    pub fn outline(&mut self, radius: i32, color: u32, alpha: u32) {
        let (w, h) = (self.width as i32, self.height as i32);
        let whole = Area { left: 0, top: 0, right: w, bottom: h };
        for y in 0..h {
            let near = y < radius || y >= h - radius;
            let mut x = 0;
            while x < w {
                let edge = covered(-distance(whole, radius, x, y) - 1.0);
                let p = &mut self.pixels[(y * w + x) as usize];
                *p = mix(*p, color, alpha * edge / 255);
                // Giữa hai mép trái phải thì không có gì để vẽ.
                x += if near || x > 0 { 1 } else { (w - 1).max(1) };
            }
        }
    }

    /// Phủ `color` lên một ô bo góc.
    pub fn cover(&mut self, area: Area, radius: i32, color: u32, alpha: u32) {
        let (w, h) = (self.width as i32, self.height as i32);
        for y in area.top.max(0)..area.bottom.min(h) {
            let straight = y >= area.top + radius && y < area.bottom - radius;
            for x in area.left.max(0)..area.right.min(w) {
                let full = straight || (x >= area.left + radius && x < area.right - radius);
                let part = if full { 255 } else { covered(distance(area, radius, x, y)) };
                let p = &mut self.pixels[(y * w + x) as usize];
                *p = mix(*p, color, alpha * part / 255);
            }
        }
    }
}

/// Khoảng cách từ tâm điểm ảnh đến mép ô bo góc; âm là ở trong.
fn distance(area: Area, radius: i32, x: i32, y: i32) -> f32 {
    let r = radius as f32;
    let far = |at: i32, from: i32, to: i32| {
        let half = (to - from) as f32 / 2.0;
        (at as f32 + 0.5 - from as f32 - half).abs() - (half - r)
    };
    let (dx, dy) = (far(x, area.left, area.right), far(y, area.top, area.bottom));
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
}

/// Phần điểm ảnh nằm trong mép, từ 0 đến 255.
fn covered(distance: f32) -> u32 {
    ((0.5 - distance).clamp(0.0, 1.0) * 255.0).round() as u32
}
