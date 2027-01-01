//! Lịch tháng.

use qc_bar::calendar::Month;

fn m(year: i32, month: u32) -> Month {
    Month { year, month }
}

#[test]
fn months_start_on_the_right_day() {
    // 0 là thứ Hai.
    for (month, day) in
        [(m(2027, 1), 4), (m(2026, 12), 1), (m(2024, 2), 3), (m(2024, 9), 6), (m(1900, 1), 0), (m(2000, 3), 2)]
    {
        assert_eq!(month.first_weekday(), day, "{month:?}");
    }
    // Ngày 1 của tháng sau luôn nối tiếp tháng này.
    let mut at = m(1601, 1);
    while at < m(2400, 12) {
        let next = at.moved(1);
        assert_eq!(next.first_weekday(), (at.first_weekday() + at.days()) % 7, "{at:?}");
        at = next;
    }
}

#[test]
fn the_grid_has_six_weeks() {
    let g = m(2027, 1).grid();
    assert_eq!(g.len(), 42);
    assert_eq!(g[0], (28, false));
    assert_eq!(g[4], (1, true));
    assert_eq!(g[34], (31, true));
    assert_eq!(g[35], (1, false));
    assert_eq!(m(2027, 1).moved(-1), m(2026, 12));
    assert_eq!(m(9999, 12).moved(1), m(9999, 12));
}
