//! Người canh: mở thanh tác vụ, mở lại khi nó hỏng, trả taskbar Windows khi nó hỏng mãi.

pub mod restart;
pub mod snap;
pub mod startup;

#[cfg(windows)]
mod rescue;
#[cfg(windows)]
mod run_apps;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod watch;
