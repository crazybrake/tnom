//! The native group creation session, bound to a view and server key.
use super::NativeParticipant;
use im_app::{
    action::Action,
    state::{AppState, Panel},
    view::ViewId,
};
use im_core::{
    client::{ChatView, ServerKey},
    group::{valid_title, GroupKind},
};
use serde_json::{json, Value};

pub(super) struct Creation {
    submitted: bool,
}
impl NativeParticipant {
    pub(super) fn new_creation(view: ViewId) -> Self {
        Self {
            token: crate::mobile::native_menu_token(),
            chat: String::new(),
            member: None,
            group: None,
            creation: Some(Creation { submitted: false }),
            invitation: None,
            view,
            keyboard: false,
            verification: None,
        }
    }
    pub(super) fn created_chat<'a>(
        &self,
        state: &'a AppState,
    ) -> Option<&'a ChatView> {
        if !self.creation.as_ref()?.submitted {
            return None;
        }
        let Ok(id) =
            state.view_in(self.view).group_creation_result.as_ref()?
        else {
            return None;
        };
        state
            .snapshot
            .chats
            .iter()
            .find(|c| &c.id == id && c.kind == GroupKind::Group)
    }
    pub(super) fn creation_snapshot(
        &self,
        state: &AppState,
    ) -> Option<Value> {
        if !matches!(state.phase, im_app::state::Phase::Open) {
            return None;
        }
        let chat = self.created_chat(state);
        let servers: Vec<_> = state.snapshot.gateways.iter().map(|g| json!({
            "id": g.key, "name": im_app::text::clean_text(g.display_name()),
            "endpoint": im_app::text::clean_text(&g.endpoint), "alias": g.alias,
            "remove_problem": g.remove_problem, "reason": im_app::servers::creation_problem(g),
            "available": g.can_create
        })).collect();
        let error = if self.creation.as_ref()?.submitted {
            state
                .view_in(self.view)
                .group_creation_result
                .as_ref()
                .and_then(|r| r.as_ref().err())
                .copied()
        } else {
            None
        };
        let invitation = match (&state.view_in(self.view).panel, chat) {
            (Panel::Invitation(code), Some(chat))
                if state
                    .active_chat_of(self.view)
                    .is_some_and(|c| c.id == chat.id) =>
            {
                Some(code.as_str())
            }
            _ => None,
        };
        Some(
            json!({"creation": {"last_server": state.last_group_server, "servers": servers,
            "created": chat.map(|c| &c.id), "title": chat.map(|c| &c.title),
            "busy": state.action_pending(), "pending": self.creation.as_ref()?.submitted && state.group_creation_pending(),
            "error": error, "notice": crate::views::composer::error_notice(state, self.view), "invitation": invitation}}),
        )
    }
    pub(super) fn creation_command(
        &mut self,
        code: u32,
        text: &str,
        state: &AppState,
    ) -> Option<Action> {
        if !matches!(state.phase, im_app::state::Phase::Open)
            || state.action_pending()
        {
            return None;
        }
        match code {
            100 if self.created_chat(state).is_none()
                && !state.group_creation_pending() =>
            {
                let input: Value = serde_json::from_str(text).ok()?;
                let key: ServerKey =
                    input["server"].as_str()?.parse().ok()?;
                let server = state
                    .snapshot
                    .gateways
                    .iter()
                    .find(|g| g.key == key)?;
                let title = input["title"].as_str()?.trim();
                if !valid_title(title)
                    || im_app::servers::creation_problem(server).is_some()
                {
                    return None;
                }
                self.creation.as_mut()?.submitted = true;
                Some(Action::CreateGroupAt(key, title.to_owned()))
            }
            101 | 102 => {
                let chat = self.created_chat(state)?;
                if state.active_chat_of(self.view)?.id != chat.id
                    || crate::model::chat_menu::group_invite_block(chat)
                        .is_some()
                {
                    return None;
                }
                Some(if code == 101 {
                    Action::Invite
                } else {
                    Action::Link {
                        uses: im_app::commands::LINK_USES,
                        days: im_app::commands::LINK_DAYS,
                    }
                })
            }
            103 => {
                let input: Value = serde_json::from_str(text).ok()?;
                let key: ServerKey =
                    input["server"].as_str()?.parse().ok()?;
                state.snapshot.gateways.iter().find(|g| g.key == key)?;
                let alias = input["alias"].as_str()?.trim();
                if !alias.is_empty() && !valid_title(alias) {
                    return None;
                }
                Some(Action::SetServerAlias(
                    key,
                    (!alias.is_empty()).then(|| alias.to_owned()),
                ))
            }
            104 => Some(Action::SelectChat(
                self.created_chat(state)?.id.clone(),
            )),
            105 => {
                let key: ServerKey = text.parse().ok()?;
                state
                    .snapshot
                    .gateways
                    .iter()
                    .find(|g| g.key == key && g.can_create)?;
                Some(Action::RememberGroupServer(key))
            }
            106 => {
                let key: ServerKey = text.parse().ok()?;
                state.snapshot.gateways.iter().find(|g| {
                    g.key == key && g.remove_problem.is_none()
                })?;
                Some(Action::RemoveServer(key))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::{gateway, group, state};
    use im_app::worker::{Command, Event};
    use im_core::group::Rights;
    fn key(n: u8) -> ServerKey {
        ServerKey([n; 32])
    }
    fn payload(n: u8) -> String {
        json!({"server": key(n), "title": "Team"}).to_string()
    }

    #[test]
    fn creation_requires_an_explicit_available_server_and_keeps_its_view()
    {
        let mut state = state(vec![]);
        state.snapshot.gateways =
            vec![gateway(1, "one"), gateway(2, "two")];
        let mut target = NativeParticipant::new_creation(ViewId::MAIN);
        assert!(target
            .creation_command(100, r#"{"title":"Team"}"#, &state)
            .is_none());
        assert!(target
            .creation_command(100, &payload(9), &state)
            .is_none());
        let action =
            target.creation_command(100, &payload(2), &state).unwrap();
        assert!(
            matches!(state.dispatch(action).as_slice(), [Command::CreateGroupAt(server, title)] if *server == key(2) && title == "Team")
        );
        assert!(target
            .creation_command(100, &payload(1), &state)
            .is_none());
        state.apply(Event::GroupCreationFailed("Try again"));
        assert_eq!(
            target.creation_snapshot(&state).unwrap()["creation"]["error"],
            "Try again"
        );
        assert!(target
            .creation_command(100, &payload(2), &state)
            .is_some());
    }
    #[test]
    fn creation_ignores_old_results_and_binds_invites_to_its_created_group(
    ) {
        let mut state = state(vec![group("new", "Team", Rights::ALL)]);
        state.snapshot.gateways = vec![gateway(1, "one")];
        state.dispatch(Action::SelectChat("new".into()));
        let mut target = NativeParticipant::new_creation(ViewId::MAIN);
        assert!(target.created_chat(&state).is_none());
        assert!(target.creation_command(101, "", &state).is_none());
        let action =
            target.creation_command(100, &payload(1), &state).unwrap();
        state.dispatch(action);
        state.apply(Event::Created("new".into(), state.snapshot.clone()));
        assert!(matches!(
            target.creation_command(101, "", &state),
            Some(Action::Invite)
        ));
        assert!(
            matches!(target.creation_command(104, "", &state), Some(Action::SelectChat(id)) if id == "new")
        );
        state.dispatch(Action::Unselect);
        assert!(target.creation_command(101, "", &state).is_none());
    }
    #[test]
    fn alias_action_uses_the_pinned_key_and_trims_the_display_name() {
        let mut state = state(vec![]);
        state.snapshot.gateways = vec![gateway(2, "two")];
        let mut target = NativeParticipant::new_creation(ViewId::MAIN);
        let text =
            json!({"server": key(2), "alias": " Friends "}).to_string();
        assert!(
            matches!(target.creation_command(103, &text, &state), Some(Action::SetServerAlias(server, Some(name))) if server == key(2) && name == "Friends")
        );
        let bad =
            json!({"server": key(2), "alias": "bad\nname"}).to_string();
        assert!(target.creation_command(103, &bad, &state).is_none());
    }
    #[test]
    fn remembering_a_server_does_not_finish_a_pending_group_creation() {
        let mut state = state(vec![]);
        state.snapshot.gateways =
            vec![gateway(1, "one"), gateway(2, "two")];
        let mut target = NativeParticipant::new_creation(ViewId::MAIN);
        let action = target
            .creation_command(105, &key(2).to_string(), &state)
            .unwrap();
        assert!(
            matches!(state.dispatch(action).as_slice(), [Command::RememberGroupServer(server)] if *server == key(2))
        );
        assert_eq!(state.last_group_server, Some(key(2)));
        assert_eq!(
            target.creation_snapshot(&state).unwrap()["creation"]
                ["last_server"],
            key(2).to_string()
        );
        let action =
            target.creation_command(100, &payload(2), &state).unwrap();
        state.dispatch(action);
        state.apply(Event::GroupServerSaved(key(2), Ok(())));
        assert!(state.group_creation_pending());
        assert!(state.action_pending());
    }
    #[test]
    fn a_reused_storage_slot_cannot_retarget_a_removed_server_selection() {
        let mut state = state(vec![]);
        let mut protected = gateway(1, "one");
        protected.remove_problem =
            Some("Device setup or sync uses this server");
        state.snapshot.gateways = vec![protected, gateway(2, "two")];
        let mut target = NativeParticipant::new_creation(ViewId::MAIN);
        assert!(target
            .creation_command(106, &key(1).to_string(), &state)
            .is_none());
        state.dispatch(Action::RememberGroupServer(key(2)));
        let action = target
            .creation_command(106, &key(2).to_string(), &state)
            .unwrap();
        assert!(
            matches!(state.dispatch(action).as_slice(), [Command::RemoveServer(server)] if *server == key(2))
        );
        let mut snapshot = state.snapshot.clone();
        snapshot.gateways.retain(|g| g.key != key(2));
        state.apply(Event::ServerRemoved(key(2), snapshot));
        assert_eq!(state.last_group_server, None);
        let mut replacement = gateway(2, "different server");
        replacement.key = key(3);
        state.snapshot.gateways.push(replacement);
        assert!(target
            .creation_command(100, &payload(2), &state)
            .is_none());
        assert!(target
            .creation_command(105, &key(2).to_string(), &state)
            .is_none());
        assert!(target
            .creation_command(106, &key(2).to_string(), &state)
            .is_none());
        assert!(target
            .creation_command(100, &payload(3), &state)
            .is_some());
    }
}
