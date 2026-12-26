//! Application layer shared by the terminal client and a later GUI.
//! This crate has no terminal types.

pub mod action;
pub(crate) mod backup;
pub mod commands;
pub mod completion;
mod connections;
pub mod history;
pub mod onboard;
pub mod recovery;
pub mod search;
pub mod session;
pub mod state;
pub mod sync_status;
pub mod text;
pub mod time;
mod tor;
pub mod view;
pub mod watcher;
pub mod worker;

pub mod servers;

pub mod native_settings;
