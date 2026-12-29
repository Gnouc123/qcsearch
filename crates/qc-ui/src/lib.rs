//! Giao diện của QCsearch. Phần không gọi Windows nằm ở các mô-đun riêng để thử được ở mọi nơi.

pub mod apps;
pub mod chord;
pub mod content;
pub mod format;
pub mod history;
pub mod home;
pub mod icon;
pub mod lru;
pub mod pins;
pub mod place;
pub mod shapes;
pub mod start_layout;
pub mod view;
pub mod web;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod com;
#[cfg(windows)]
pub mod dialog;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
mod http;
#[cfg(windows)]
pub mod icon_loader;
#[cfg(windows)]
mod link;
#[cfg(windows)]
mod lookup;
#[cfg(windows)]
pub mod mail;
#[cfg(windows)]
mod map;
#[cfg(windows)]
pub mod open;
#[cfg(windows)]
mod power;
#[cfg(windows)]
pub mod prompt;
#[cfg(windows)]
pub mod settings;
#[cfg(windows)]
pub mod setup;
#[cfg(windows)]
pub mod start_button;
#[cfg(windows)]
pub mod start_menu;
#[cfg(windows)]
mod taskbar;
