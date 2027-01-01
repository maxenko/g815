//! Drives a Logitech G815's lights and side keys without G HUB.
pub mod actions;
mod board;
pub mod config;
pub mod hid;
pub mod input;
pub mod keyboard;
pub mod layout;
pub mod look;
pub mod macros;
pub mod modes;
pub mod onboard;
pub mod player;
pub mod presses;
pub mod profiles;
pub mod programs;
mod random;
pub mod saved;
mod screen;
pub mod service;
pub mod session;
pub mod timeline;
pub mod values;

pub type Result<T> = std::result::Result<T, String>;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
