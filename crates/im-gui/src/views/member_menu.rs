//! Validated targets for native participant actions.

use super::feed::PhoneMessageMenu;
use crate::model::members::{
    access_block, chat_balance, chat_registered, member_header,
    member_menu, row, MemberAction,
};
use gpui::{Bounds, Pixels};
use im_app::state::AppState;
use im_app::view::ViewId;
use im_core::client::ChatId;
use im_core::group::{MemberId, Role};

pub(crate) fn code(action: MemberAction) -> u32 {
    match action {
        MemberAction::Verify => 1,
        MemberAction::SetAlias => 2,
        MemberAction::RemoveAlias => 3,
        MemberAction::Role(Role::Owner) => 4,
        MemberAction::Role(Role::Admin) => 5,
        MemberAction::Role(Role::Member) => 6,
        MemberAction::Role(Role::Reader) => 7,
        MemberAction::Remove => 8,
        MemberAction::AskAccess => 9,
        MemberAction::OfferAccess => 10,
        MemberAction::More => 11,
    }
}

fn descriptor(
    state: &AppState,
    view: ViewId,
    member: &MemberId,
) -> Option<(u32, u32, String)> {
    let chat = state.active_chat_of(view)?;
    let found = chat.members.iter().find(|m| &m.id == member)?;
    let row = row(found);
    let actions = member_menu(chat, &row);
    if actions.is_empty() {
        return None;
    }
    let mut enabled = 0;
    let mut disabled = 0;
    let mut reasons = serde_json::Map::new();
    let balance = chat_balance(&state.snapshot.gateways, chat);
    let registered = chat_registered(&state.snapshot.gateways, chat);
    for action in actions {
        let id = code(action);
        enabled |= 1 << id;
        if let Some(reason) =
            access_block(&row, action, balance, registered)
        {
            disabled |= 1 << id;
            reasons.insert(id.to_string(), reason.into());
        }
    }
    Some((
        enabled,
        disabled,
        serde_json::json!({
            "name": row.title,
            "title": member_header(found).join("\n"),
            "reasons": reasons,
        })
        .to_string(),
    ))
}

pub(crate) struct MemberTarget {
    pub snapshot: PhoneMessageMenu,
    chat: ChatId,
    pub member: MemberId,
}

impl MemberTarget {
    pub fn new(
        state: &AppState,
        view: ViewId,
        member: MemberId,
        bounds: Bounds<Pixels>,
    ) -> Option<Self> {
        let (actions, disabled, text) = descriptor(state, view, &member)?;
        Some(Self {
            snapshot: PhoneMessageMenu {
                token: crate::mobile::native_menu_token(),
                bounds,
                text,
                can_delete: false,
                chat_actions: actions,
                disabled_actions: disabled,
                kind: 3,
                leave_blocked: false,
            },
            chat: state.active_chat_of(view)?.id.clone(),
            member,
        })
    }

    pub fn valid(&self, state: &AppState, view: ViewId) -> bool {
        state.active_chat_of(view).is_some_and(|c| c.id == self.chat)
            && descriptor(state, view, &self.member).is_some_and(|d| {
                d == (
                    self.snapshot.chat_actions,
                    self.snapshot.disabled_actions,
                    self.snapshot.text.clone(),
                )
            })
    }

    pub fn action(
        &self,
        id: u32,
        state: &AppState,
        view: ViewId,
    ) -> Option<MemberAction> {
        if id > 11
            || self.snapshot.chat_actions & (1 << id) == 0
            || self.snapshot.disabled_actions & (1 << id) != 0
            || !self.valid(state, view)
        {
            return None;
        }
        let chat = state.active_chat_of(view)?;
        let found = chat.members.iter().find(|m| m.id == self.member)?;
        member_menu(chat, &row(found)).into_iter().find(|a| code(*a) == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{gateway, group, member, state};
    use im_app::action::Action;
    use im_core::group::{Rights, Role};

    fn fixture() -> (AppState, MemberId) {
        let mut chat = group("g", "Team", Rights::ALL);
        chat.role = Some(Role::Owner);
        chat.gateway = "gw".into();
        let peer = member(2, "Amy");
        let id = peer.id.clone();
        chat.members.push(peer);
        let mut state = state(vec![chat]);
        state.snapshot.gateways.push(gateway(1, "gw"));
        state.dispatch(Action::SelectChat("g".into()));
        (state, id)
    }

    #[test]
    fn native_member_menu_rechecks_permissions_and_identity() {
        let (mut state, id) = fixture();
        let target = MemberTarget::new(
            &state,
            ViewId::MAIN,
            id.clone(),
            gpui::Bounds::default(),
        )
        .unwrap();
        assert_eq!(
            target.action(8, &state, ViewId::MAIN),
            Some(MemberAction::Remove)
        );
        assert_eq!(
            target.action(4, &state, ViewId::MAIN),
            Some(MemberAction::Role(Role::Owner))
        );
        state.snapshot.chats[0].rights = Rights(0);
        assert!(!target.valid(&state, ViewId::MAIN));
        assert!(target.action(8, &state, ViewId::MAIN).is_none());
        state.snapshot.chats[0].members.clear();
        assert!(!target.valid(&state, ViewId::MAIN));
    }

    #[test]
    fn native_member_menu_blocks_access_and_excludes_own_member() {
        let (mut state, id) = fixture();
        state.snapshot.gateways[0].invite_balance = Some((0, 0));
        let target = MemberTarget::new(
            &state,
            ViewId::MAIN,
            id.clone(),
            gpui::Bounds::default(),
        )
        .unwrap();
        assert!(target.snapshot.disabled_actions & (1 << 10) != 0);
        assert!(target.action(10, &state, ViewId::MAIN).is_none());
        assert!(target.snapshot.text.contains("reasons"));
        state.snapshot.chats[0].members[0].own = true;
        assert!(MemberTarget::new(
            &state,
            ViewId::MAIN,
            id,
            gpui::Bounds::default()
        )
        .is_none());
    }

    #[test]
    fn native_member_menu_does_not_follow_another_chat() {
        let (mut state, id) = fixture();
        let target = MemberTarget::new(
            &state,
            ViewId::MAIN,
            id,
            gpui::Bounds::default(),
        )
        .unwrap();
        state.snapshot.chats[0].id = "other".into();
        assert!(!target.valid(&state, ViewId::MAIN));
    }
}
