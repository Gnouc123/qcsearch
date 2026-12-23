//! Tìm chữ bên trong file (SPEC mục 10.2). Chạy với quyền của người dùng, không chạy trong dịch vụ.

use std::ops::ControlFlow;

pub mod needle;
pub mod office;
#[cfg(windows)]
mod pdf;
pub mod scan;
pub mod text;
mod zip;

/// Nơi nhận chữ đọc được. Trả về `Break` thì thôi đọc: đã thấy, hoặc lượt tìm đã bị hủy.
pub type Sink<'a> = &'a mut dyn FnMut(&str) -> ControlFlow<()>;
