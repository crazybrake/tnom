//! What a device keeps for its backups: the keys, the folder, and when
//! the last archives were written. The primary gives the archive key to
//! the other own devices, and each device tells of its archives.

use super::state::{invalid, now, Stage, State};
use super::transfer::{Secret, SelfApp, EVENT_VERSION};
use super::{Client, DeviceProblem};
use crate::backup::{BackupKeys, RecoveryKey, Secret32};
use crate::group::{MemberId, SelfState};
use crate::vault::{cached_get, cached_put};
use anyhow::{ensure, Result};
use im_wire::Blob;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const RECORD: &str = "backup";
/// The age at which a device writes a new archive or reminds.
const WEEK: u64 = 7 * 24 * 3600;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct BackupState {
    keys: Option<BackupKeys>,
    folder: Option<PathBuf>,
    /// The last archive of this device in `folder`, and the last one of
    /// each own device.
    last_own: Option<u64>,
    last_any: Option<u64>,
    /// The person chose "later", and saw the one reminder after it.
    later_at: Option<u64>,
    reminded: bool,
    /// The files in `folder` that this device wrote with this key, the
    /// oldest first.
    files: Vec<String>,
    /// The primary: the own devices that got the archive key.
    told: BTreeSet<MemberId>,
    /// The own devices since the key is here. When one goes, it still
    /// knows the key.
    seen: BTreeSet<MemberId>,
    stale: bool,
    /// Not the primary: this device asked for the archive key.
    asked: bool,
}

impl BackupState {
    /// The state with new keys: nothing is written with them yet.
    fn with_keys(self, keys: BackupKeys) -> Self {
        Self { keys: Some(keys), folder: self.folder, ..Self::default() }
    }

    fn has_id(&self, id: &[u8]) -> bool {
        self.keys.as_ref().is_some_and(|keys| keys.id == id)
    }
}

/// Why this device wrote no archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupProblem {
    /// The folder is not there; it can be on a disk that is away.
    NoFolder,
    NoSpace,
    Failed,
}

/// What the screens show of the backups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupView {
    /// A recovery key exists.
    pub key: bool,
    /// The name of the device that makes the key, if it is another one.
    pub primary: Option<String>,
    pub folder: Option<PathBuf>,
    /// The last archive of any own device.
    pub last: Option<u64>,
    /// The last archive of this device in the folder.
    pub written: Option<u64>,
    /// The worker sets it; the core writes no file.
    pub problem: Option<BackupProblem>,
    /// Offer to make a key. With `key`, a removed device knows the old
    /// one.
    pub offer: bool,
    /// A removed own device knows the key.
    pub stale: bool,
    pub remind: bool,
    /// `remind` is about the last archive, not about the key.
    pub late: bool,
    /// This device has to write an archive into the folder now.
    pub due: bool,
}

/// True also when the clock went back behind `at`.
fn old(at: u64, now: u64) -> bool {
    now.checked_sub(at).is_none_or(|age| age >= WEEK)
}

fn load(conn: &Connection) -> Result<BackupState> {
    Ok(cached_get(conn, RECORD)?.unwrap_or_default())
}

fn save(conn: &Connection, backup: &BackupState) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(backup)?);
    cached_put(conn, RECORD, backup, &bytes)
}

fn list(state: &State) -> Option<&SelfState> {
    state.own.as_ref()?.devices.as_ref()
}

/// The primary device, if it is not this one.
fn other_primary(state: &State) -> Option<&MemberId> {
    let primary = &list(state)?.primary;
    (state.own.as_ref()?.leaf != *primary).then_some(primary)
}

/// Follows the list of the own devices: the primary gives the archive
/// key to each new one, once, in a settled epoch as `give_tokens`.
pub(super) fn follow_devices(
    conn: &Connection,
    state: &mut State,
) -> Result<()> {
    let mut backup = load(conn)?;
    if backup.keys.is_none() {
        return ask_key(conn, state, backup);
    }
    let (Some(keys), Some(listed)) = (&backup.keys, list(state)) else {
        return Ok(());
    };
    let listed = listed.leaves();
    let Some(own) = state.own.as_ref() else { return Ok(()) };
    if own.pending.is_some() || own.log.is_none() {
        return Ok(());
    }
    let missing = listed
        .iter()
        .any(|leaf| *leaf != own.leaf && !backup.told.contains(leaf));
    let tell = other_primary(state).is_none() && missing;
    if !tell && backup.seen == listed {
        return Ok(());
    }
    let event = SelfApp::BackupKey {
        version: EVENT_VERSION,
        archive: Secret::new(keys.archive.bytes().to_vec().into()),
        id: Blob::new(keys.id.to_vec())?,
    };
    if !backup.seen.is_subset(&listed) {
        backup.stale = true;
        backup.later_at = None;
        backup.reminded = false;
    }
    if tell {
        backup.told.clone_from(&listed);
        if let Some(own) = state.own.as_mut() {
            own.outbox.push(event);
        }
    }
    backup.seen = listed;
    save(conn, &backup)
}

/// Asks the primary once for the archive key: a build that did not know
/// the event dropped the key, and the primary gives it only once.
fn ask_key(
    conn: &Connection,
    state: &mut State,
    mut backup: BackupState,
) -> Result<()> {
    if backup.asked || other_primary(state).is_none() {
        return Ok(());
    }
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    if own.pending.is_some() || own.log.is_none() {
        return Ok(());
    }
    own.outbox.push(SelfApp::BackupAsk { version: EVENT_VERSION });
    backup.asked = true;
    save(conn, &backup)
}

