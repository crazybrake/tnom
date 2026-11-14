//! One durable attempt to join a group. Each step is saved before the
//! next network call, so a retry, a restart, or another code of the
//! same group goes on with the same member key, reply log, and request.

use super::state::*;
use super::{create_log, ChatId, Client, GatewayId, JoinProblem};
use crate::chat_crypto;
use crate::group::contact::{seal_request, ContactCode, JoinRequest};
use crate::group::{new_identity, GroupKind};
use crate::mailbox::ServiceError;
use anyhow::{anyhow, Result};
use im_wire::{Blob, Code, Fixed, Operation, Reply, Token};
use tls_codec::Serialize as _;

/// The chat of a group that the profile is in or waits for. A closed
/// chat (a removal, an end of waiting) does not count.
pub(super) fn existing(state: &State, group_id: &Token) -> Option<ChatId> {
    state
        .chats
        .iter()
        .filter(|chat| !matches!(chat.stage, Stage::Closed))
        .find(|chat| {
            chat.group.as_deref() == Some(group_id.0.as_slice())
                || chat
                    .pending_join
                    .as_ref()
                    .is_some_and(|pending| pending.group_id == *group_id)
        })
        .map(|chat| chat.id.clone())
}

/// A creator answers until its code expires; after one more day, a
/// joiner stops waiting. An attempt with no reply log yet stops at the
/// expiry of its code.
pub(super) const WELCOME_WAIT: u64 = 24 * 60 * 60;

pub(super) fn waiting_is_over(stage: &Stage, now: u64) -> bool {
    match stage {
        Stage::Joining { expires_at, .. } => {
            expires_at.saturating_add(WELCOME_WAIT) <= now
        }
        Stage::PreparingGroupJoin { expires_at } => *expires_at <= now,
        _ => false,
    }
}

/// Ends a waiting chat. The invitation secret, the key package, and the
/// request go with the attempt, so a closed chat keeps no secret of the
/// join box.
pub(super) fn close_attempt(chat: &mut Chat) {
    chat.stage = Stage::Closed;
    chat.pending_join = None;
}

