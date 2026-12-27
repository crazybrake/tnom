//! Native Info for a direct chat, using existing chat commands.

use super::NativeParticipant;
use crate::model::members::{
    chat_balance, chat_registered, direct_access, MemberAction,
};
use im_app::{action::Action, state::AppState, view::ViewId};
use im_core::client::{AppearanceField, Setup, Verification};
use im_core::group::GroupKind;
use serde_json::{json, Value};

impl NativeParticipant {
    pub(super) fn new_direct(
        state: &AppState,
        view: ViewId,
        keyboard: bool,
    ) -> Option<Self> {
        let chat = state.active_chat_of(view)?;
        if !matches!(state.phase, im_app::state::Phase::Open)
            || chat.kind != GroupKind::Direct
            || chat.saved
        {
            return None;
        }
        Some(Self {
            token: crate::mobile::native_menu_token(),
            chat: chat.id.clone(),
            member: None,
            group: None,
            view,
            keyboard,
            verification: None,
            creation: None,
            invitation: None,
        })
    }

    pub(super) fn direct_snapshot(
        &self,
        state: &AppState,
    ) -> Option<Value> {
        let chat = self.bound_chat(state)?;
        let mut actions = vec![
            json!({"code": 2, "title": "Chat name", "reason": null}),
            json!({"code": 1, "title": "Verify", "reason":
                (chat.setup != Setup::Ready).then_some(
                    crate::model::banners::WAITING_FOR_PEER)}),
            json!({"code": 40, "title": "Appearance", "reason": null}),
            json!({"code": 8, "title": "Delete chat", "reason":
                state.leave_pending(&chat.id)
                    .then_some("Deletion is in progress")}),
        ];
        if let Some((action, reason)) = direct_access(
            chat,
            chat_balance(&state.snapshot.gateways, chat),
            chat_registered(&state.snapshot.gateways, chat),
        ) {
            actions.push(json!({"code":
                crate::views::member_menu::code(action),
                "title": action.label(), "reason": reason}));
        }
        let mut appearance = Vec::new();
        let chosen = state.appearance.chosen(Some(&chat.id));
        for (base, field) in [
            (100, AppearanceField::Background),
            (200, AppearanceField::Circle),
        ] {
            let colors: Vec<_> = std::iter::once(("Default", None))
                .chain(crate::views::appearance::PALETTE.into_iter()
                    .map(|(name, color)| (name, Some(color))))
                .enumerate().map(|(index, (name, color))| json!({
                    "code": base + index, "title": name, "color": color,
                    "selected": chosen.get(field) == color,
                })).collect();
            appearance.push(colors);
        }
        let server = im_app::text::chat_gateway(&state.snapshot, chat)
            .map(|gateway| {
                let (address, invitations) =
                    crate::views::info::phone_server_details(gateway);
                json!({"address": address, "invitations": invitations})
            });
        let identity = if chat.setup == Setup::Pending {
            "Waiting for connection"
        } else {
            match chat.verification {
                Verification::Verified => "Verified",
                Verification::Unverified => "Not verified",
                Verification::KeyChanged => "Identity changed",
            }
        };
        let name = im_app::text::clean_text(&chat.label);
        let devices_note =
            im_app::onboard::all_devices_note(&state.snapshot.devices);
        let line = im_app::recovery::return_line(chat);
        let header: Vec<_> =
            [Some(&name), line.as_ref()].into_iter().flatten().collect();
        Some(json!({
            "direct": true, "title": "Info", "name": name,
            "return_line": line, "header": header, "alias": name,
            "editor_title": "Chat name",
            "editor_help": "Only on this device. Leave empty to restore \
                the default name.",
            "role": "", "verified":
                chat.verification == Verification::Verified,
            "identity": identity, "identity_changed":
                chat.verification == Verification::KeyChanged,
            "server": server, "appearance": appearance,
            "actions": actions, "verification": self.verification_data(
                state, &chat.verification_code),
            "remove_message": if chat.restored {
                im_app::state::restored_goes(chat).to_owned()
            } else {
                format!("The chat and its history go from this device. \
                    The other person sees that you left, and cannot \
                    write to you in this chat again.{devices_note}")
            },
            "notice": crate::views::composer::error_notice(state,
                self.view),
        }))
    }

