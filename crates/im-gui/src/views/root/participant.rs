//! The in-memory session of the native iOS participant screen.

mod creation;
mod direct;
mod group;
mod invitation;

use super::{Root, Seen};
use crate::model::members::{
    access_block, chat_balance, chat_registered, member_header,
    member_menu, role_label, row, MemberAction,
};
use crate::model::verify::{verify_rows, VerifyForm};
use gpui::{App, Context, Window};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::state::{AppState, Panel};
use im_app::view::ViewId;
use im_core::client::{ChatId, ChatView, MemberView};
use im_core::group::GroupKind;
use im_core::group::MemberId;
use serde_json::{json, Value};

pub(super) struct NativeParticipant {
    token: u64,
    creation: Option<creation::Creation>,
    invitation: Option<bool>,
    chat: ChatId,
    member: Option<MemberId>,
    group: Option<group::GroupInfo>,
    view: ViewId,
    keyboard: bool,
    verification: Option<String>,
}

impl NativeParticipant {
    fn new(
        state: &AppState,
        view: ViewId,
        member: MemberId,
        keyboard: bool,
    ) -> Option<Self> {
        let chat = state.active_chat_of(view)?;
        chat.members.iter().find(|m| m.id == member && !m.own)?;
        Some(Self {
            token: crate::mobile::native_menu_token(),
            chat: chat.id.clone(),
            member: Some(member),
            group: None,
            creation: None,
            invitation: None,
            view,
            keyboard,
            verification: None,
        })
    }

