//! The items of the chat menu: in the list, at `⋯`, and at Shift-F10.
use crate::model::members::{
    chat_balance, chat_registered, direct_access, sections, MemberAction,
};
use im_core::client::{
    AccessProblem, ChatView, GatewayView, GroupProblem, Setup,
};
use im_core::group::{GroupKind, MemberId, Role};

/// Phase B adds pin, mute, read marks, and clear here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAction {
    OpenInNewWindow,
    Rename,
    ResetName,
    Leave,
    Invite,
    RenameGroup,
    InviteToServer,
}

impl ChatAction {
    /// The label of the item for `chat`: Leave depends on the kind.
    pub fn label_for(self, chat: &ChatView) -> &'static str {
        match self {
            Self::OpenInNewWindow => "Open in New Window",
            Self::Rename => "Rename…",
            Self::ResetName => "Reset Name",
            Self::Leave if chat.restored => "Delete from This Device",
            Self::Leave if chat.kind == GroupKind::Group => {
                "Leave the Group"
            }
            Self::Leave => "Delete the Chat",
            Self::Invite => "Invite",
            Self::RenameGroup => "Rename group",
            Self::InviteToServer => MemberAction::OfferAccess.label(),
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
    if chat.saved {
        return items;
    }
    items.push(MenuItem::Action(ChatAction::Rename));
    if has_local_name(chat) {
        items.push(MenuItem::Action(ChatAction::ResetName));
    }
    items.push(MenuItem::Separator);
    items.push(MenuItem::Danger(ChatAction::Leave));
    items
}

pub fn group_invite_block(chat: &ChatView) -> Option<&'static str> {
    let shown = sections(chat);
    if chat.kind != GroupKind::Group || chat.setup != Setup::Ready {
        Some("The group is not ready")
    } else if shown.no_access {
        Some(AccessProblem::NoAccess.description())
    } else if !shown.invite {
        Some("You do not have permission to invite")
    } else {
        None
    }
}

pub fn group_title_block(chat: &ChatView) -> Option<&'static str> {
    if chat.kind != GroupKind::Group || chat.setup != Setup::Ready {
        Some("The group is not ready")
    } else if !sections(chat).title {
        Some("You do not have permission to rename the group")
    } else {
        None
    }
}

pub fn phone_offer_peer<'a>(
    chat: &'a ChatView,
    gateways: &[GatewayView],
) -> Option<&'a MemberId> {
    if chat.kind != GroupKind::Direct || chat.setup != Setup::Ready {
        return None;
    }
    let balance = chat_balance(gateways, chat);
    let registered = chat_registered(gateways, chat);
    match direct_access(chat, balance, registered) {
        Some((MemberAction::OfferAccess, None)) => {
            chat.peer_access.as_ref().map(|peer| &peer.id)
        }
        _ => None,
    }
}

/// The phone explains why a group owner must transfer the role first.
pub fn phone_leave_block(chat: &ChatView) -> Option<&'static str> {
    (chat.kind == GroupKind::Group
        && chat.role == Some(Role::Owner)
        && chat.members.iter().any(|member| !member.own))
    .then_some(GroupProblem::OwnerMustStay.description())
}

