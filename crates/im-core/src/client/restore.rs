//! The chats of an earlier backup in this profile: the read of an
//! archive into the vault, the views, and the way back into a live chat.

use super::backup::{ArchivePart, ArchivedChat};
use super::comeback::{self, Returning};
use super::history_move::{chat_for, merge, self_gid, Part};
use super::key_copy::{KeyCopy, SealedCopy};
use super::state::{Chat, History, Stage, State, STATE};
use super::{backup_state, message_view, names};
use super::{ChatId, ChatView, Client, Delivery, Setup, Verification};
use crate::backup::{FileError, Reader, RecoveryKey};
use crate::group::Rights;
use crate::vault::{
    cached_get, cached_put, random_bytes, record_delete_prefix,
    record_get, record_keys, record_put, Vault,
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
/// The label of a chat that only the copy of the keys has.
const NO_LABEL: &str = "Chat";
/// True until the person closes the guide of the restore.
const GUIDE: &str = "return_guide";

/// A chat of an earlier backup, as `restored/list` holds it.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct RestoredChat {
    pub id: String,
    /// The time of the archive.
    #[serde(default)]
    pub at: u64,
    /// Only the copy of the keys has this chat. The row shows its return
    /// and tells nothing about the chat, and no archive takes it.
    #[serde(default)]
    pub empty: bool,
    #[serde(flatten)]
    pub chat: ArchivedChat,
}

/// What a client keeps in memory of its restored chats.
pub(super) struct Restored {
    chats: Vec<RestoredChat>,
    views: Vec<ChatView>,
}

impl Restored {
    /// The views, each with the state of the return into its chat.
    pub(super) fn views<'a>(
        &'a self,
        returning: &'a [Returning],
    ) -> impl Iterator<Item = ChatView> + 'a {
        self.chats.iter().zip(&self.views).map(|(one, view)| {
            let chat = &one.chat;
            let mut all = returning.iter();
            let back =
                all.find(|back| !chat.saved && back.gid == chat.gid);
            ChatView {
                returning: back.map(|back| back.state),
                ..view.clone()
            }
        })
    }
}

/// What a restore gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Restore {
    /// The chats with a history to read.
    pub chats: usize,
    /// The chats into which the client comes back by itself. A file with
    /// keys can have none: only saved messages, or each chat ended.
    pub returning: usize,
    /// The file made a profile that opens with no setup. False: the file
    /// has no keys of use, and the profile has no server yet.
    pub profile: bool,
}

pub(super) fn list(conn: &Connection) -> Result<Vec<RestoredChat>> {
    Ok(record_get(conn, LIST)?.unwrap_or_default())
}

/// The row of a returning chat that has no entry in the archive, so
/// that the person sees its return and can end it.
fn empty_row(back: &Returning, at: u64) -> Result<RestoredChat> {
    Ok(RestoredChat {
        id: hex::encode(random_bytes::<16>()?),
        at,
        empty: true,
        chat: ArchivedChat {
            gid: back.gid.clone(),
            saved: false,
            kind: back.kind,
            label: NO_LABEL.to_owned(),
            title: String::new(),
            own: back.root.clone(),
            peer: back.peer.clone(),
            names: Vec::new(),
            own_names: Vec::new(),
            aliases: Vec::new(),
            members: Vec::new(),
            verified: false,
            checked: Vec::new(),
        },
    })
}

