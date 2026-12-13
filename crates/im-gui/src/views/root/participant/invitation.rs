//! Personal invitation navigation, independent of an active chat.
use super::NativeParticipant;
use im_app::{
    action::Action,
    state::{AppState, Phase},
    view::ViewId,
};
use im_core::client::{NewDirect, ServerKey};
use serde_json::{json, Value};

impl NativeParticipant {
    pub(super) fn new_invitation(view: ViewId) -> Self {
        Self {
            token: crate::mobile::native_menu_token(),
            view,
            invitation: Some(false),
            creation: None,
            chat: String::new(),
            member: None,
            group: None,
            keyboard: false,
            verification: None,
        }
    }

    pub(super) fn invitation_snapshot(
        &self,
        state: &AppState,
    ) -> Option<Value> {
        if !matches!(state.phase, Phase::Open) {
            return None;
        }
        let output = state
            .view_in(self.view)
            .personal_invitation
            .as_ref()
            .filter(|o| o.request == self.token && o.visible);
        let servers: Vec<_> = state
            .snapshot
            .gateways
            .iter()
            .map(|g| {
                json!({"id":g.key,
                "name":im_app::text::clean_text(g.display_name()),
                "endpoint":im_app::text::clean_text(&g.endpoint),
                "available":im_app::servers::creation_problem(g).is_none(),
                "reason":im_app::servers::creation_problem(g),
                "access_reason":im_app::servers::invitation_problem(g)})
            })
            .collect();
        Some(json!({"personal_invitation": {
            "servers":servers, "with_access":self.invitation?,
            "busy":state.action_pending()
                || state.personal_invitation_pending(),
            "pending":output.is_some_and(|o| o.pending),
            "error":output.and_then(|o| o.error),
            "notice":output.and_then(|o| o.error),
            "invitation":output.and_then(|o| o.code.as_ref())
                .map(|s| s.as_str()),
        }}))
    }

    pub(super) fn invitation_command(
        &self,
        code: u32,
        text: &str,
        state: &AppState,
    ) -> Option<Action> {
        if code != 100
            || !matches!(state.phase, Phase::Open)
            || state.action_pending()
            || state.personal_invitation_pending()
        {
            return None;
        }
        if state
            .view_in(self.view)
            .personal_invitation
            .as_ref()
            .is_some_and(|o| o.request == self.token && o.code.is_some())
        {
            return None;
        }
        let input: Value = serde_json::from_str(text).ok()?;
        let server: ServerKey = input["server"].as_str()?.parse().ok()?;
        let selected =
            state.snapshot.gateways.iter().find(|g| g.key == server)?;
        let with_access = input["with_access"].as_bool()?;
        let problem = if with_access {
            im_app::servers::invitation_problem(selected)
        } else {
            im_app::servers::creation_problem(selected)
        };
        if problem.is_some() {
            return None;
        }
        let name = input["name"].as_str()?.trim();
        let note = input["note"].as_str()?.trim();
        if !im_core::group::valid_title(name)
            || (!note.is_empty()
                && !im_core::group::extension::valid_own_name(note))
        {
            return None;
        }
        Some(Action::CreatePersonalInvitation {
            request: self.token,
            server,
            with_access,
            new: NewDirect {
                name: name.into(),
                note: (!note.is_empty()).then(|| note.to_owned()),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::NativeParticipant;
    use crate::model::fixtures::{gateway, state};
    use im_app::{action::Action, view::ViewId, worker::Event};
    use serde_json::json;

    #[test]
    fn native_invitation_opens_without_an_active_chat() {
        let state = state(Vec::new());
        let target = NativeParticipant::new_invitation(ViewId::MAIN);
        assert!(target.snapshot(&state).unwrap()["personal_invitation"]
            .is_object());
    }

    #[test]
    fn native_invitation_requires_an_eligible_server() {
        let mut state = state(Vec::new());
        let mut target = NativeParticipant::new_invitation(ViewId::MAIN);
        let key = gateway(1, "One").key;
        let input = json!({"server":key, "name":"Friend", "note":"",
            "with_access":false})
        .to_string();
        assert!(target.command(100, &input, &state).is_none());
        state.snapshot.gateways.push(gateway(1, "One"));
        assert!(matches!(target.command(100, &input, &state),
            Some(Action::CreatePersonalInvitation { server, .. })
            if server == key));
        state.snapshot.gateways[0].invite_balance = Some((0, 0));
        let input = json!({"server":key, "name":"Friend", "note":"",
            "with_access":true})
        .to_string();
        assert!(target.command(100, &input, &state).is_none());
    }

    #[test]
    fn native_invitation_drops_stale_output() {
        let mut state = state(Vec::new());
        state.snapshot.gateways.push(gateway(1, "One"));
        let mut first = NativeParticipant::new_invitation(ViewId::MAIN);
        let key = state.snapshot.gateways[0].key;
        let input = json!({"server":key, "name":"Friend", "note":"",
            "with_access":false})
        .to_string();
        let action = first.command(100, &input, &state).unwrap();
        state.dispatch(action);
        let snapshot = state.snapshot.clone();
        state.apply(Event::PersonalInvitationReady(
            ViewId::MAIN,
            first.token,
            "synthetic code".to_owned().into(),
            snapshot,
        ));
        assert_eq!(
            first.snapshot(&state).unwrap()["personal_invitation"]
                ["invitation"],
            "synthetic code"
        );
        assert!(first.command(100, &input, &state).is_none());
        first.dismiss_output(&mut state);
        let next = NativeParticipant::new_invitation(ViewId::MAIN);
        assert!(next.snapshot(&state).unwrap()["personal_invitation"]
            ["invitation"]
            .is_null());
    }
    #[test]
    fn native_invitation_waits_for_another_form_without_its_output() {
        let mut state = state(Vec::new());
        state.snapshot.gateways.push(gateway(1, "One"));
        let mut first = NativeParticipant::new_invitation(ViewId::MAIN);
        let input = json!({"server":state.snapshot.gateways[0].key,
            "name":"Friend", "note":"", "with_access":false})
        .to_string();
        state.dispatch(first.command(100, &input, &state).unwrap());
        first.dismiss_output(&mut state);
        let next = NativeParticipant::new_invitation(ViewId::MAIN);
        let data = next.snapshot(&state).unwrap();
        assert_eq!(data["personal_invitation"]["busy"], true);
        assert_eq!(data["personal_invitation"]["pending"], false);
        assert!(data["personal_invitation"]["invitation"].is_null());
    }
}
