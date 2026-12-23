//! Nền mờ và góc bo, tính trên mảng điểm ảnh `0x00RRGGBB`. Không phụ thuộc Windows.
//!
//! Nền là ảnh chụp phần màn hình nằm dưới cửa sổ, được làm mờ một lần lúc cửa sổ hiện. Cách này cho kết quả
//! giống nhau trên Windows 10 và 11, xem `docs/DECISIONS.md`.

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

/// Lớp màu phủ lên nền mờ.
#[derive(Debug, Clone, Copy)]
pub struct Tint {
    pub color: u32,
    /// Độ đậm, từ 0 đến 255.
    pub alpha: u32,
    /// Độ sáng thêm ở mép trên, nhạt dần xuống đến hết [`Self::fade`] hàng.
    pub sheen: u32,
    pub fade: usize,
}

/// Vùng chữ nhật, tính `left`, `top`, không tính `right`, `bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    /// Bản làm mờ, phủ thêm `tint`. `radius` là khoảng loang, tính bằng điểm ảnh.
    pub fn blurred(&self, radius: usize, tint: Tint) -> Self {
        if self.pixels.is_empty() {
            return self.clone();
        }
        // Làm mờ trên bản thu nhỏ rồi phóng lại: mắt không phân biệt được mà nhanh hơn nhiều lần.
        let step = (radius / 6).max(1);
        let mut small = self.shrunk(step);
        for _ in 0..3 {
            small.smear_rows((radius / step / 2).max(1));
            small.smear_columns((radius / step / 2).max(1));
        }
        // Làm mờ khiến màu xỉn đi; tăng lại cho tươi.
        small.pixels.iter_mut().for_each(|p| *p = vivid(*p));
        small.stretched(self.width, self.height, step, tint)
    }

    fn shrunk(&self, step: usize) -> Small {
        let (width, height) = (self.width.div_ceil(step), self.height.div_ceil(step));
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let rows = y * step..((y + 1) * step).min(self.height);
            for x in 0..width {
                let columns = x * step..((x + 1) * step).min(self.width);
                let (mut sum, mut n) = ([0u32; 3], 0);
                for row in rows.clone() {
                    for p in &self.pixels[row * self.width..][columns.clone()] {
                        sum = add(sum, channels(*p));
                        n += 1;
                    }
                }
                pixels.push(sum.map(|c| c / n));
            }
        }
        Small { width, height, pixels }
    }

    /// Bo góc và viền một điểm ảnh: màu, độ đậm ở mép trên và ở mép dưới. Phần ngoài góc bo lấy từ `behind`, nên mép cong không bị răng cưa.
    pub fn round(&mut self, radius: i32, line: (u32, u32, u32), behind: Option<&Picture>) {
        let (w, h) = (self.width as i32, self.height as i32);
        let whole = Area { left: 0, top: 0, right: w, bottom: h };
        let behind = behind.filter(|b| b.width == self.width && b.height >= self.height);
        for y in 0..h {
            let near = y < radius || y >= h - radius;
            let line_alpha = (line.1 * (h - y) as u32 + line.2 * y as u32) / h as u32;
            let mut x = 0;
            while x < w {
                let at = (y * w + x) as usize;
                let away = distance(whole, radius, x, y);
                let edge = covered((away + 0.5).abs() - 0.5);
                let inside = mix(self.pixels[at], line.0, line_alpha * edge / 255);
                let outside = behind.map_or(inside, |b| b.pixels[at]);
                self.pixels[at] = mix(outside, inside, covered(away));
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

    /// Cắt một phần. Phần nằm ngoài ảnh lấy màu của điểm gần nhất.
    pub fn cut(&self, area: Area) -> Self {
        let (w, h) = ((area.right - area.left).max(0), (area.bottom - area.top).max(0));
        let mut pixels = Vec::with_capacity((w * h) as usize);
        if !self.pixels.is_empty() {
            for y in area.top..area.top + h {
                let row = y.clamp(0, self.height as i32 - 1) as usize * self.width;
                pixels.extend(
                    (area.left..area.left + w).map(|x| self.pixels[row + x.clamp(0, self.width as i32 - 1) as usize]),
                );
            }
        }
        pixels.resize((w * h) as usize, 0);
        Self { width: w as usize, height: h as usize, pixels }
    }

    /// Màu trung bình.
    pub fn average(&self) -> u32 {
        let sum = self.pixels.iter().fold([0u64; 3], |s, p| {
            let c = channels(*p);
            [s[0] + u64::from(c[0]), s[1] + u64::from(c[1]), s[2] + u64::from(c[2])]
        });
        let n = self.pixels.len().max(1) as u64;
        joined(sum.map(|c| (c / n) as u32))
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

fn channels(p: u32) -> [u32; 3] {
    [p >> 16 & 0xFF, p >> 8 & 0xFF, p & 0xFF]
}

fn joined([r, g, b]: [u32; 3]) -> u32 {
    r << 16 | g << 8 | b
}

fn add(a: [u32; 3], b: [u32; 3]) -> [u32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Bản thu nhỏ trong lúc làm mờ.
struct Small {
    width: usize,
    height: usize,
    pixels: Vec<[u32; 3]>,
}

impl Small {
    fn smear_rows(&mut self, radius: usize) {
        for row in self.pixels.chunks_mut(self.width) {
            smear(row, radius);
        }
    }

    fn smear_columns(&mut self, radius: usize) {
        let mut column = Vec::with_capacity(self.height);
        for x in 0..self.width {
            column.clear();
            column.extend(self.pixels[x..].iter().step_by(self.width));
            smear(&mut column, radius);
            for (to, from) in self.pixels[x..].iter_mut().step_by(self.width).zip(&column) {
                *to = *from;
            }
        }
    }

    /// Phóng lên cho mượt, đồng thời phủ màu.
    fn stretched(&self, width: usize, height: usize, step: usize, tint: Tint) -> Picture {
        // Vị trí trên bản nhỏ, phần lẻ tính bằng 1/256.
        let place = |at: usize, len: usize| {
            let p = ((2 * at + 1) * 128 / step).saturating_sub(128).min((len - 1) * 256);
            (p / 256, (p / 256 + 1).min(len - 1), (p % 256) as u32)
        };
        let columns: Vec<_> = (0..width).map(|x| place(x, self.width)).collect();
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let (top, bottom, down) = place(y, self.height);
            // Trộn màu phủ với ánh sáng của hàng này trước, để mỗi điểm chỉ phải trộn một lần.
            let light = tint.sheen * tint.fade.saturating_sub(y) as u32 / tint.fade.max(1) as u32;
            let keep = (255 - tint.alpha) * (255 - light) / 255;
            let color = channels(tint.color);
            let cover = color.map(|c| (c * tint.alpha * (255 - light) + 255 * 255 * light) / 255);
            let (top, bottom) = (&self.pixels[top * self.width..], &self.pixels[bottom * self.width..]);
            for (x, &(left, right, across)) in columns.iter().enumerate() {
                let mut out = [0; 3];
                // Làm tròn theo ô 4x4, nếu không dải màu chuyển nhẹ sẽ lộ thành từng vạch.
                let round = u32::from(DITHER[y % 4][x % 4]) * 16 + 7;
                for (i, slot) in out.iter_mut().enumerate() {
                    let upper = top[left][i] * (256 - across) + top[right][i] * across;
                    let lower = bottom[left][i] * (256 - across) + bottom[right][i] * across;
                    let color = (upper * (256 - down) + lower * down) >> 16;
                    *slot = ((color * keep + cover[i] + round) / 255).min(255);
                }
                pixels.push(joined(out));
            }
        }
        Picture { width, height, pixels }
    }
}

const DITHER: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Tăng độ tươi của màu thêm một nửa, giữ nguyên độ sáng.
fn vivid(p: [u32; 3]) -> [u32; 3] {
    let gray = ((p[0] * 3 + p[1] * 6 + p[2]) / 10) as i32;
    p.map(|c| (gray + (c as i32 - gray) * 3 / 2).clamp(0, 255) as u32)
}

/// Trung bình trượt trên một hàng; ngoài hai đầu coi như lặp lại điểm cuối.
fn smear(line: &mut [[u32; 3]], radius: usize) {
    let old = line.to_vec();
    let last = old.len() - 1;
    let n = (2 * radius + 1) as u32;
    let mut sum = old[0].map(|c| c * (radius as u32 + 1));
    for i in 1..=radius {
        sum = add(sum, old[i.min(last)]);
    }
    for (i, out) in line.iter_mut().enumerate() {
        *out = sum.map(|c| c / n);
        sum = add(sum, old[(i + radius + 1).min(last)]);
        let gone = old[i.saturating_sub(radius)];
        sum = [sum[0] - gone[0], sum[1] - gone[1], sum[2] - gone[2]];
    }
}
