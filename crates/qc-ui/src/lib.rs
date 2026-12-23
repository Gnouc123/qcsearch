//! Giao diện của QCsearch. Phần không gọi Windows nằm ở các mô-đun riêng để thử được ở mọi nơi.

pub mod apps;
pub mod content;
pub mod format;
pub mod history;
pub mod icon;
pub mod lru;
pub mod view;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
mod com;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod icon_loader;
#[cfg(windows)]
mod link;
#[cfg(windows)]
pub mod mail;
#[cfg(windows)]
pub mod open;
#[cfg(windows)]
pub mod settings;
#[cfg(windows)]
pub mod setup;
#[cfg(windows)]
pub mod start_menu;