    pub(super) fn direct_command(
        &mut self,
        code: u32,
        text: &str,
        state: &AppState,
    ) -> Option<Action> {
        let chat = self.bound_chat(state)?;
        Some(match code {
            1 if chat.setup == Setup::Ready => {
                self.verification = Some(chat.verification_code.clone());
                Action::ShowVerify(None)
            }
            2 => Action::Rename(text.trim().to_owned()),
            8 if !state.leave_pending(&chat.id) => {
                Action::Leave { confirmed: true }
            }
            9 | 10 => {
                let (action, reason) = direct_access(
                    chat,
                    chat_balance(&state.snapshot.gateways, chat),
                    chat_registered(&state.snapshot.gateways, chat),
                )?;
                if reason.is_some()
                    || crate::views::member_menu::code(action) != code
                {
                    return None;
                }
                let id = chat.peer_access.as_ref()?.id.clone();
                if action == MemberAction::OfferAccess {
                    Action::OfferAccessOf(id)
                } else {
                    Action::AskAccessOf(id)
                }
            }
            40 => Action::LoadAppearance,
            100..=108 | 200..=208 => {
                let (index, field) = if code < 200 {
                    (code - 100, AppearanceField::Background)
                } else {
                    (code - 200, AppearanceField::Circle)
                };
                let color = if index == 0 {
                    None
                } else {
                    Some(
                        crate::views::appearance::PALETTE
                            [index as usize - 1]
                            .1,
                    )
                };
                Action::SetAppearance(
                    Some(self.chat.clone()),
                    field,
                    color,
                )
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{chat, gateway, state};

    fn fixture() -> (AppState, NativeParticipant) {
        let mut c = chat("d", "Ann");
        c.gateway = "gw".into();
        let mut state = state(vec![c]);
        state.snapshot.gateways.push(gateway(1, "gw"));
        state.dispatch(Action::SelectChat("d".into()));
        let target =
            NativeParticipant::new_direct(&state, ViewId::MAIN, true)
                .unwrap();
        (state, target)
    }

    #[test]
    fn direct_info_waits_then_verifies_the_current_identity() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].setup = Setup::Pending;
        assert!(target.command(1, "", &state).is_none());
        let pending = target.snapshot(&state).unwrap();
        assert!(pending["actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["code"] == 1 && a["reason"].is_string()));
        state.snapshot.chats[0].setup = Setup::Ready;
        state.snapshot.chats[0].verification = Verification::KeyChanged;
        assert_eq!(
            target.snapshot(&state).unwrap()["identity_changed"],
            true
        );
        state.dispatch(target.command(1, "", &state).unwrap());
        assert!(matches!(
            target.command(12, "", &state),
            Some(Action::ConfirmVerify)
        ));
        state.snapshot.chats[0].setup = Setup::Pending;
        assert!(target.command(12, "", &state).is_none());
        state.snapshot.chats[0].setup = Setup::Ready;
        state.snapshot.chats[0].verification_code = "changed".into();
        assert!(target.command(12, "", &state).is_none());
    }

    #[test]
    fn direct_info_keeps_rename_delete_and_local_colors() {
        let (state, mut target) = fixture();
        assert!(matches!(target.command(2, " Ann B ", &state),
            Some(Action::Rename(name)) if name == "Ann B"));
        assert!(matches!(
            target.command(8, "", &state),
            Some(Action::Leave { confirmed: true })
        ));
        assert!(matches!(target.command(100, "", &state),
            Some(Action::SetAppearance(Some(chat),
                AppearanceField::Background, None)) if chat == "d"));
        assert!(matches!(target.command(202, "", &state),
            Some(Action::SetAppearance(Some(chat),
                AppearanceField::Circle, Some(0x1d4ed8))) if chat == "d"));
        assert!(target.command(109, "", &state).is_none());
        let json = target.snapshot(&state).unwrap();
        assert!(json["direct"].as_bool().unwrap());
        assert_eq!(json["server"]["address"], "gw");
    }

    #[test]
    fn direct_info_rechecks_access_permission_and_peer() {
        use im_core::{client::PeerAccess, group::MemberId};
        use im_wire::Fixed;
        let (mut state, mut target) = fixture();
        let peer = MemberId(Fixed([9; 32]));
        state.snapshot.chats[0].peer_access =
            Some(PeerAccess { id: peer.clone(), access: true });
        assert!(matches!(target.command(10, "", &state),
            Some(Action::OfferAccessOf(id)) if id == peer));
        state.snapshot.chats[0].peer_access.as_mut().unwrap().access =
            false;
        assert!(target.command(10, "", &state).is_none());
        let json = target.snapshot(&state).unwrap();
        assert!(json["actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["code"] == 10 && a["reason"].is_string()));
        state.snapshot.chats[0].peer_access.as_mut().unwrap().access =
            true;
        state.snapshot.chats[0].can_create = false;
        assert!(target.command(10, "", &state).is_none());
        assert!(matches!(target.command(9, "", &state),
            Some(Action::AskAccessOf(id)) if id == peer));
        state.snapshot.chats[0].peer_access = None;
        assert!(target.command(9, "", &state).is_none());
    }

    #[test]
    fn direct_info_rejects_other_chats_saved_and_wrong_kind() {
        let (mut state, mut target) = fixture();
        state.snapshot.chats[0].saved = true;
        assert!(target.snapshot(&state).is_none());
        assert!(target.command(8, "", &state).is_none());
        state.snapshot.chats[0].saved = false;
        state.snapshot.chats[0].kind = GroupKind::Group;
        assert!(target.snapshot(&state).is_none());
        state.snapshot.chats[0].kind = GroupKind::Direct;
        state.snapshot.chats[0].id = "other".into();
        assert!(target.command(2, "wrong", &state).is_none());
    }
}