pub fn phone_chat_actions(
    chat: &ChatView,
    gateways: &[GatewayView],
) -> Vec<ChatAction> {
    let mut actions = Vec::new();
    if chat.saved {
        return actions;
    }
    if chat.kind == GroupKind::Group {
        if group_invite_block(chat).is_none() {
            actions.push(ChatAction::Invite);
        }
    } else if phone_offer_peer(chat, gateways).is_some() {
        actions.push(ChatAction::InviteToServer);
    }
    actions.extend([ChatAction::Rename, ChatAction::Leave]);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, gateway, group};
    use im_core::client::PeerAccess;
    use im_core::group::Rights;
    use im_wire::Fixed;

    #[test]
    fn saved_chat_menus_exclude_unsupported_actions() {
        let mut saved = chat("s", "Saved messages");
        saved.saved = true;
        assert_eq!(
            chat_menu(&saved, false),
            vec![MenuItem::Action(ChatAction::OpenInNewWindow),]
        );
        assert!(chat_menu(&saved, true).is_empty());
        assert!(phone_chat_actions(&saved, &[]).is_empty());
    }

    #[test]
    fn an_ordinary_chat_named_saved_messages_keeps_its_actions() {
        for ordinary in
            [chat("d", "Saved messages"), group("g", "Saved messages", 0)]
        {
            assert!(chat_menu(&ordinary, false)
                .contains(&MenuItem::Danger(ChatAction::Leave)));
            let actions = phone_chat_actions(&ordinary, &[]);
            assert!(actions.contains(&ChatAction::Rename));
            assert!(actions.contains(&ChatAction::Leave));
        }
    }

    fn phone_action_labels(
        chat: &ChatView,
        gateways: &[GatewayView],
    ) -> Vec<&'static str> {
        phone_chat_actions(chat, gateways)
            .into_iter()
            .map(|action| action.label_for(chat))
            .collect()
    }

    #[test]
    fn phone_chat_list_actions_include_local_rename_and_leave() {
        for view in [chat("d", "Deb"), group("g", "Team", 0)] {
            let actions = phone_chat_actions(&view, &[]);
            assert!(actions.contains(&ChatAction::Rename));
            assert!(actions.contains(&ChatAction::Leave));
            assert!(!actions.contains(&ChatAction::OpenInNewWindow));
        }
    }

    #[test]
    fn phone_group_actions_follow_invite_and_title_rights() {
        let mut team = group("g", "Team", Rights::INVITE | Rights::EDIT);
        let labels = |team: &ChatView| phone_action_labels(team, &[]);
        assert_eq!(
            labels(&team),
            ["Invite", "Rename…", "Leave the Group"]
        );
        team.can_create = false;
        assert_eq!(labels(&team), ["Rename…", "Leave the Group"]);
        team.rights = Rights(0);
        assert_eq!(labels(&team), ["Rename…", "Leave the Group"]);
        team.rights = Rights(Rights::ALL);
        team.can_create = true;
        team.setup = Setup::Pending;
        assert_eq!(labels(&team), ["Rename…", "Leave the Group"]);
    }

    #[test]
    fn phone_direct_invite_needs_a_peer_who_can_accept() {
        let mut direct = chat("d", "Deb");
        let labels = |direct: &ChatView| phone_action_labels(direct, &[]);
        assert_eq!(labels(&direct), ["Rename…", "Delete the Chat"]);
        direct.peer_access = Some(PeerAccess {
            id: MemberId(Fixed([1; 32])),
            access: true,
        });
        assert_eq!(
            labels(&direct),
            ["Invite to my server", "Rename…", "Delete the Chat"]
        );
        direct.peer_access.as_mut().unwrap().access = false;
        assert_eq!(labels(&direct), ["Rename…", "Delete the Chat"]);
        direct.peer_access.as_mut().unwrap().access = true;
        direct.can_create = false;
        assert_eq!(labels(&direct), ["Rename…", "Delete the Chat"]);
        direct.can_create = true;
        direct.setup = Setup::Expired;
        assert_eq!(labels(&direct), ["Rename…", "Delete the Chat"]);
    }

    #[test]
    fn phone_direct_invite_needs_an_invitation_from_the_chat_server() {
        let mut direct = chat("d", "Deb");
        direct.gateway = "Chat server".into();
        direct.peer_access = Some(PeerAccess {
            id: MemberId(Fixed([1; 32])),
            access: true,
        });
        let mut gateways = [gateway(1, "Home"), gateway(2, "Chat server")];
        gateways[0].invite_balance = Some((2, 0));
        gateways[1].invite_balance = Some((0, 0));
        assert_eq!(
            phone_action_labels(&direct, &gateways),
            ["Rename…", "Delete the Chat"]
        );
        gateways[1].invite_balance = Some((1, 0));
        assert_eq!(
            phone_action_labels(&direct, &gateways),
            ["Invite to my server", "Rename…", "Delete the Chat"]
        );
        gateways[1].registered = false;
        assert_eq!(
            phone_action_labels(&direct, &gateways),
            ["Rename…", "Delete the Chat"]
        );
    }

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
        let old = ChatView { restored: true, ..group("g", "G", 0) };
        assert_eq!(
            ChatAction::Leave.label_for(&old),
            "Delete from This Device"
        );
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