    fn bound_chat<'a>(&self, state: &'a AppState) -> Option<&'a ChatView> {
        if !matches!(state.phase, im_app::state::Phase::Open) {
            return None;
        }
        let chat = state.active_chat_of(self.view)?;
        let kind = if self.member.is_some() || self.group.is_some() {
            GroupKind::Group
        } else {
            GroupKind::Direct
        };
        (chat.id == self.chat && chat.kind == kind && !chat.saved)
            .then_some(chat)
    }

    fn found<'a>(&self, state: &'a AppState) -> Option<&'a MemberView> {
        let member = self.member.as_ref()?;
        self.bound_chat(state)?
            .members
            .iter()
            .find(|m| &m.id == member && !m.own)
    }

    fn verifying(&self, state: &AppState) -> bool {
        let Some(chat) = self.bound_chat(state) else { return false };
        let code = if self.member.is_some() {
            let Some(found) = self.found(state) else { return false };
            &found.code
        } else {
            if chat.setup != im_core::client::Setup::Ready {
                return false;
            }
            &chat.verification_code
        };
        matches!(&state.view_in(self.view).panel,
            Panel::Verify { chat, member, code: shown }
            if chat == &self.chat && member == &self.member
                && shown == code
                && self.verification.as_ref() == Some(code))
    }

    fn verification_data(
        &self,
        state: &AppState,
        code: &str,
    ) -> Option<Value> {
        self.verifying(state).then(|| {
            json!({
                "emoji": verify_rows(code, VerifyForm::Emoji),
                "words": verify_rows(code, VerifyForm::Words),
                "hex": verify_rows(code, VerifyForm::Hex),
            })
        })
    }

    pub(super) fn dismiss_output(&self, state: &mut AppState) {
        state.dismiss_invitation_output(self.token);
        if self.invitation.is_some() {
            let _ = state.dispatch_in(
                self.view,
                Action::DismissPersonalInvitation(self.token),
            );
        }
    }

    fn snapshot(&self, state: &AppState) -> Option<Value> {
        if self.invitation.is_some() {
            return self.invitation_snapshot(state);
        }
        if self.creation.is_some() {
            return self.creation_snapshot(state);
        }
        if self.group.is_some() {
            return self.group_snapshot(state);
        }
        if self.member.is_none() {
            return self.direct_snapshot(state);
        }
        self.member_snapshot(state)
    }

    fn member_snapshot(&self, state: &AppState) -> Option<Value> {
        let found = self.found(state)?;
        let chat = state.active_chat_of(self.view)?;
        let row = row(found);
        let balance = chat_balance(&state.snapshot.gateways, chat);
        let registered = chat_registered(&state.snapshot.gateways, chat);
        let actions: Vec<_> = member_menu(chat, &row).into_iter()
            .filter(|a| *a != MemberAction::More)
            .map(|action| json!({
                "code": crate::views::member_menu::code(action),
                "title": action.label(),
                "reason": access_block(&row, action, balance, registered),
            })).collect();
        let verification = self.verification_data(state, &found.code);
        Some(json!({
            "remove_question": self.removal_question(state),
            "remove_anyway": im_app::recovery::REMOVE_ANYWAY,
            "name": row.title, "header": member_header(found),
            "alias": found.alias.as_deref().unwrap_or(""),
            "role": role_label(found.role), "verified": found.verified,
            "devices": found.devices, "actions": actions,
            "verification": verification,
            "notice": crate::views::composer::error_notice(state,
                self.view),
        }))
    }

    /// The question of a removal that waits for its second press.
    fn removal_question(&self, state: &AppState) -> Option<String> {
        let (asked, text) = state.removal_question(self.view)?;
        (Some(&asked) == self.member.as_ref()).then_some(text)
    }

    fn command(
        &mut self,
        code: u32,
        text: &str,
        state: &AppState,
    ) -> Option<Action> {
        if self.invitation.is_some() {
            return self.invitation_command(code, text, state);
        }
        if self.creation.is_some() {
            return self.creation_command(code, text, state);
        }
        if self.group.is_some() && code >= 50 {
            return self.group_command(code, text, state);
        }
        if code == 13 {
            self.verification = None;
            return matches!(&state.view_in(self.view).panel,
                Panel::Verify { chat, member, .. }
                if chat == &self.chat && member == &self.member)
            .then_some(Action::ClosePanel);
        }
        // Cancel on the question before a removal
        if code == 14 {
            return self
                .removal_question(state)
                .map(|_| Action::ClosePanel);
        }
        if code == 12 {
            return self.verifying(state).then_some(Action::ConfirmVerify);
        }
        if self.member.is_none() {
            if self.group.is_some() {
                return None;
            }
            return self.direct_command(code, text, state);
        }
        let found = self.found(state)?;
        let chat = state.active_chat_of(self.view)?;
        let row = row(found);
        let action = member_menu(chat, &row)
            .into_iter()
            .find(|a| crate::views::member_menu::code(*a) == code)?;
        if access_block(
            &row,
            action,
            chat_balance(&state.snapshot.gateways, chat),
            chat_registered(&state.snapshot.gateways, chat),
        )
        .is_some()
        {
            return None;
        }
        let member = self.member.clone()?;
        Some(match action {
            MemberAction::Verify => {
                self.verification = Some(found.code.clone());
                Action::ShowVerifyMember(member)
            }
            MemberAction::SetAlias => {
                let text = text.trim();
                Action::AliasOf(
                    member,
                    (!text.is_empty()).then(|| text.to_owned()),
                )
            }
            MemberAction::RemoveAlias => Action::AliasOf(member, None),
            MemberAction::Role(role) => Action::SetRoleOf(member, role),
            MemberAction::Remove => Action::RemoveMember(member),
            MemberAction::AskAccess => Action::AskAccessOf(member),
            MemberAction::OfferAccess => Action::OfferAccessOf(member),
            MemberAction::More => return None,
        })
    }
}

