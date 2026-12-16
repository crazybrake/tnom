//! The actions of the context menu on a message.
use super::feed::Bubble;
use im_core::client::ChatView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageAction {
    Copy,
    DeleteForAll,
}

impl MessageAction {
    pub fn label_for(self, saved: bool) -> &'static str {
        if self == Self::DeleteForAll && saved {
            "Delete"
        } else {
            self.label()
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy",
            Self::DeleteForAll => "Delete for all",
        }
    }
}

/// User wording for the unchanged delete operation.
pub fn delete_message_copy(
    saved: bool,
) -> (&'static str, &'static str, &'static str) {
    if saved {
        ("Delete message?", "The message is deleted from Saved messages on your devices. This cannot be undone.", "Delete")
    } else {
        ("Delete for all?", "The message is deleted on each device in the chat. This cannot be undone.", "Delete for all")
    }
}

/// The menu items for one bubble of `chat`.
pub fn message_actions(
    chat: &ChatView,
    bubble: &Bubble,
) -> Vec<MessageAction> {
    if bubble.deleted {
        return Vec::new();
    }
    let mut actions = vec![MessageAction::Copy];
    // the state checks the message again; a stale bubble gets no item.
    let current = chat
        .messages
        .iter()
        .any(|message| message.id == bubble.id && message.can_delete);
    if bubble.can_delete && current {
        actions.push(MessageAction::DeleteForAll);
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::feed::{feed_rows, FeedRow};
    use crate::model::fixtures::{chat, message};

    fn first(chat: &ChatView) -> Bubble {
        let found =
            feed_rows(chat).into_iter().find_map(|row| match row {
                FeedRow::Message(bubble) => Some(bubble),
                _ => None,
            });
        found.expect("no bubble")
    }

    #[test]
    fn saved_message_delete_copy_refers_to_own_devices() {
        assert_eq!(MessageAction::DeleteForAll.label_for(true), "Delete");
        assert_eq!(MessageAction::Copy.label_for(true), "Copy");
        let (title, body, label) = delete_message_copy(true);
        assert_eq!((title, label), ("Delete message?", "Delete"));
        assert!(body.contains("your devices"));
        assert!(!body.contains("for all"));
        assert_eq!(
            MessageAction::DeleteForAll.label_for(false),
            "Delete for all"
        );
        assert_eq!(delete_message_copy(false).0, "Delete for all?");
    }

    #[test]
    fn delete_is_only_for_deletable_messages() {
        let mut alpha = chat("a", "Alpha");
        alpha.messages = vec![message("1", "hi", true)];
        let own = first(&alpha);
        assert_eq!(
            message_actions(&alpha, &own),
            [MessageAction::Copy, MessageAction::DeleteForAll]
        );
        alpha.messages = vec![message("2", "hi", false)];
        let other = first(&alpha);
        assert_eq!(message_actions(&alpha, &other), [MessageAction::Copy]);
        let mut gone = message("3", "", true);
        gone.deleted = true;
        alpha.messages = vec![gone];
        assert!(message_actions(&alpha, &first(&alpha)).is_empty());
    }

    #[test]
    fn a_bubble_of_an_old_snapshot_cannot_delete() {
        let mut alpha = chat("a", "Alpha");
        alpha.messages = vec![message("1", "hi", true)];
        let own = first(&alpha);
        alpha.messages.clear();
        assert_eq!(message_actions(&alpha, &own), [MessageAction::Copy]);
    }
}
