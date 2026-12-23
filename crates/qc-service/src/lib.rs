//! Dịch vụ nền của QCsearch: giữ chỉ mục, trả lời truy vấn, báo trạng thái.
//! Không mở file của người dùng, không chạy chương trình khác, không truy cập mạng.

pub mod catalog;
pub mod session;

#[cfg(windows)]
pub mod drives;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
pub mod security;
#[cfg(windows)]
pub mod service;
#[cfg(windows)]
pub mod setup;