impl Root {
    pub fn phone_participant_open(
        &mut self,
        source: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        if self.participant.is_some()
            || self.phase != Seen::Open
            || self.flow.shows()
        {
            if let Some(shell) = &self.chats {
                let form = shell.read(cx).new_chat.clone();
                form.update(cx, |f, _| {
                    if f.native_invitation == Some(source) {
                        f.native_invitation = None;
                    }
                });
            }
            return 0;
        }
        let Some(shell) = self.chats.clone() else { return 0 };
        let form = shell.read(cx).new_chat.clone();
        if form.read(cx).native_invitation == Some(source) {
            let view = shell.read(cx).view;
            let access = form.read(cx).native_invitation_access;
            form.update(cx, |f, _| f.native_invitation = None);
            let mut target = NativeParticipant::new_invitation(view);
            target.invitation = Some(access);
            let token = target.token;
            self.participant = Some(target);
            shell.update(cx, |shell, cx| {
                shell.feed.update(cx, |feed, cx| {
                    feed.cover_native(true, cx);
                });
                shell.dismiss_keyboard(window, cx);
            });
            cx.notify();
            return token;
        }
        let creation = shell.read(cx).new_chat.read(cx).native_creation
            == Some(source);
        if creation {
            let view = shell.read(cx).view;
            shell
                .read(cx)
                .new_chat
                .clone()
                .update(cx, |form, _| form.native_creation = None);
            self.participant = Some(NativeParticipant::new_creation(view));
            let token = self.participant.as_ref().unwrap().token;
            shell.update(cx, |shell, cx| {
                shell
                    .feed
                    .update(cx, |feed, cx| feed.cover_native(true, cx));
                shell.dismiss_keyboard(window, cx);
            });
            cx.notify();
            return token;
        }
        let (direct, member, view, keyboard) = {
            let shell = shell.read(cx);
            let direct =
                shell.native_info.as_ref().is_some_and(|(token, id)| {
                    *token == source
                        && shell.native_info_allowed(window, cx)
                        && self
                            .bridge
                            .read(cx)
                            .session
                            .state
                            .active_chat_of(shell.view)
                            .is_some_and(|chat| &chat.id == id)
                });
            let member = shell
                .feed
                .read(cx)
                .native_member_identity(source)
                .or_else(|| {
                    shell.info.read(cx).native_member_identity(source)
                });
            (
                direct,
                member,
                shell.view,
                shell.composer.read(cx).native.focused,
            )
        };
        let state = &self.bridge.read(cx).session.state;
        let target = if direct {
            match state.active_chat_of(view).map(|c| c.kind) {
                Some(GroupKind::Group) => {
                    NativeParticipant::new_group(state, view, keyboard)
                }
                _ => NativeParticipant::new_direct(state, view, keyboard),
            }
        } else {
            if self.phone_member_menu(source, window, cx).is_none() {
                return 0;
            }
            member.and_then(|member| {
                NativeParticipant::new(state, view, member, keyboard)
            })
        };
        let Some(target) = target else { return 0 };
        let token = target.token;
        if direct {
            shell.update(cx, |shell, _| shell.native_info = None);
        } else {
            self.phone_member_action(source, Some(0), window, cx);
        }
        self.participant = Some(target);
        shell.update(cx, |shell, cx| {
            shell.feed.update(cx, |feed, cx| feed.cover_native(true, cx));
            shell.dismiss_keyboard(window, cx);
        });
        cx.notify();
        token
    }

    pub fn phone_participant_snapshot(
        &self,
        token: u64,
        cx: &App,
    ) -> Option<String> {
        if self.phase != Seen::Open || self.flow.shows() {
            return None;
        }
        let target = self.participant.as_ref()?;
        if target.token != token {
            return None;
        }
        let mut value =
            target.snapshot(&self.bridge.read(cx).session.state)?;
        value["dark"] = json!(cx.theme().mode.is_dark());
        Some(value.to_string())
    }

    pub fn phone_participant_action(
        &mut self,
        token: u64,
        code: u32,
        text: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.phase != Seen::Open || self.flow.shows() {
            return false;
        }
        let Some(target) = self
            .participant
            .as_mut()
            .filter(|target| target.token == token)
        else {
            return false;
        };
        let Some(action) = target.command(
            code,
            text,
            &self.bridge.read(cx).session.state,
        ) else {
            return false;
        };
        let view = target.view;
        let output_chat =
            if target.creation.is_some() && matches!(code, 101 | 102) {
                target
                    .created_chat(&self.bridge.read(cx).session.state)
                    .map(|c| c.id.clone())
            } else {
                (target.group.is_some() && matches!(code, 52 | 53))
                    .then(|| target.chat.clone())
            };
        if target.group.is_some() && code == 66 {
            self.bridge.update(cx, |bridge, _| {
                bridge.session.state.dismiss_invitation_output(token);
            });
        }
        if output_chat.is_some() {
            crate::views::perform_in(
                &self.bridge,
                view,
                Action::ClosePanel,
                cx,
            );
        }
        crate::views::perform_in(&self.bridge, view, action, cx);
        if let Some(chat) = output_chat {
            self.bridge.update(cx, |bridge, _| {
                if bridge.session.state.action_pending() {
                    bridge
                        .session
                        .state
                        .bind_invitation_output(token, view, chat);
                }
            });
        }
        if code == 12 {
            crate::views::perform_in(
                &self.bridge,
                view,
                Action::ClosePanel,
                cx,
            );
        }
        cx.notify();
        true
    }

