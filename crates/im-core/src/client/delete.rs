//! Message deletion. The author or a member with `delete` erases a text
//! for all members, and the server removes its ciphertext.

use super::group::GroupProblem;
use super::state::*;
use super::{transfer, ChatId, Client, ClientProblem};
use crate::group::{GroupKind, MemberId, Rights};
use crate::mailbox::ServiceError;
use anyhow::{anyhow, ensure, Result};
use im_wire::{Blob, Code, LogId, Operation, Reply, Token};
use zeroize::Zeroize;

/// Who asks for a deletion.
pub(super) enum Actor<'a> {
    Own,
    /// A group member, as MLS names it.
    Member(&'a MemberId),
    /// The peer of a direct chat.
    Peer,
}

fn has_delete(chat: &Chat, member: &MemberId) -> bool {
    chat.kind == GroupKind::Group
        && chat.group_state.as_ref().is_some_and(|group| {
            group.rights_of(member).has(Rights::DELETE)
        })
}

/// True when the actor may delete this message.
pub(super) fn allowed(
    chat: &Chat,
    message: &History,
    actor: Actor,
) -> bool {
    // A system line is not a message, and no record of it exists.
    if message.deleted || message.event.is_some() {
        return false;
    }
    match actor {
        Actor::Own => message.outgoing || has_delete(chat, &chat.own),
        Actor::Member(member) => {
            message.sender.as_ref() == Some(member)
                || has_delete(chat, member)
        }
        Actor::Peer => chat.kind == GroupKind::Direct && !message.outgoing,
    }
}

fn erase_text(message: &mut History) {
    message.text.zeroize();
    message.text.clear();
    message.deleted = true;
    message.record_token = None;
}

/// Applies a deletion record. A record for an unknown message, or from
/// an actor without the right, changes nothing.
pub(super) fn receive(chat: &mut Chat, message_id: &Token, actor: Actor) {
    let id = message_id.encode();
    let Some(index) = chat.messages.iter().position(|m| m.id == id) else {
        return;
    };
    if allowed(chat, &chat.messages[index], actor) {
        erase_text(chat.messages.entry_mut(index));
    }
}

fn message_token(id: &str) -> Result<Token> {
    serde_json::from_value(serde_json::Value::String(id.to_owned()))
        .map_err(|_| anyhow!("message missing"))
}

impl Client {
    /// Deletes a message for all members: the own vault erases the text
    /// first, then a deletion record and a server removal go out.
    pub fn delete_message(
        &mut self,
        id: ChatId,
        message: &str,
    ) -> Result<()> {
        if self.state()?.chats.iter().any(|c| c.id == id && c.saved) {
            return self.delete_note(message);
        }
        self.delete(id, message, true)
    }

    /// Deletes with no check of own rights, as a modified client would.
    #[cfg(feature = "test-hooks")]
    pub fn delete_message_unchecked(
        &mut self,
        id: ChatId,
        message: &str,
    ) -> Result<()> {
        self.delete(id, message, false)
    }

    fn delete(
        &mut self,
        id: ChatId,
        message: &str,
        check: bool,
    ) -> Result<()> {
        let message_id = message_token(message)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            // a lost chat sends nothing, so a deletion would wait for ever
            ensure!(
                !chat.lost,
                ClientProblem(transfer::lost_problem(&state))
            );
            ensure!(chat.ready(), "chat is not ready");
            let position = chat
                .messages
                .iter()
                .position(|m| m.id == message)
                .ok_or_else(|| anyhow!("message missing"))?;
            let entry = &chat.messages[position];
            ensure!(!entry.deleted, "message already deleted");
            ensure!(
                !check || allowed(chat, entry, Actor::Own),
                GroupProblem::NotAllowed
            );
            let queued = state.outbox.iter().position(|item| {
                item.chat == id
                    && matches!(&item.purpose,
                        Purpose::Text { message: m } if m == message)
            });
            if let (true, Some(queued)) = (entry.outgoing, queued) {
                // A text that never left the outbox goes without a trace.
                // After a sent append, the server can have it, so the
                // others still get the deletion.
                if !state.outbox.remove(queued).attempted {
                    let mut removed =
                        state.chats[index].messages.remove(position);
                    std::sync::Arc::make_mut(&mut removed).text.zeroize();
                    return state.save(conn);
                }
            }
            let chat = &state.chats[index];
            let entry = &chat.messages[position];
            if chat.kind == GroupKind::Group {
                ensure!(chat.writable, "chat is not ready");
            }
            let chain = (chat.kind == GroupKind::Group
                && !chat.chain_broken)
                .then(|| chat.chain.clone());
            let payload = seal(
                conn,
                chat,
                &App::Delete {
                    version: 1,
                    message_id,
                    seq: entry.seq,
                    chain,
                },
            )?;
            let token = if entry.outgoing {
                entry.record_token.clone().or_else(|| chat.manage.clone())
            } else {
                chat.manage.clone()
            };
            let erase = entry.seq.zip(token);
            erase_text(state.chats[index].messages.entry_mut(position));
            state.outbox.push(Outgoing {
                chat: id.clone(),
                payload,
                purpose: Purpose::Delete,
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
            if let Some((seq, token)) = erase {
                state.outbox.push(Outgoing {
                    chat: id.clone(),
                    payload: Blob::new(Vec::new())?,
                    purpose: Purpose::Erase { seq, token },
                    to: None,
                    record_hash: None,
                    attempted: false,
                    joiner: None,
                });
            }
            state.save(conn)
        })
    }

    /// Sends one server removal from the outbox. A record that is gone,
    /// or a token that no longer counts, ends the removal.
    pub(super) fn erase(
        &mut self,
        state: &State,
        position: usize,
        log: &LogId,
        seq: u64,
        token: &Token,
    ) -> Result<()> {
        let chat = state.chat_index(&state.outbox[position].chat)?;
        let gateway = state.chats[chat].gateway;
        let result = self.mailboxes.get(state, gateway)?.request(
            Operation::DeleteRecord {
                log: log.clone(),
                seq,
                token: token.clone(),
            },
        );
        match result {
            Ok(Reply::Done) => {}
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error)
                if matches!(
                    error.downcast_ref::<ServiceError>(),
                    Some(ServiceError(Code::Unauthorized | Code::Invalid))
                ) => {}
            Err(error) => return Err(error),
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            state.outbox.remove(position);
            state.save(conn)
        })
    }
}
