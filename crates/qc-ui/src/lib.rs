//! Giao diện của QCsearch. Phần không gọi Windows nằm ở các mô-đun riêng để thử được ở mọi nơi.

pub mod chord;
pub mod content;
pub mod format;
pub mod icon;
pub mod lru;
pub mod view;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
mod icon_loader;
#[cfg(windows)]
mod link;
#[cfg(windows)]
mod mail;
#[cfg(windows)]
pub mod open;
#[cfg(windows)]
pub mod settings;
#[cfg(windows)]
pub mod setup;