/// The restored chat of a group ID, if the archive has its entry.
pub(super) fn archived(
    conn: &Connection,
    gid: &Blob,
) -> Result<Option<RestoredChat>> {
    let mut all = list(conn)?.into_iter();
    Ok(all
        .find(|one| !one.empty && !one.chat.saved && one.chat.gid == *gid))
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

/// The content of an archive.
struct Archived {
    made_at: u64,
    chats: Vec<(ArchivedChat, Vec<History>)>,
    keys: Option<SealedCopy>,
}

fn read(
    input: impl Read,
    key: &RecoveryKey,
) -> Result<Archived, FileError> {
    let mut chats: Vec<(ArchivedChat, Vec<History>)> = Vec::new();
    let mut manifest = None;
    let mut keys = None;
    for plain in Reader::new(input, &key.keys())? {
        match decode(&plain?)? {
            Some(ArchivePart::Manifest { made_at, .. }) => {
                manifest = Some(made_at);
            }
            _ if manifest.is_none() => return Err(FileError::Damaged),
            Some(ArchivePart::Chat(chat)) => {
                chats.push((*chat, Vec::new()));
            }
            Some(ArchivePart::History { gid, entries }) => {
                let (_, all) = chats
                    .iter_mut()
                    .rfind(|(chat, _)| chat.gid == gid)
                    .ok_or(FileError::Damaged)?;
                all.extend(entries);
            }
            Some(ArchivePart::Keys(copy)) => keys = Some(copy),
            None => {}
        }
    }
    let made_at = manifest.ok_or(FileError::Damaged)?;
    Ok(Archived { made_at, chats, keys })
}

/// Puts the chats of an archive into the vault. With a copy of the keys
/// it also makes the profile, whose client then comes back into the
/// chats by itself. The whole file is read first, and one transaction
/// writes all of it: a file that is not good changes nothing. A profile
/// with a server is refused; without one, a second restore replaces the
/// first one.
pub fn restore(
    vault: &mut Vault,
    input: impl Read,
    key: &RecoveryKey,
) -> Result<Restore> {
    let Archived { made_at, chats, keys } = read(input, key)?;
    let copy = keys.map(|sealed| open_copy(sealed, key)).transpose()?;
    vault.transaction(|conn| {
        let old = record_get::<State>(conn, STATE)?;
        let new = old.is_none_or(|old| old.unfinished().unwrap_or(false));
        ensure!(new, "a restore needs a new profile");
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
            list.push(RestoredChat {
                id,
                at: made_at,
                empty: false,
                chat,
            });
        }
        let chats = list.len();
        let (mut returning, mut profile) = (0, false);
        if let Some((sealed, copy)) = copy {
            let keep_old = copy.keep_old;
            let state = comeback::state_of(conn, copy)?;
            // servers with no access and no chat are no profile
            if !state.unfinished()? {
                state.save(conn)?;
                profile = true;
                let keys = key.keys();
                backup_state::restored(
                    conn, &state, keys, sealed, keep_old,
                )?;
                returning = state.returning.len();
                for back in &state.returning {
                    let same = |one: &RestoredChat| {
                        !one.chat.saved && one.chat.gid == back.gid
                    };
                    if !list.iter().any(same) {
                        list.push(empty_row(back, made_at)?);
                    }
                }
            }
        }
        if returning > 0 {
            record_put(conn, GUIDE, &true)?;
        }
        record_put(conn, LIST, &list)?;
        Ok(Restore { chats, returning, profile })
    })
}

/// Opens the copy of the keys of a file. The words opened the file, so a
/// copy that they do not open is damaged.
fn open_copy(
    sealed: SealedCopy,
    key: &RecoveryKey,
) -> Result<(SealedCopy, KeyCopy), FileError> {
    let copy = sealed.open(&key.keys()).map_err(|error| match error {
        FileError::Newer => error,
        _ => FileError::Damaged,
    })?;
    Ok((sealed, copy))
}

/// The restored chats of a profile, also of one with no server yet.
pub fn restored_views(vault: &Vault) -> Result<Vec<ChatView>> {
    let state = vault.get::<State>(STATE)?;
    let returning = state.map(|state| state.returning).unwrap_or_default();
    let views = load(vault)?.views(&returning).collect();
    Ok(views)
}

/// Removes a restored chat of a profile with no server yet, and gives
/// the chats that stay.
pub fn delete_restored(
    vault: &mut Vault,
    id: &ChatId,
) -> Result<Vec<ChatView>> {
    vault.transaction(|conn| remove(conn, id))?;
    restored_views(vault)
}

/// The person removes a restored chat: the client does not come back
/// into it.
fn remove(conn: &Connection, id: &str) -> Result<()> {
    let mut all = list(conn)?.into_iter();
    let gone = all.find(|one| one.id == id && !one.chat.saved);
    let has_state = !record_keys(conn, STATE)?.is_empty();
    if let (Some(one), true) = (gone, has_state) {
        // with the history of the live chats, which the save writes
        let mut state = State::load(conn)?;
        super::kept::forget(conn, &mut state, one.chat.gid.data())?;
        comeback::give_up(conn, &mut state, one.chat.gid.data())?;
        state.save(conn)?;
    }
    forget(conn, &[id])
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
        returning: None,
        unproved: None,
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
        self.vault.transaction(|conn| remove(conn, id))?;
        self.restored.take();
        Ok(())
    }

    /// The person closed the guide of the restore: it does not open by
    /// itself again.
    pub fn close_guide(&mut self) -> Result<()> {
        if self.guide()? != Some(true) {
            return Ok(());
        }
        self.vault
            .transaction(|conn| cached_put(conn, GUIDE, &false, b"false"))
    }

    pub(super) fn guide(&self) -> Result<Option<bool>> {
        self.vault.read(|conn| cached_get(conn, GUIDE))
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
