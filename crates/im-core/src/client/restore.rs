//! The chats of an earlier backup in this profile: the read of an
//! archive into the vault, the views, and the way back into a live chat.

use super::backup::{ArchivePart, ArchivedChat};
use super::history_move::{chat_for, merge, self_gid, Part};
use super::state::{Chat, History, Stage, State};
use super::{message_view, names};
use super::{ChatId, ChatView, Client, Delivery, Setup, Verification};
use crate::backup::{FileError, Reader, RecoveryKey};
use crate::group::Rights;
use crate::vault::{
    random_bytes, record_delete_prefix, record_get, record_keys,
    record_put, Vault,
};
use anyhow::{anyhow, ensure, Result};
use im_wire::Blob;
use rusqlite::Connection;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;

/// The records of the restored chats: `restored/list`, and the history
/// of each chat in `restored/ID/NUMBER`.
pub(super) const RESTORED: &str = "restored/";
pub(super) const LIST: &str = "restored/list";
const CHUNK: usize = 256;

/// A chat of an earlier backup, as `restored/list` holds it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct RestoredChat {
    pub id: String,
    #[serde(flatten)]
    pub chat: ArchivedChat,
}

/// What a client keeps in memory of its restored chats.
pub(super) struct Restored {
    chats: Vec<RestoredChat>,
    pub(super) views: Vec<ChatView>,
}

pub(super) fn list(conn: &Connection) -> Result<Vec<RestoredChat>> {
    Ok(record_get(conn, LIST)?.unwrap_or_default())
}

fn prefix(id: &str) -> String {
    format!("{RESTORED}{id}/")
}

pub(super) fn history(
    conn: &Connection,
    id: &str,
) -> Result<Vec<History>> {
    let prefix = prefix(id);
    let mut entries = Vec::new();
    for number in 0..record_keys(conn, &prefix)?.len() {
        let chunk: Vec<History> =
            record_get(conn, &format!("{prefix}{number}"))?
                .ok_or_else(|| anyhow!("restored history missing"))?;
        entries.extend(chunk);
    }
    Ok(entries)
}

/// Removes restored chats; the last one takes the list with it.
fn forget(conn: &Connection, gone: &[&str]) -> Result<()> {
    for id in gone {
        record_delete_prefix(conn, &prefix(id))?;
    }
    let mut chats = list(conn)?;
    chats.retain(|one| !gone.contains(&one.id.as_str()));
    if chats.is_empty() {
        return record_delete_prefix(conn, RESTORED);
    }
    record_put(conn, LIST, &chats)
}

/// Opens a part. A part of a later kind gives none; the part of a known
/// kind that does not decode is from a later version, as its seal is
/// good.
fn decode(plain: &[u8]) -> Result<Option<ArchivePart>, FileError> {
    if let Ok(part) = serde_json::from_slice(plain) {
        return Ok(Some(part));
    }
    let kinds: HashMap<String, IgnoredAny> =
        serde_json::from_slice(plain).map_err(|_| FileError::Newer)?;
    let known = ["manifest", "chat", "history", "keys"];
    if kinds.keys().any(|kind| known.contains(&kind.as_str())) {
        return Err(FileError::Newer);
    }
    Ok(None)
}

type Archived = Vec<(ArchivedChat, Vec<History>)>;

fn read(
    input: impl Read,
    key: &RecoveryKey,
) -> Result<Archived, FileError> {
    let mut chats: Archived = Vec::new();
    let mut manifest = false;
    for plain in Reader::new(input, &key.keys())? {
        match decode(&plain?)? {
            Some(ArchivePart::Manifest { .. }) => manifest = true,
            _ if !manifest => return Err(FileError::Damaged),
            Some(ArchivePart::Chat(chat)) => {
                chats.push((chat, Vec::new()));
            }
            Some(ArchivePart::History { gid, entries }) => {
                let (_, all) = chats
                    .iter_mut()
                    .rfind(|(chat, _)| chat.gid == gid)
                    .ok_or(FileError::Damaged)?;
                all.extend(entries);
            }
            // it only helps a return into the chats, not the history
            Some(ArchivePart::Keys(_)) | None => {}
        }
    }
    if !manifest {
        return Err(FileError::Damaged);
    }
    Ok(chats)
}

/// Puts the chats of an archive into the vault and gives their number.
/// The whole file is read first: a file that is not good changes
/// nothing. A second restore replaces the first one.
pub fn restore(
    vault: &mut Vault,
    input: impl Read,
    key: &RecoveryKey,
) -> Result<usize> {
    let chats = read(input, key)?;
    vault.transaction(|conn| {
        record_delete_prefix(conn, RESTORED)?;
        let mut list = Vec::new();
        for (chat, mut entries) in chats {
            let id = hex::encode(random_bytes::<16>()?);
            for entry in &mut entries {
                // no outbox holds this text any more
                if entry.delivery == Delivery::Queued {
                    entry.delivery = Delivery::Failed;
                }
            }
            for (number, chunk) in entries.chunks(CHUNK).enumerate() {
                let key = format!("{}{number}", prefix(&id));
                record_put(conn, &key, &chunk)?;
            }
            list.push(RestoredChat { id, chat });
        }
        record_put(conn, LIST, &list)?;
        Ok(list.len())
    })
}

