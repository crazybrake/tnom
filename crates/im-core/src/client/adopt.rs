//! A device that made a chat brings the primary into it. It gives
//! the root key to the primary, takes its key package, and adds it
//! with one add commit. There is no pause: it is one add.

use super::state::*;
use super::transfer::{
    chat_of, chat_offer, commit_add, reads_only, transferable, Secret,
    SelfApp, EVENT_VERSION,
};
use super::Client;
use crate::{
    chat_crypto,
    group::{forget_signer, load_signer, MemberId},
};
use anyhow::Result;
use im_wire::Blob;
use rusqlite::Connection;

/// The event that gives the root key of a chat to the primary.
pub(super) fn root_event(
    conn: &Connection,
    state: &State,
    chat: &Chat,
) -> Result<SelfApp> {
    let signer = load_signer(conn, &chat.own)?;
    Ok(SelfApp::Root {
        version: EVENT_VERSION,
        chat: Box::new(chat_offer(conn, state, chat)?),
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
    for (index, chat) in state.chats.iter().enumerate() {
        let Some(gid) = chat.group.clone() else { continue };
        if !transferable(chat)
            || super::comeback::unproved(state, index)
            || chat.leaf.is_some()
            || own.adopts.iter().any(|a| a.gid == gid)
        {
            continue;
        }
        events.push(root_event(conn, state, chat)?);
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

/// Commits the change of the own leaf key to a new key with a link of
/// this number to the root, as the pending commit of the chat. False
/// when it must wait, for example while proposals wait in the group.
pub(super) fn commit_rekey(
    conn: &Connection,
    chat: &mut Chat,
    number: Option<u64>,
) -> Result<bool> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let root = load_signer(conn, &chat.own)?;
    let signer = load_signer(conn, chat.own_leaf())?;
    let made = chat_crypto::rekey_leaf(conn, &gid, &signer, &root, number);
    let (commit, leaf) = match made {
        Ok(made) => made,
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(_) => return Ok(false),
    };
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: None,
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: Some(leaf),
        returned: None,
        title: None,
    });
    Ok(true)
}

/// After the merge of the own rekey commit: this device signs with
/// the new leaf key, and the old key is erased in the same step. That
/// is the root key on the device that made the chat; the primary, which
/// came back into the chat, had a leaf key and keeps the root.
pub(super) fn rekeyed(
    conn: &Connection,
    state: &mut State,
    index: usize,
    leaf: MemberId,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let old = chat.leaf.replace(leaf);
    forget_signer(conn, old.as_ref().unwrap_or(&chat.own))?;
    if let Some(own) = state.own.as_mut() {
        for adopt in own.adopts.iter_mut().filter(|a| a.gid == gid) {
            adopt.step = AdoptStep::Done;
        }
    }
    Ok(())
}

/// Adds the primary to each chat whose package is here, and changes
/// the leaf key after the primary joined. A held rekey does not start.
fn advance(
    conn: &Connection,
    state: &mut State,
    hold: bool,
) -> Result<()> {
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
        // A departing chat sends nothing; its adopt waits for the delete.
        // A lost chat waits for its return, and one that came back for
        // the proof of its group.
        if chat.departing
            || chat.lost
            || super::comeback::unproved(state, index)
        {
            continue;
        }
        let pending = chat
            .pending_commit
            .as_ref()
            .and_then(|pending| pending.device.as_ref());
        let pending_rekey = chat
            .pending_commit
            .as_ref()
            .and_then(|pending| pending.rekey.as_ref());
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
            // The commit is gone, so the rekey goes again.
            (AdoptStep::Rekeying, _) if pending_rekey.is_none() => {
                adopt.step = AdoptStep::Confirmed;
            }
            // The primary holds the root, so the maker may rekey.
            (AdoptStep::Confirmed, _)
                if !hold
                    && chat.pending_commit.is_none()
                    && chat.candidate.is_none()
                    && chat.rotation.is_none()
                    && chat.ready()
                    && !reads_only(chat) =>
            {
                // The rekey writes a commit, so it stays out of the
                // match guard.
                let number = next_link_number(conn, chat, now()?)?;
                if commit_rekey(conn, &mut state.chats[index], number)? {
                    adopt.step = AdoptStep::Rekeying;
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
        #[cfg(feature = "test-hooks")]
        let hold = self.hold_rekey;
        #[cfg(not(feature = "test-hooks"))]
        let hold = false;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            queue_roots(conn, &mut state)?;
            advance(conn, &mut state, hold)?;
            state.save(conn)
        })
    }
}