impl Client {
    /// Saves a new attempt on the gateway of its code with its member
    /// key, then goes on with it.
    pub(super) fn start_group_join(
        &mut self,
        code: &ContactCode,
        gateway: GatewayId,
    ) -> Result<ChatId> {
        let admission = code.admission.clone().ok_or_else(invalid)?;
        let id = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let (signer, credential, own) = new_identity(conn)?;
            let package = chat_crypto::key_package(
                conn,
                &signer,
                credential,
                openmls::prelude::Extensions::empty(),
            )?
            .tls_serialize_detached()?;
            let mut chat = Chat::new(
                own,
                Stage::PreparingGroupJoin { expires_at: code.expires_at },
                gateway,
            )?;
            chat.kind = GroupKind::Group;
            chat.label = code.title.clone();
            chat.pending_join = Some(PendingJoin {
                group_id: admission.group_id.clone(),
                kind: admission.kind,
                join_box: code.join_box.clone(),
                write: code.write.clone(),
                secret: Fixed(*code.secret),
                package: Blob::new(package)?,
                request: None,
                posted: Posted::No,
            });
            let id = chat.id.clone();
            state.chats.push(chat);
            state.save(conn)?;
            Ok(id)
        })?;
        self.resume_join(&id)?;
        Ok(id)
    }

    /// Makes the reply log and the request, if they are missing, and
    /// posts the saved request until the server has it. A network error
    /// keeps the attempt for the next sync.
    pub(super) fn resume_join(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        if chat.pending_join.is_none() {
            return Ok(());
        }
        // A post that keeps failing (a full box) must not keep the
        // attempt waiting past its time.
        if waiting_is_over(&chat.stage, now()?) {
            return self.end_join(id, None);
        }
        if let Stage::PreparingGroupJoin { expires_at } = chat.stage {
            let (reply, _) = create_log(
                self.mailboxes.get(&state, chat.gateway)?,
                state.enrollment(chat.gateway)?,
            )?;
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let index = state.chat_index(id)?;
                let chat = &mut state.chats[index];
                // Another call may have made the log first.
                if !matches!(chat.stage, Stage::PreparingGroupJoin { .. })
                {
                    return Ok(());
                }
                let pending =
                    chat.pending_join.as_mut().ok_or_else(invalid)?;
                let request = seal_request(
                    &pending.secret.0,
                    &JoinRequest {
                        key_package: pending.package.data().to_vec(),
                        reply: reply.clone(),
                    },
                )?;
                pending.request = Some(Blob::new(request)?);
                chat.stage = Stage::Joining {
                    reply,
                    expires_at,
                    group: true,
                    expected: Some(pending.group_id.clone()),
                };
                state.save(conn)
            })?;
        }
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let Some(pending) = state.chats[index].pending_join.clone() else {
            return Ok(());
        };
        let Some(request) = pending.request.clone() else {
            return Ok(());
        };
        if pending.posted == Posted::Yes {
            return Ok(());
        }
        // A stop during the post leaves "unknown": the server may have
        // the request, and a closed box then does not end the attempt.
        self.set_posted(id, Posted::Unknown)?;
        let gateway = state.chats[index].gateway;
        let posted = self.mailboxes.get(&state, gateway)?.request(
            Operation::PostJoin {
                join_box: pending.join_box.clone(),
                write: pending.write.clone(),
                request,
            },
        );
        let code = match &posted {
            Ok(Reply::Posted { .. }) => {
                return self.set_posted(id, Posted::Yes)
            }
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error) => {
                error.downcast_ref::<ServiceError>().map(|e| e.0)
            }
        };
        let refused = match code {
            Some(Code::Closed) => JoinProblem::Expired,
            Some(Code::Unauthorized) => JoinProblem::Invalid,
            _ => return posted.map(|_| ()),
        };
        if pending.posted == Posted::No {
            // The first post was refused, so the server has nothing.
            return self.end_join(id, Some(refused));
        }
        // An earlier post may be stored: wait for the welcome until the
        // code expires.
        self.set_posted(id, Posted::Yes)
    }

    fn set_posted(&mut self, id: &str, posted: Posted) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            if let Some(pending) = state.chats[index].pending_join.as_mut()
            {
                pending.posted = posted;
            }
            state.save(conn)
        })
    }

    /// Ends an attempt. A refused first post deletes the chat, because
    /// nothing waits for it; an expired attempt closes it.
    fn end_join(
        &mut self,
        id: &str,
        problem: Option<JoinProblem>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            if problem.is_some() {
                state.chats.remove(index);
            } else {
                close_attempt(&mut state.chats[index]);
            }
            state.save(conn)
        })?;
        problem.map_or(Ok(()), |problem| Err(problem.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{InviteKind, LogRef, MemberId};

    fn reply() -> LogRef {
        LogRef {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            write: Fixed([3; 32]),
        }
    }

    #[test]
    fn a_waiting_attempt_ends_after_its_wait_also_with_no_post() {
        let joining = Stage::Joining {
            reply: reply(),
            expires_at: 100,
            group: true,
            expected: None,
        };
        assert!(!waiting_is_over(&joining, 100));
        assert!(waiting_is_over(&joining, 100 + WELCOME_WAIT));
        let preparing = Stage::PreparingGroupJoin { expires_at: 100 };
        assert!(!waiting_is_over(&preparing, 99));
        assert!(waiting_is_over(&preparing, 100));
        assert!(!waiting_is_over(&Stage::Ready, u64::MAX));
    }

    #[test]
    fn a_closed_attempt_keeps_no_secret() -> Result<()> {
        let mut chat = Chat::new(
            MemberId(Fixed([4; 32])),
            Stage::PreparingGroupJoin { expires_at: 1 },
            0,
        )?;
        chat.pending_join = Some(PendingJoin {
            group_id: Fixed([5; 32]),
            kind: InviteKind::Link,
            join_box: Fixed([6; 32]),
            write: Fixed([7; 32]),
            secret: Fixed([8; 32]),
            package: Blob::new(vec![9])?,
            request: None,
            posted: Posted::Unknown,
        });
        close_attempt(&mut chat);
        assert!(matches!(chat.stage, Stage::Closed));
        assert!(chat.pending_join.is_none());
        Ok(())
    }
}
