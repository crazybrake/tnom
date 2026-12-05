//! Shared Apple GUI client. Other systems build an empty crate.
#![cfg(any(target_os = "macos", target_os = "ios"))]

pub mod assets;
pub mod bridge;
pub mod mobile;
pub mod model;
pub mod phone_mask;
pub mod platform;
pub mod views;
