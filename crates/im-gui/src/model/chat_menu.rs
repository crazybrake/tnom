//! The items of the chat menu: in the list, at `⋯`, and at Shift-F10.
//! A click on the chat header opens Info, so the menu has no Info.
use im_core::client::{ChatView, Setup};
use im_core::group::GroupKind;

/// Phase B adds pin, mute, read marks, and clear here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    OpenInNewWindow,
    Rename,
    ResetName,
    Leave,
}

impl ChatAction {
    /// The label of the item for `chat`: Leave depends on the kind.
    pub fn label_for(self, chat: &ChatView) -> &'static str {
        match self {
            Self::OpenInNewWindow => "Open in New Window",
            Self::Rename => "Rename…",
            Self::ResetName => "Reset Name",
            Self::Leave if chat.kind == GroupKind::Group => {
                "Leave the Group"
            }
            Self::Leave => "Delete the Chat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Action(ChatAction),
    /// An item in the danger color.
    Danger(ChatAction),
    Separator,
}

/// True when the shown name of `chat` is a local name. Only a group has
/// a name to go back to: the reset name of a direct chat is "peer …".
pub fn has_local_name(chat: &ChatView) -> bool {
    chat.kind == GroupKind::Group && chat.label != chat.title
}

/// The items for `chat`. A secondary window already is a new window.
pub fn chat_menu(chat: &ChatView, secondary: bool) -> Vec<MenuItem> {
    let mut items = Vec::new();
    if !secondary && chat.setup == Setup::Ready {
        items.push(MenuItem::Action(ChatAction::OpenInNewWindow));
    }
    items.push(MenuItem::Action(ChatAction::Rename));
    if has_local_name(chat) {
        items.push(MenuItem::Action(ChatAction::ResetName));
    }
    items.push(MenuItem::Separator);
    items.push(MenuItem::Danger(ChatAction::Leave));
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, group};

    #[test]
    fn a_ready_direct_chat_menu() {
        assert_eq!(
            chat_menu(&chat("a", "Alpha"), false),
            [
                MenuItem::Action(ChatAction::OpenInNewWindow),
                MenuItem::Action(ChatAction::Rename),
                MenuItem::Separator,
                MenuItem::Danger(ChatAction::Leave),
            ]
        );
    }

    #[test]
    fn a_renamed_group_adds_reset() {
        let mut team = group("g", "Friends", 0);
        team.title = "Team".into();
        assert_eq!(
            chat_menu(&team, true),
            [
                MenuItem::Action(ChatAction::Rename),
                MenuItem::Action(ChatAction::ResetName),
                MenuItem::Separator,
                MenuItem::Danger(ChatAction::Leave),
            ]
        );
        team.label = "Team".into();
        assert!(!chat_menu(&team, true)
            .contains(&MenuItem::Action(ChatAction::ResetName)));
        let mut bob = chat("b", "Bob");
        bob.title = "peer 1".into();
        assert!(!chat_menu(&bob, true)
            .contains(&MenuItem::Action(ChatAction::ResetName)));
    }

    #[test]
    fn a_pending_chat_has_no_new_window() {
        let mut alpha = chat("a", "Alpha");
        alpha.setup = Setup::Pending;
        assert_eq!(
            chat_menu(&alpha, false),
            [
                MenuItem::Action(ChatAction::Rename),
                MenuItem::Separator,
                MenuItem::Danger(ChatAction::Leave),
            ]
        );
    }

    #[test]
    fn a_secondary_window_has_no_new_window() {
        assert!(!chat_menu(&chat("a", "Alpha"), true)
            .contains(&MenuItem::Action(ChatAction::OpenInNewWindow)));
    }

    #[test]
    fn the_leave_label_follows_the_kind() {
        assert_eq!(
            ChatAction::Leave.label_for(&chat("a", "A")),
            "Delete the Chat"
        );
        assert_eq!(
            ChatAction::Leave.label_for(&group("g", "G", 0)),
            "Leave the Group"
        );
        assert_eq!(
            ChatAction::Rename.label_for(&chat("a", "A")),
            "Rename…"
        );
        assert_eq!(
            ChatAction::ResetName.label_for(&chat("a", "A")),
            "Reset Name"
        );
        assert_eq!(
            ChatAction::OpenInNewWindow.label_for(&chat("a", "A")),
            "Open in New Window"
        );
    }
}