/// An own device has no archive key: it gets the key again.
pub(super) fn key_asked(conn: &Connection, from: &MemberId) -> Result<()> {
    let mut backup = load(conn)?;
    if !backup.told.remove(from) {
        return Ok(());
    }
    save(conn, &backup)
}

/// The primary gave the archive key of a new recovery key.
pub(super) fn took_key(
    conn: &Connection,
    archive: &Secret,
    id: &[u8],
) -> Result<()> {
    let backup = load(conn)?;
    if backup.has_id(id) {
        return Ok(());
    }
    let id = id.try_into().map_err(|_| invalid())?;
    let archive = Secret32::new(archive.key()?);
    let keys = BackupKeys { archive, roots: None, id };
    save(conn, &backup.with_keys(keys))
}

/// Another own device wrote an archive.
pub(super) fn made(conn: &Connection, id: &[u8], at: u64) -> Result<()> {
    let mut backup = load(conn)?;
    let at = Some(at.min(now()?));
    if !backup.has_id(id) || backup.last_any >= at {
        return Ok(());
    }
    backup.last_any = at;
    save(conn, &backup)
}

impl Client {
    /// Starts to use a recovery key that the person wrote down. It
    /// replaces the old one; the old archives need the old words.
    pub fn set_recovery_key(&mut self, key: &RecoveryKey) -> Result<()> {
        let keys = key.keys();
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            ensure!(
                other_primary(&state).is_none(),
                DeviceProblem::NotPrimary
            );
            save(conn, &load(conn)?.with_keys(keys))
        })
    }

    pub fn backup_keys(&self) -> Result<Option<BackupKeys>> {
        self.vault.read(|conn| Ok(load(conn)?.keys))
    }

    /// The files of this device in the folder, the oldest first.
    pub fn backup_files(&self) -> Result<Vec<String>> {
        self.vault.read(|conn| Ok(load(conn)?.files))
    }

    /// A new folder has no archive yet: one is due.
    pub fn set_backup_folder(&mut self, folder: &Path) -> Result<()> {
        self.change_backup(|backup| {
            if backup.folder.as_deref() != Some(folder) {
                backup.folder = Some(folder.to_owned());
                backup.files.clear();
                backup.last_own = None;
            }
        })
    }

    /// The person does not want to do it now. After the first time one
    /// reminder comes in a week.
    pub fn backup_later(&mut self) -> Result<()> {
        self.backup_later_at(now()?)
    }

    pub fn backup_later_at(&mut self, now: u64) -> Result<()> {
        self.change_backup(|backup| {
            backup.reminded = backup
                .later_at
                .is_some_and(|at| backup.reminded || old(at, now));
            backup.later_at = Some(now);
        })
    }

    fn change_backup(
        &mut self,
        change: impl FnOnce(&mut BackupState),
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut backup = load(conn)?;
            change(&mut backup);
            save(conn, &backup)
        })
    }

    /// This device wrote an archive of the state at `at` with the key
    /// `id`. `files` are its files in the folder, if it went there.
    pub fn archive_written(
        &mut self,
        id: &[u8; 8],
        at: u64,
        files: Option<Vec<String>>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut backup = load(conn)?;
            // a new key came while the file was written
            if !backup.has_id(id) {
                return Ok(());
            }
            backup.last_any = backup.last_any.max(Some(at));
            if let Some(files) = files {
                backup.files = files;
                backup.last_own = Some(at);
            }
            save(conn, &backup)?;
            let mut state = State::load(conn)?;
            if list(&state).is_none_or(|list| list.devices.len() < 2) {
                return Ok(());
            }
            let event = SelfApp::BackupMade {
                version: EVENT_VERSION,
                id: Blob::new(id.to_vec())?,
                at,
            };
            if let Some(own) = state.own.as_mut() {
                own.outbox.push(event);
            }
            state.save(conn)
        })
    }

    pub fn backup_view(&self) -> Result<BackupView> {
        self.backup_view_at(now()?)
    }

    pub fn backup_view_at(&self, now: u64) -> Result<BackupView> {
        let backup = self.vault.read(load)?;
        let state = self.state()?;
        let primary = other_primary(&state).map(|leaf| {
            list(&state)
                .and_then(|list| {
                    list.devices.iter().find(|entry| entry.leaf == *leaf)
                })
                .map(|entry| entry.name.clone())
                .unwrap_or_default()
        });
        let key = backup.keys.is_some();
        // the first chat makes the profile worth a backup
        let chat = state.chats.iter().any(|chat| {
            !chat.saved
                && !chat.departing
                && matches!(chat.stage, Stage::Ready)
        });
        let wanted = !key || backup.stale;
        let ask = wanted && chat && primary.is_none();
        let waited = backup.later_at.is_none_or(|at| old(at, now));
        let offer = ask && backup.later_at.is_none();
        let again = ask && !offer && waited && !backup.reminded;
        // an answer to the offer of a new key does not end this one
        let late = key
            && !offer
            && !again
            && backup.folder.is_none()
            && waited
            && backup.last_any.is_none_or(|at| old(at, now));
        Ok(BackupView {
            key,
            primary,
            last: backup.last_any,
            written: backup.last_own,
            problem: None,
            offer,
            remind: again || late,
            late,
            due: key
                && backup.folder.is_some()
                && backup.last_own.is_none_or(|at| old(at, now)),
            stale: backup.stale,
            folder: backup.folder,
        })
    }
}
