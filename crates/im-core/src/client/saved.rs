//! Saved messages: a local chat of each own device with the notes of the
//! person to self. A note goes to the other own devices as a self event,
//! and so does its delete; the chat has no log and no peer. The chat
//! comes at its first use: an open, a note, or a moved history.

use super::state::{now, token, Chat, History, Stage, State};
use super::transfer::{SelfApp, EVENT_VERSION};
use super::{ChatId, Client, Delivery, MessageId};
use anyhow::{anyhow, ensure, Result};
use im_wire::MAX_TEXT;
use zeroize::Zeroize;

/// The name of the chat on each screen.
pub(super) const SAVED_LABEL: &str = "Saved messages";

/// The most bytes of the JSON of a note event: under a record, with room
/// for the seal of the self group.
const MAX_NOTE_JSON: usize = im_wire::MAX_ENVELOPE - 8 * 1024;

// A note whose event fits a record; control characters grow six times
// in JSON.
fn fits(text: &str) -> bool {
    let event = SelfApp::Note {
        version: EVENT_VERSION,
        id: "0".repeat(64),
        text: text.to_owned(),
        at: u64::MAX,
    };
    serde_json::to_vec(&event)
        .is_ok_and(|json| json.len() <= MAX_NOTE_JSON)
}

/// The index of the saved chat.
pub(super) fn saved_index(state: &State) -> Option<usize> {
    state.chats.iter().position(|chat| chat.saved)
}

/// Adds the saved chat when the profile has a self group and no saved
/// chat yet. True when it changed the state.
pub(super) fn ensure_saved(state: &mut State) -> Result<bool> {
    let Some(own) = &state.own else { return Ok(false) };
    if own.gid.is_none() || saved_index(state).is_some() {
        return Ok(false);
    }
    let mut chat = Chat::new(own.leaf.clone(), Stage::Ready, own.gateway)?;
    chat.saved = true;
    state.chats.insert(0, chat);
    Ok(true)
}

fn note(id: String, text: String, at: u64, delivery: Delivery) -> History {
    History {
        id,
        outgoing: true,
        text,
        timestamp: at,
        delivery,
        sender: None,
        seq: None,
        record_token: None,
        deleted: false,
        event: None,
    }
}

/// A note of another own device.
pub(super) fn noted(state: &mut State, id: String, text: String, at: u64) {
    if text.len() > MAX_TEXT || ensure_saved(state).is_err() {
        return;
    }
    let Some(index) = saved_index(state) else { return };
    let chat = &mut state.chats[index];
    if chat.messages.iter().any(|m| m.id == id) {
        return;
    }
    chat.messages.push(note(id, text, at, Delivery::ServerAccepted));
}

/// The delete of a note on another own device.
pub(super) fn note_deleted(state: &mut State, id: &str) {
    let Some(index) = saved_index(state) else { return };
    let chat = &mut state.chats[index];
    if let Some(at) = chat.messages.iter().position(|m| m.id == id) {
        let entry = chat.messages.entry_mut(at);
        entry.text.zeroize();
        entry.deleted = true;
    }
}

/// The note of `id` is in the self log.
pub(super) fn note_sent(state: &mut State, id: &str) {
    let Some(index) = saved_index(state) else { return };
    let chat = &mut state.chats[index];
    let at = chat.messages.iter().position(|m| m.id == id);
    if let Some(at) =
        at.filter(|&at| chat.messages[at].delivery == Delivery::Queued)
    {
        chat.messages.entry_mut(at).delivery = Delivery::ServerAccepted;
    }
}

impl Client {
    /// The saved chat. A profile with no self group makes it first.
    pub fn saved_chat(&mut self) -> Result<ChatId> {
        if self.state()?.own.is_none() {
            self.create_self()?;
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if ensure_saved(&mut state)? {
                state.save(conn)?;
            }
            let index = saved_index(&state)
                .ok_or_else(|| anyhow!("no self group"))?;
            Ok(state.chats[index].id.clone())
        })
    }

    /// Writes a note. It waits in the self outbox when the network is
    /// down, as a chat text waits in the outbox.
    pub(super) fn send_note(&mut self, text: &str) -> Result<MessageId> {
        ensure!(text.len() <= MAX_TEXT && fits(text), "message limit");
        let id = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = saved_index(&state)
                .ok_or_else(|| anyhow!("no saved chat"))?;
            let id = token()?.encode();
            let at = now()?;
            let entry =
                note(id.clone(), text.to_owned(), at, Delivery::Queued);
            state.chats[index].messages.push(entry);
            state.chats[index].draft.clear();
            let own = state
                .own
                .as_mut()
                .ok_or_else(|| anyhow!("no self group"))?;
            own.outbox.push(SelfApp::Note {
                version: EVENT_VERSION,
                id: id.clone(),
                text: text.to_owned(),
                at,
            });
            state.save(conn)?;
            Ok(id)
        })?;
        // A failed flush leaves the note for the next pass.
        let _ = self.flush_self();
        Ok(id)
    }

    /// Deletes a note here and on the other own devices.
    pub(super) fn delete_note(&mut self, message: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            note_deleted(&mut state, message);
            let own = state
                .own
                .as_mut()
                .ok_or_else(|| anyhow!("no self group"))?;
            // A note that never left goes without a trace.
            own.outbox.retain(|app| {
                !matches!(app, SelfApp::Note { id, .. } if id == message)
            });
            own.outbox.push(SelfApp::NoteDeleted {
                version: EVENT_VERSION,
                id: message.to_owned(),
            });
            state.save(conn)
        })?;
        let _ = self.flush_self();
        Ok(())
    }
}

#[cfg(feature = "test-hooks")]
impl Client {
    /// Removes the first `count` notes here, as notes that this device
    /// never got.
    pub fn drop_saved_notes(&mut self, count: usize) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = saved_index(&state)
                .ok_or_else(|| anyhow!("no saved chat"))?;
            let messages = &mut state.chats[index].messages;
            for _ in 0..count.min(messages.len()) {
                messages.remove(0);
            }
            state.save(conn)
        })
    }
}
