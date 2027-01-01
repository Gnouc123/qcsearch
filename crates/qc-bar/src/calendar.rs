//! Lịch tháng, tuần bắt đầu từ thứ Hai.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Month {
    pub year: i32,
    /// Từ 1 đến 12.
    pub month: u32,
}

impl Month {
    /// Tháng cách tháng này `by` tháng. Giữ trong các năm từ 1601 đến 9999 như Windows.
    pub fn moved(self, by: i32) -> Self {
        let all = (self.year * 12 + self.month as i32 - 1 + by).clamp(1601 * 12, 9999 * 12 + 11);
        Self { year: all.div_euclid(12), month: all.rem_euclid(12) as u32 + 1 }
    }

    pub fn days(self) -> u32 {
        let leap = self.year % 4 == 0 && (self.year % 100 != 0 || self.year % 400 == 0);
        match self.month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }

    /// Ngày 1 rơi vào thứ mấy: 0 là thứ Hai, 6 là Chủ nhật.
    pub fn first_weekday(self) -> u32 {
        // Đổi tháng 1, 2 thành tháng 13, 14 của năm trước, để ngày nhuận nằm cuối năm.
        let (y, m) = if self.month < 3 { (self.year - 1, self.month + 12) } else { (self.year, self.month) };
        let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * (m as i32 - 3) + 2) / 5;
        (days + 2).rem_euclid(7) as u32
    }

    /// 6 hàng, mỗi hàng 7 ngày; ngày của tháng trước và tháng sau kèm `false`.
    pub fn grid(self) -> Vec<(u32, bool)> {
        let (before, days) = (self.first_weekday(), self.days());
        let last = self.moved(-1).days();
        (0..42)
            .map(|i| match i {
                i if i < before => (last - before + i + 1, false),
                i if i < before + days => (i - before + 1, true),
                i => (i - before - days + 1, false),
            })
            .collect()
    }
}
