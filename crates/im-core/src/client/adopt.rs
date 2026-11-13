//! A device that made a chat brings the primary into it. It gives
//! the root key to the primary, takes its key package, and adds it
//! with one add commit. There is no pause: it is one add.

use super::state::*;
use super::transfer::{
    chat_of, chat_offer, commit_add, reads_only, transferable, Secret,
    SelfApp, EVENT_VERSION,
};
use super::Client;
use crate::{chat_crypto, group::load_signer};
use anyhow::Result;
use rusqlite::Connection;

/// The event that gives the root key of a chat to the primary.
pub(super) fn root_event(
    conn: &Connection,
    chat: &Chat,
) -> Result<SelfApp> {
    let signer = load_signer(conn, &chat.own)?;
    Ok(SelfApp::Root {
        version: EVENT_VERSION,
        chat: Box::new(chat_offer(chat)?),
        secret: Secret::new(chat_crypto::raw_private(&signer)?),
    })
}

/// A device that is not the primary gives the root of each chat that
/// it made to the primary, once.
pub(super) fn queue_roots(
    conn: &Connection,
    state: &mut State,
) -> Result<()> {
    let Some(own) = &state.own else { return Ok(()) };
    let Some(list) = &own.devices else { return Ok(()) };
    if own.gid.is_none() || list.primary == own.leaf {
        return Ok(());
    }
    let mut events = Vec::new();
    let mut adopts = Vec::new();
    for chat in state.chats.iter() {
        let Some(gid) = chat.group.clone() else { continue };
        if !transferable(chat)
            || chat.leaf.is_some()
            || own.adopts.iter().any(|a| a.gid == gid)
        {
            continue;
        }
        events.push(root_event(conn, chat)?);
        adopts.push(Adopt {
            gid,
            step: AdoptStep::RootSent,
            package: None,
        });
    }
    let own = state.own.as_mut().ok_or_else(invalid)?;
    own.outbox.extend(events);
    own.adopts.extend(adopts);
    Ok(())
}

/// Adds the primary to each chat whose package is here.
fn advance(conn: &Connection, state: &mut State) -> Result<()> {
    let Some(own) = &state.own else { return Ok(()) };
    let Some(primary) = own.devices.as_ref().map(|d| d.primary.clone())
    else {
        return Ok(());
    };
    if primary == own.leaf {
        return Ok(());
    }
    let mut adopts = own.adopts.clone();
    // A deleted chat ends its adopt.
    adopts.retain(|a| chat_of(state, &a.gid).is_some());
    for adopt in &mut adopts {
        let index = chat_of(state, &adopt.gid).ok_or_else(invalid)?;
        let chat = &state.chats[index];
        let pending = chat
            .pending_commit
            .as_ref()
            .and_then(|pending| pending.device.as_ref());
        match (adopt.step, adopt.package.clone()) {
            // Another commit took the epoch, so the add goes again.
            (AdoptStep::Committing, Some(_))
                if pending != Some(&primary) =>
            {
                adopt.step = AdoptStep::RootSent;
            }
            (AdoptStep::RootSent, Some(package))
                if chat.pending_commit.is_none()
                    && chat.candidate.is_none()
                    && chat.rotation.is_none()
                    && chat.ready()
                    && !reads_only(chat)
                    && devices_ready(conn, chat)? =>
            {
                if commit_add(
                    conn,
                    &mut state.chats[index],
                    &primary,
                    &package,
                )? {
                    adopt.step = AdoptStep::Committing;
                } else {
                    // The primary cannot join this chat.
                    adopt.step = AdoptStep::Done;
                    adopt.package = None;
                }
            }
            _ => {}
        }
    }
    let own = state.own.as_mut().ok_or_else(invalid)?;
    own.adopts = adopts;
    Ok(())
}

impl Client {
    /// The adopt part of sync on a device that is not the primary.
    pub(super) fn advance_adopts(&mut self) -> Result<()> {
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(()) };
        let is_primary =
            own.devices.as_ref().is_none_or(|d| d.primary == own.leaf);
        if is_primary {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            queue_roots(conn, &mut state)?;
            advance(conn, &mut state)?;
            state.save(conn)
        })
    }
}
