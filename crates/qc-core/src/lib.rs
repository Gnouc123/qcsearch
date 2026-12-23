//! Lõi tìm kiếm của QCsearch: thuần Rust, không gọi Windows API.

pub mod engine;
pub mod index;
mod matcher;
mod names;
pub mod protocol;
pub mod query;
pub mod rank;
pub mod store;
pub mod text;
