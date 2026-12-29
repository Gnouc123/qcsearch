//! File thử riêng: có bắt được cú bấm nút Start mà không chui vào Explorer không.
//! Không nằm trong bộ cài QCsearch, không cài gì, không giữ phím nào.

pub mod area;
#[cfg(windows)]
pub mod catcher;
#[cfg(windows)]
pub mod panel;
pub mod report;
#[cfg(windows)]
mod sys;
