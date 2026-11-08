//! macOS GUI client. The crate body exists only on macOS, so that
//! `cargo test --workspace` still passes on other systems.
#![cfg(target_os = "macos")]

pub mod assets;
pub mod bridge;
pub mod model;
pub mod platform;
pub mod views;
