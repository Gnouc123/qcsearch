//! Thanh tác vụ của QCsearch. Phần không gọi Windows nằm ở các mô-đun riêng để thử được ở mọi nơi.

pub mod calendar;
pub mod filter;
pub mod glyph;
pub mod layout;
pub mod pins;
pub mod shelf;
pub mod tasks;
pub mod tray_message;
pub mod wifi;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
mod bar;
#[cfg(windows)]
mod battery;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod network;
#[cfg(windows)]
mod note;
#[cfg(windows)]
mod old_pins;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod place_files;
#[cfg(windows)]
pub use place_files::log;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod sound;
#[cfg(windows)]
pub mod stock;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
pub mod windows;
