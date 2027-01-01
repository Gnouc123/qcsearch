//! Quyết định có mở lại thanh không.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Hỏng chừng này lần trong [`WITHIN`] thì thôi.
const MOST: usize = 3;
const WITHIN: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Restart(VecDeque<Instant>);

impl Restart {
    /// Thanh vừa hỏng lúc `now`. Trả về `true` nếu nên mở lại.
    pub fn failed(&mut self, now: Instant) -> bool {
        self.0.push_back(now);
        while self.0.front().is_some_and(|t| now.duration_since(*t) > WITHIN) {
            self.0.pop_front();
        }
        self.0.len() < MOST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_only_when_failures_come_close_together() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut r = Restart::default();
        assert!(r.failed(at(0)));
        assert!(r.failed(at(1)));
        assert!(!r.failed(at(2)));

        let mut r = Restart::default();
        assert!((0..20).all(|i| r.failed(at(i * 31))));
        assert!(!r.failed(at(19 * 31 + 1)));
    }
}
