//! View-bound invitation output, independent of generic action results.
use super::*;
use crate::view::PersonalInvitation;
use im_core::client::{NewDirect, ServerKey};

impl AppState {
    pub fn personal_invitation_pending(&self) -> bool {
        self.personal_invitation_pending.is_some()
    }

    pub(super) fn create_personal_invitation(
        &mut self,
        request: u64,
        server: ServerKey,
        new: NewDirect,
        with_access: bool,
    ) -> Vec<Command> {
        if request == 0
            || !matches!(self.phase, Phase::Open)
            || self.personal_invitation_pending.is_some()
            || self.action_pending
        {
            return Vec::new();
        }
        let problem = self
            .snapshot
            .gateways
            .iter()
            .find(|g| g.key == server)
            .map_or(
                Some("The selected server is no longer available"),
                |g| {
                    if with_access {
                        crate::servers::invitation_problem(g)
                    } else {
                        crate::servers::creation_problem(g)
                    }
                },
            );
        let valid = im_core::group::valid_title(new.name.trim())
            && new.note.as_ref().is_none_or(|note| {
                im_core::group::extension::valid_own_name(note.trim())
            });
        let problem =
            problem.or((!valid).then_some("Check the name and note"));
        self.cur_mut().personal_invitation = Some(PersonalInvitation {
            request,
            visible: true,
            pending: problem.is_none(),
            code: None,
            error: problem,
        });
        if problem.is_some() {
            return Vec::new();
        }
        let view = self.current;
        self.cur_mut().auto_select = false;
        self.personal_invitation_pending = Some((view, request));
        vec![Command::CreatePersonalInvitation {
            view,
            request,
            server,
            new,
            with_access,
        }]
    }

    pub(super) fn dismiss_personal_invitation(&mut self, request: u64) {
        let Some(output) = self
            .cur_mut()
            .personal_invitation
            .as_mut()
            .filter(|p| p.request == request)
        else {
            return;
        };
        output.visible = false;
        output.code = None;
        if !output.pending {
            self.cur_mut().personal_invitation = None;
        }
    }

    pub(super) fn finish_personal_invitation(
        &mut self,
        view: ViewId,
        request: u64,
        result: Result<(Zeroizing<String>, Snapshot), &'static str>,
    ) {
        if self.personal_invitation_pending != Some((view, request))
            || !matches!(self.phase, Phase::Open)
        {
            return;
        }
        self.personal_invitation_pending = None;
        let result = result.map(|(code, snapshot)| {
            let selection: Vec<_> = self
                .views
                .iter_mut()
                .map(|(id, v)| {
                    let auto = v.auto_select;
                    v.auto_select = false;
                    (*id, auto)
                })
                .collect();
            self.adopt(snapshot);
            for (id, auto) in selection {
                if let Some(v) = self.views.get_mut(&id) {
                    v.auto_select = auto;
                }
            }
            code
        });
        let Some(target) = self.views.get_mut(&view) else { return };
        let Some(output) = target
            .personal_invitation
            .as_mut()
            .filter(|p| p.request == request)
        else {
            return;
        };
        if !output.visible {
            target.personal_invitation = None;
            return;
        }
        output.pending = false;
        match result {
            Ok(code) => {
                output.code = Some(code);
                output.error = None;
            }
            Err(error) => {
                output.code = None;
                output.error = Some(error);
            }
        }
    }
}
