//! Pure view models. No GPUI and no macOS types here.
pub mod avatar;
pub mod background;
pub mod backup;
pub mod banners;
pub mod chat_menu;
pub mod chats;
pub mod composer;
pub mod feed;
pub mod header;
pub mod keys;
pub mod layout;
pub mod members;
pub mod menu;
pub mod mobile;
pub mod native_input;
pub mod qr;
pub mod settings;
pub mod unlock;
pub mod verify;

#[cfg(test)]
pub(crate) mod fixtures;

pub mod preferences;
