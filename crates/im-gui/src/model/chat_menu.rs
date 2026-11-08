//! The items of the chat menu: in the list, at `⋯`, and at Shift-F10.
use im_core::client::{ChatView, Setup};

/// Phase B adds pin, mute, read marks, clear, and delete here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    OpenInNewWindow,
    Info,
}

impl ChatAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenInNewWindow => "Open in New Window",
            Self::Info => "Info",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Action(ChatAction),
    Separator,
}

/// The items for `chat`. A secondary window already is a new window.
pub fn chat_menu(chat: &ChatView, secondary: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if !secondary && chat.setup == Setup::Ready {
        items.push(MenuItem::Action(ChatAction::OpenInNewWindow));
        items.push(MenuItem::Separator);
    }
    items.push(MenuItem::Action(ChatAction::Info));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::chat;

    #[test]
    fn a_main_window_menu_has_new_window_and_info() {
        assert_eq!(
            chat_menu(&chat("a", "Alpha"), false),
            [
                MenuItem::Action(ChatAction::OpenInNewWindow),
                MenuItem::Separator,
                MenuItem::Action(ChatAction::Info),
            ]
        );
    }

    #[test]
    fn a_secondary_window_has_no_new_window_item() {
        assert_eq!(
            chat_menu(&chat("a", "Alpha"), true),
            [MenuItem::Action(ChatAction::Info)]
        );
    }

    #[test]
    fn a_chat_in_setup_has_info_only() {
        let mut alpha = chat("a", "Alpha");
        alpha.setup = Setup::Pending;
        assert_eq!(
            chat_menu(&alpha, false),
            [MenuItem::Action(ChatAction::Info)]
        );
    }

    #[test]
    fn the_labels_are_fixed() {
        assert_eq!(
            ChatAction::OpenInNewWindow.label(),
            "Open in New Window"
        );
        assert_eq!(ChatAction::Info.label(), "Info");
    }
}