/// The restored chats of a profile, also of one with no server yet.
pub fn restored_views(vault: &Vault) -> Result<Vec<ChatView>> {
    Ok(load(vault)?.views)
}

/// Removes a restored chat of a profile with no server yet, and gives
/// the chats that stay.
pub fn delete_restored(
    vault: &mut Vault,
    id: &ChatId,
) -> Result<Vec<ChatView>> {
    vault.transaction(|conn| forget(conn, &[id]))?;
    restored_views(vault)
}

fn load(vault: &Vault) -> Result<Restored> {
    vault.read(|conn| {
        let chats = list(conn)?;
        let views = chats
            .iter()
            .map(|one| view(one, &history(conn, &one.id)?))
            .collect::<Result<_>>()?;
        Ok(Restored { chats, views })
    })
}

fn view(one: &RestoredChat, entries: &[History]) -> Result<ChatView> {
    let from = &one.chat;
    // the names of the lines come from the same code as in a live chat
    let mut chat =
        Chat::new(from.own.clone(), Stage::Closed, Default::default())?;
    chat.kind = from.kind;
    chat.label = Some(from.label.clone());
    chat.peer.clone_from(&from.peer);
    chat.names.clone_from(&from.names);
    chat.own_names.clone_from(&from.own_names);
    chat.aliases.clone_from(&from.aliases);
    let messages = entries
        .iter()
        .map(|entry| super::MessageView {
            can_delete: false,
            ..message_view(&chat, entry, None)
        })
        .collect();
    Ok(ChatView {
        restored: true,
        saved: false,
        id: one.id.clone(),
        label: from.label.clone(),
        setup: Setup::Ready,
        verification: if from.verified {
            Verification::Verified
        } else {
            Verification::Unverified
        },
        verification_code: String::new(),
        messages,
        draft: String::new(),
        problem: None,
        unread: 0,
        first_unread: None,
        kind: from.kind,
        title: from.title.clone(),
        role: None,
        members: Vec::new(),
        requests: Vec::new(),
        request_code: None,
        invites: Vec::new(),
        rights: Rights(0),
        admin_rights: Rights(0),
        history_differs: false,
        own_name: names::own_name(&chat, &chat.own).map(str::to_owned),
        gateway: String::new(),
        can_create: false,
        asks: Vec::new(),
        peer_access: None,
        return_waits: Vec::new(),
    })
}

/// The group ID under which a restored chat is live in this state.
fn live(state: &State, chat: &ArchivedChat) -> Option<Blob> {
    // notes go to the saved chat of the new self group
    if chat.saved {
        return self_gid(state);
    }
    let index = chat_for(state, chat.gid.data())?;
    matches!(state.chats[index].stage, Stage::Ready)
        .then(|| chat.gid.clone())
}

impl Client {
    pub(super) fn restored(&self) -> Result<&Restored> {
        if self.restored.get().is_none() {
            let _ = self.restored.set(load(&self.vault)?);
        }
        self.restored.get().ok_or_else(|| anyhow!("no restored chats"))
    }

    /// Removes a restored chat from this device.
    pub fn remove_restored(&mut self, id: &ChatId) -> Result<()> {
        ensure!(self.is_restored(id)?, "unknown chat");
        self.vault.transaction(|conn| forget(conn, &[id]))?;
        self.restored.take();
        Ok(())
    }

    pub(super) fn is_restored(&self, id: &str) -> Result<bool> {
        Ok(self.restored()?.chats.iter().any(|one| one.id == id))
    }

    /// Moves the entries of each restored chat that is live again into
    /// the live chat. A history move from an own device goes first, as
    /// it counts places in the same list.
    pub(super) fn join_restored(&mut self) -> Result<()> {
        let state = self.state()?;
        let moving = state
            .own
            .as_ref()
            .and_then(|own| own.history_in.as_ref())
            .is_some_and(|history| !history.failed);
        let ready = |one: &RestoredChat| live(&state, &one.chat).is_some();
        if moving || !self.restored()?.chats.iter().any(ready) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chats = list(conn)?;
            let mut gone = Vec::new();
            for one in &chats {
                let Some(gid) = live(&state, &one.chat) else {
                    continue;
                };
                let entries = history(conn, &one.id)?;
                let part = Part { gid, entries, last: false };
                merge(&mut state, &mut Vec::new(), &part);
                gone.push(one.id.as_str());
            }
            forget(conn, &gone)?;
            state.save(conn)
        })?;
        self.restored.take();
        Ok(())
    }
}
