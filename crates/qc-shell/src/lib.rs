//! Người canh: mở thanh tác vụ, mở lại khi nó hỏng, trả taskbar Windows khi nó hỏng mãi.

pub mod restart;

#[cfg(windows)]
pub mod watch;
