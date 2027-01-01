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

/// Ký hiệu của các nút nguồn, tự vẽ nên máy nào cũng như nhau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Moon,
    /// Mũi tên vòng.
    Turn,
    /// Vòng hở và vạch đứng.
    Power,
}

impl Mark {
    /// Khoảng cách đến mép nét vẽ dày `pen`, trong ô 20 x 20 có gốc ở giữa.
    fn distance(self, x: f32, y: f32, pen: f32) -> f32 {
        /// Bán kính vòng của mũi tên và nút nguồn.
        const RING: f32 = 6.6;
        /// Hai đầu hở của mũi tên vòng, tính bằng độ từ 12 giờ; bề dài và nửa bề ngang đầu mũi tên.
        const HEAD: f32 = 18.0;
        const TAIL: f32 = 82.0;
        const LONG: f32 = 4.8;
        const WIDE: f32 = 3.4;
        let ring = (x.hypot(y) - RING).abs();
        let stroke = |d: f32| d - pen / 2.0;
        match self {
            Self::Moon => {
                // Hình tròn bị một hình tròn khác khoét góc trên bên phải.
                let (whole, bite) = ((x + 0.4).hypot(y - 0.4) - 7.4, (x - 3.6).hypot(y + 3.6) - 6.2);
                stroke((whole.max(-bite) + pen / 2.0).abs())
            }
            Self::Turn => {
                // Vòng hở từ gần 1 giờ đến gần 3 giờ; đầu mũi tên đặc nối vào đầu trên, chỉ theo chiều kim đồng hồ.
                let hour = x.atan2(-y).to_degrees().rem_euclid(360.0);
                let at = |degrees: f32| {
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    (RING * sin, -RING * cos)
                };
                let (from, to) = (at(TAIL), at(HEAD));
                let open = (HEAD..TAIL).contains(&hour);
                let arc = if open { (x - from.0).hypot(y - from.1).min((x - to.0).hypot(y - to.1)) } else { ring };
                // `along` theo hướng mũi tên, `across` ngang ra hai bên.
                let (sin, cos) = HEAD.to_radians().sin_cos();
                let (dx, dy) = (x - to.0, y - to.1);
                let (along, across) = (dx * cos + dy * sin, (dy * cos - dx * sin).abs());
                let slope = LONG.hypot(WIDE);
                let head = (-along).max((along * WIDE + (across - WIDE) * LONG) / slope);
                stroke(arc).min(head)
            }
            Self::Power => {
                let hour = x.atan2(-y).to_degrees().abs();
                // Hai đầu hở cách vạch đứng 40 độ mỗi bên.
                let (side, up) = (RING * 0.643, RING * 0.766);
                let arc = if hour < 40.0 { (x.abs() - side).hypot(y + up) } else { ring };
                stroke(arc.min(segment(x, y, (0.0, -7.6), (0.0, -0.8))))
            }
        }
    }
}

/// Khoảng cách từ điểm đến đoạn thẳng `a`, `b`.
fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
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

impl Picture {
    /// Vẽ ký hiệu vào giữa `area`, trong ô vuông cạnh `side` điểm ảnh. `pen` tính theo ô 20 x 20.
    pub fn mark(&mut self, mark: Mark, area: Area, side: i32, pen: f32, color: u32) {
        let unit = side as f32 / 20.0;
        let middle = |from: i32, to: i32| (from + to) as f32 / 2.0;
        let (cx, cy) = (middle(area.left, area.right), middle(area.top, area.bottom));
        for y in area.top.max(0)..area.bottom.min(self.height as i32) {
            for x in area.left.max(0)..area.right.min(self.width as i32) {
                let at = |n: i32, c: f32| (n as f32 + 0.5 - c) / unit;
                let part = covered(mark.distance(at(x, cx), at(y, cy), pen) * unit);
                let p = &mut self.pixels[y as usize * self.width + x as usize];
                *p = mix(*p, color, part);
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