    pub fn phone_participant_close(
        &mut self,
        token: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.participant.as_ref().is_some_and(|t| t.token == token) {
            return;
        }
        let mut target = self.participant.take().unwrap();
        self.bridge.update(cx, |bridge, _| {
            target.dismiss_output(&mut bridge.session.state);
            if target.creation.is_some() {
                bridge.session.state.cancel_group_auto_open(target.view);
            }
        });
        let state = &self.bridge.read(cx).session.state;
        let same_chat = state
            .active_chat_of(target.view)
            .is_some_and(|chat| chat.id == target.chat);
        let cancel = target.command(13, "", state).or_else(|| {
            (target.group.is_some()
                && matches!(
                    state.view_in(target.view).panel,
                    Panel::Invitation(_)
                ))
            .then_some(Action::ClosePanel)
        });
        // with no question left, the next plain alert is a first press
        let cancel = cancel.or_else(|| {
            let question = state.removal_question(target.view);
            question.map(|_| Action::ClosePanel)
        });
        if let Some(action) = cancel {
            crate::views::perform_in(
                &self.bridge,
                target.view,
                action,
                cx,
            );
        }
        if let Some(shell) = &self.chats {
            let feed = shell.read(cx).feed.clone();
            feed.update(cx, |feed, cx| feed.cover_native(false, cx));
        }
        if self.phase == Seen::Open
            && !self.flow.shows()
            && same_chat
            && !self.bridge.read(cx).session.is_locking()
        {
            if let Some(shell) = &self.chats {
                shell.update(cx, |shell, cx| {
                    if shell.info.read(cx).open {
                        let focus =
                            shell.info.read(cx).group.focus.clone();
                        focus.focus(window, cx);
                    } else {
                        shell.feed.update(cx, |feed, cx| {
                            feed.read_after_native(window, cx)
                        });
                        if target.keyboard {
                            shell.focus_composer_keyboard(window, cx);
                        } else {
                            shell.focus_default(window, cx);
                        }
                    }
                });
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{gateway, group, member, state};
    use im_core::group::{Rights, Role};

    fn fixture() -> (AppState, NativeParticipant) {
        let mut chat = group("g", "Team", Rights::ALL);
        chat.role = Some(Role::Owner);
        chat.gateway = "gw".into();
        let mut peer = member(2, "Amy");
        peer.code = "0123 4567 89ab cdef".into();
        let id = peer.id.clone();
        chat.members.push(peer);
        let mut state = state(vec![chat]);
        state.snapshot.gateways.push(gateway(1, "gw"));
        state.dispatch(Action::SelectChat("g".into()));
        let target =
            NativeParticipant::new(&state, ViewId::MAIN, id, true)
                .unwrap();
        (state, target)
    }

    #[test]
    fn participant_screen_binds_chat_and_member_not_source_bounds() {
        let (mut state, target) = fixture();
        assert!(target.snapshot(&state).is_some());
        state.snapshot.chats[0].members[0].alias = Some("A".into());
        let json = target.snapshot(&state).unwrap();
        assert_eq!(json["alias"], "A");
        state.snapshot.chats[0].id = "other".into();
        assert!(target.snapshot(&state).is_none());
    }

    #[test]
    fn a_native_removal_in_an_unproved_group_asks_first() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].unproved = Some("Dave".into());
        assert!(
            target.snapshot(&state).unwrap()["remove_question"].is_null()
        );
        assert!(target.command(14, "", &state).is_none(), "no question");
        let remove = target.command(8, "", &state).unwrap();
        assert!(state.dispatch(remove).is_empty());
        let json = target.snapshot(&state).unwrap();
        let text = im_app::recovery::unproved_text("Dave");
        assert_eq!(json["remove_question"], text);
        assert_eq!(json["remove_anyway"], im_app::recovery::REMOVE_ANYWAY);
        // a cancel ends it, and the next removal asks again
        let cancel = target.command(14, "", &state).unwrap();
        state.dispatch(cancel);
        assert!(
            target.snapshot(&state).unwrap()["remove_question"].is_null()
        );
        for commands in [0, 1] {
            let remove = target.command(8, "", &state).unwrap();
            assert_eq!(state.dispatch(remove).len(), commands);
        }
    }

    #[test]
    fn a_native_chat_carries_its_return_line() {
        use im_core::client::ReturnState;
        let (mut state, _) = fixture();
        let chat = &mut state.snapshot.chats[0];
        chat.restored = true;
        chat.returning = Some(ReturnState::Waiting);
        let line = im_app::recovery::return_line(chat).unwrap();
        let group =
            NativeParticipant::new_group(&state, ViewId::MAIN, true)
                .unwrap();
        let json = group.snapshot(&state).unwrap();
        assert_eq!(json["group_info"]["return_line"], line);
        let first = &json["group_info"]["sections"][0]["rows"][0];
        assert!(first["detail"].as_str().unwrap().contains(&line));
        state.snapshot.chats[0].kind = GroupKind::Direct;
        let direct =
            NativeParticipant::new_direct(&state, ViewId::MAIN, true)
                .unwrap();
        let json = direct.snapshot(&state).unwrap();
        assert_eq!(json["return_line"], line);
        let header = json["header"].as_array().unwrap();
        assert!(header.contains(&serde_json::json!(line)));
        let goes = im_app::state::RETURNING_GOES;
        assert_eq!(json["remove_message"], goes);
        state.snapshot.chats[0].returning = None;
        let json = direct.snapshot(&state).unwrap();
        assert!(json["return_line"].is_null());
        assert_eq!(json["header"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn participant_screen_alias_and_roles_recheck_current_permissions() {
        let (mut state, mut target) = fixture();
        assert!(matches!(target.command(2, " Amy B ", &state),
            Some(Action::AliasOf(_, Some(text))) if text == "Amy B"));
        assert!(matches!(
            target.command(2, " ", &state),
            Some(Action::AliasOf(_, None))
        ));
        assert!(matches!(
            target.command(8, "", &state),
            Some(Action::RemoveMember(_))
        ));
        state.snapshot.chats[0].rights = Rights(0);
        assert!(target.command(8, "", &state).is_none());
        assert!(target.command(4, "", &state).is_none());
        assert!(target.snapshot(&state).is_some());
    }

    #[test]
    fn participant_screen_access_keeps_disabled_reason() {
        let (mut state, mut target) = fixture();
        state.snapshot.gateways[0].invite_balance = Some((0, 0));
        assert!(target.command(10, "", &state).is_none());
        let json = target.snapshot(&state).unwrap();
        let actions = json["actions"].as_array().unwrap();
        assert!(actions
            .iter()
            .any(|a| a["code"] == 10 && a["reason"].is_string()));
    }

    #[test]
    fn participant_screen_verification_rejects_changed_code() {
        let (mut state, mut target) = fixture();
        let open = target.command(1, "", &state).unwrap();
        state.dispatch(open);
        assert!(matches!(
            target.command(12, "", &state),
            Some(Action::ConfirmVerify)
        ));
        state.snapshot.chats[0].members[0].code = "ffff".into();
        assert!(target.command(12, "", &state).is_none());
        let json = target.snapshot(&state).unwrap();
        assert!(json["verification"].is_null());
    }

    #[test]
    fn participant_screen_cleans_verification_after_member_leaves() {
        let (mut state, mut target) = fixture();
        state.dispatch(target.command(1, "", &state).unwrap());
        state.snapshot.chats[0].members.clear();
        assert!(matches!(
            target.command(13, "", &state),
            Some(Action::ClosePanel)
        ));
        state.dispatch(Action::ClosePanel);
        assert!(target.command(13, "", &state).is_none());
    }

    #[test]
    fn participant_screen_rejects_locked_profile() {
        let (mut state, mut target) = fixture();
        state.phase = im_app::state::Phase::Locked { first: false };
        assert!(target.snapshot(&state).is_none());
        assert!(target.command(2, "A", &state).is_none());
    }

    #[test]
    fn participant_screen_rejects_departed_and_own_member() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].members[0].own = true;
        assert!(target.snapshot(&state).is_none());
        assert!(target.command(2, "wrong", &state).is_none());
        state.snapshot.chats[0].members.clear();
        assert!(target.command(8, "", &state).is_none());
    }
}
