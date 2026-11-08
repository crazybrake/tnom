//! One durable attempt to join a group. Each step is saved before the
//! next network call, so a retry, a restart, or another code of the
//! same group goes on with the same member key, reply log, and request.

use super::state::*;
use super::{create_log, ChatId, Client, JoinProblem};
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

impl Client {
    /// Saves a new attempt with its member key, then goes on with it.
    pub(super) fn start_group_join(
        &mut self,
        code: &ContactCode,
    ) -> Result<ChatId> {
        let admission = code.admission.clone().ok_or_else(invalid)?;
        let id = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let (signer, credential, own) = new_identity(conn)?;
            let package =
                chat_crypto::key_package(conn, &signer, credential)?
                    .tls_serialize_detached()?;
            let mut chat = Chat::new(
                own,
                Stage::PreparingGroupJoin { expires_at: code.expires_at },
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
        if let Stage::PreparingGroupJoin { expires_at } = chat.stage {
            if expires_at <= now()? {
                return self.end_join(id, None);
            }
            let (reply, _) =
                create_log(self.mailbox.as_mut(), &state.enrollment)?;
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
        let posted = self.mailbox.request(Operation::PostJoin {
            join_box: pending.join_box.clone(),
            write: pending.write.clone(),
            request,
        });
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
                let chat = &mut state.chats[index];
                chat.stage = Stage::Closed;
                chat.pending_join = None;
            }
            state.save(conn)
        })?;
        problem.map_or(Ok(()), |problem| Err(problem.into()))
    }
}
