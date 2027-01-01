//! Hình của ứng dụng, giữ dạng điểm ảnh để không giữ handle của Windows và thu nhỏ cho mịn.

use qc_look::shapes::Picture;

/// Hình vuông, mỗi điểm là `0xAARRGGBB` đã nhân sẵn độ đậm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyph {
    side: usize,
    pixels: Vec<u32>,
}

impl Glyph {
    /// `colors` là `0xAARRGGBB` chưa nhân. Hình kiểu cũ không có độ đậm thì `mask` cho biết chỗ nào trong suốt.
    /// Trả về `None` nếu số điểm không khớp.
    pub fn new(side: usize, colors: &[u32], mask: Option<&[bool]>) -> Option<Self> {
        if side == 0 || colors.len() != side * side || mask.is_some_and(|m| m.len() != colors.len()) {
            return None;
        }
        let old = colors.iter().all(|c| c >> 24 == 0);
        let pixels = colors.iter().enumerate().map(|(i, c)| {
            let alpha = match mask {
                _ if !old => c >> 24,
                Some(m) if m[i] => 0,
                _ => 255,
            };
            let part = |shift: u32| (((c >> shift & 0xFF) * alpha + 127) / 255) << shift;
            alpha << 24 | part(16) | part(8) | part(0)
        });
        Some(Self { side, pixels: pixels.collect() })
    }

    /// Đổi sang cạnh `side`, mỗi điểm mới là trung bình phần hình cũ nằm dưới nó.
    pub fn resized(&self, side: usize) -> Self {
        if side == self.side || side == 0 {
            return self.clone();
        }
        // Phần điểm cũ thứ `from` nằm dưới điểm mới `to`, tính bằng 1/side điểm.
        let parts = |to: usize| {
            let (a, b) = (to * self.side, (to + 1) * self.side);
            (a / side..b.div_ceil(side)).map(move |i| (i, (b.min((i + 1) * side) - a.max(i * side)) as u64))
        };
        let whole = (self.side * self.side) as u64;
        let mut pixels = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let mut sum = [0u64; 4];
                for (j, tall) in parts(y) {
                    for (i, wide) in parts(x) {
                        let p = self.pixels[j * self.side + i];
                        for (k, s) in sum.iter_mut().enumerate() {
                            *s += u64::from(p >> (8 * k) & 0xFF) * tall * wide;
                        }
                    }
                }
                let join = |p: u32, (k, s): (usize, &u64)| p | (((s + whole / 2) / whole) as u32) << (8 * k);
                pixels.push(sum.iter().enumerate().fold(0, join));
            }
        }
        Self { side, pixels }
    }

    pub fn side(&self) -> usize {
        self.side
    }

    /// Vẽ lên ảnh, góc trên bên trái ở `(left, top)`. Phần ra ngoài ảnh bị cắt.
    pub fn draw(&self, to: &mut Picture, left: i32, top: i32) {
        for (i, p) in self.pixels.iter().enumerate() {
            let (x, y) = (left + (i % self.side) as i32, top + (i / self.side) as i32);
            if x < 0 || y < 0 || x >= to.width as i32 || y >= to.height as i32 {
                continue;
            }
            let under = &mut to.pixels[y as usize * to.width + x as usize];
            let rest = 255 - (p >> 24);
            let part = |shift: u32| {
                let sum = (p >> shift & 0xFF) + ((*under >> shift & 0xFF) * rest + 127) / 255;
                sum.min(255) << shift
            };
            *under = part(16) | part(8) | part(0);
        }
    }
}
