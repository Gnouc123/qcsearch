//! Vẻ ngoài chung của cửa sổ QCsearch và thanh tác vụ: hình khối, chỗ đứng, bảng màu, cách vẽ chữ.

pub mod colors;
pub mod place;
pub mod shapes;

#[cfg(windows)]
pub mod gdi;
#[cfg(windows)]
pub mod prompt;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod window;

/// Lớp cửa sổ của thanh tác vụ QCsearch, và của nút Start nằm trong nó. QCsearch tìm thanh bằng hai tên này.
pub const BAR_CLASS: &str = "QCsearch.Thanh";
pub const BAR_START_CLASS: &str = "QCsearch.Thanh.NutStart";

/// Đổi từ kích thước ở 96 DPI.
pub fn scale(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}
