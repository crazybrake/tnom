//! Message deletion. The author or a member with `delete` erases a text
//! for all members, and the server removes its ciphertext.

use super::group::GroupProblem;
use super::state::*;
use super::{transfer, ChatId, Client, ClientProblem, Delivery};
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
            if chat.lost {
                lost_delete(&mut state, index, message)?;
                return state.save(conn);
            }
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

/// A deletion in a lost chat. A failed text never left, so it goes
/// without a trace; everything else is refused.
fn lost_delete(
    state: &mut State,
    index: usize,
    message: &str,
) -> Result<()> {
    let chat = &state.chats[index];
    let failed = chat.messages.iter().position(|m| {
        m.id == message
            && m.outgoing
            && m.seq.is_none()
            && m.delivery == Delivery::Failed
            && !m.deleted
    });
    let Some(position) = failed else {
        return Err(
            ClientProblem(transfer::lost_problem(state, chat)).into()
        );
    };
    let mut removed = state.chats[index].messages.remove(position);
    std::sync::Arc::make_mut(&mut removed).text.zeroize();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{Delivery, Problem};
    use im_wire::Fixed;

    fn lost_chat(
        delivery: Delivery,
        outgoing: bool,
        seq: Option<u64>,
    ) -> State {
        let mut state =
            transfer::tests::primary_state(&MemberId(Fixed([1; 32])));
        let mut chat =
            Chat::new(MemberId(Fixed([1; 32])), Stage::Ready, 0).unwrap();
        chat.lost = true;
        chat.messages.push(History {
            id: "m".to_owned(),
            outgoing,
            text: "hi".to_owned(),
            timestamp: 0,
            delivery,
            sender: None,
            seq,
            record_token: None,
            deleted: false,
            event: None,
        });
        state.chats.push(chat);
        state
    }

    #[test]
    fn a_failed_text_goes_in_a_lost_chat() {
        let mut state = lost_chat(Delivery::Failed, true, None);
        lost_delete(&mut state, 0, "m").unwrap();
        assert!(state.chats[0].messages.is_empty());
    }

    #[test]
    fn other_messages_stay_in_a_lost_chat() {
        let cases = [
            (Delivery::Queued, true, None),
            (Delivery::Failed, false, None),
            (Delivery::Failed, true, Some(3)),
        ];
        for (delivery, outgoing, seq) in cases {
            let mut state = lost_chat(delivery, outgoing, seq);
            let error = lost_delete(&mut state, 0, "m").unwrap_err();
            let problem =
                error.downcast_ref::<ClientProblem>().map(|p| p.0);
            assert_eq!(problem, Some(Problem::Lost));
            assert_eq!(state.chats[0].messages.len(), 1);
        }
    }
}
