//! Drives a Logitech G815's lights and side keys without G HUB.
pub mod config;
pub mod hid;
pub mod input;
pub mod keyboard;
pub mod service;
pub mod session;

pub type Result<T> = std::result::Result<T, String>;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
