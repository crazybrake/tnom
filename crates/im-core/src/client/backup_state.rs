//! What a device keeps for its backups: the keys, the folder, and when
//! the last archives were written. The primary gives the archive key and
//! the sealed copy of the roots to the other own devices, and each
//! device tells of its archives.

use super::kept::Roots;
use super::key_copy::{copied_chats, without_root, KeyCopy, SealedCopy};
use super::state::{invalid, now, OwnDevices, Stage, State};
use super::transfer::{Secret, SelfApp, EVENT_VERSION};
use super::{Client, DeviceProblem};
use crate::backup::{BackupKeys, RecoveryKey, Secret32};
use crate::group::{MemberId, SelfState};
use crate::vault::{cached_get, cached_put};
use anyhow::{ensure, Result};
use im_wire::{Blob, Hash};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

const RECORD: &str = "backup";
/// The age at which a device writes a new archive or reminds.
const WEEK: u64 = 7 * 24 * 3600;
/// The least age of the last archive when a new copy asks for one.
const HOUR: u64 = 3600;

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
    /// The sealed copy of the roots for the archives, and when it came
    /// to this device, by the clock of this device.
    copy: Option<SealedCopy>,
    copy_at: Option<u64>,
    /// The primary: `KeyCopy::print` of the chats in `copy`.
    copy_of: Option<Hash>,
    /// The group IDs of the chats at the last look, and when the last
    /// new one came.
    chats: BTreeSet<Vec<u8>>,
    chat_at: Option<u64>,
    /// This key took the place of an old one with no loss, and this
    /// device wrote no file with it yet.
    replaces: bool,
    /// The last file of this device ended `replaces`.
    destroy_old: bool,
    /// A key of the person was made with a loss. No later key ends it.
    keep_old: bool,
    /// The profile came from a file, and no file has the tokens of a
    /// chat that came back yet.
    old_file: bool,
}

impl BackupState {
    /// The state with new keys: nothing is written with them yet. The
    /// words of these keys do not open a copy of other ones. The first
    /// file has each chat of `state`, so none of them counts as new.
    fn with_keys(self, keys: BackupKeys, state: &State) -> Self {
        Self {
            chats: chat_ids(state),
            copy: self.copy.filter(|copy| copy.id == keys.id),
            keys: Some(keys),
            folder: self.folder,
            keep_old: self.keep_old,
            old_file: self.old_file,
            ..Self::default()
        }
    }

    /// No file in the folder has the copy yet, and the last file is at
    /// least an hour old. A copy of the same second counts as later
    /// than the file.
    fn copy_waits(&self, now: u64) -> bool {
        let Some(last) = self.last_own else { return false };
        self.copy_at.is_some_and(|at| at >= last)
            && now.saturating_sub(last) >= HOUR
    }

    /// Whether each own device got the archive key, so that it takes
    /// the copy of this key.
    fn all_told(&self, own: &OwnDevices) -> bool {
        own.devices.as_ref().is_some_and(|list| {
            let mut leaves = list.leaves().into_iter();
            leaves.all(|one| one == own.leaf || self.told.contains(&one))
        })
    }

    /// Whether this device holds a copy and no key that opens it. Only
    /// the words of the recovery key do.
    fn is_locked(&self) -> bool {
        let keys = self.keys.as_ref();
        self.copy.is_some() && keys.is_none_or(|k| k.roots.is_none())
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
    /// `remind` is about the file of a restore: a chat is back, and that
    /// file cannot bring the person back again.
    pub renew: bool,
    /// This device has to write an archive into the folder now.
    pub due: bool,
    /// This primary took the role from a lost one: the words of the
    /// recovery key give it the root keys of the chats.
    pub words_needed: bool,
    /// The live chats whose root key is not on this primary: a file with
    /// a new recovery key cannot bring them back.
    pub without_root: usize,
    /// The last file of this device is the first one with a key that
    /// took the place of an old one: the old files can go now.
    pub destroy_old: bool,
    /// A key was made with a loss: the files of before it can be the
    /// only way back to some chats.
    pub keep_old: bool,
}

/// True also when the clock went back behind `at`.
fn old(at: u64, now: u64) -> bool {
    now.checked_sub(at).is_none_or(|age| age >= WEEK)
}

/// Whether a chat came back after a restore and lives. Only a leaf of a
/// return, or one after it, has a number on a device with that mark.
fn came_back(state: &State) -> bool {
    state.chats.iter().any(|chat| {
        chat.link_number > 0
            && matches!(chat.stage, Stage::Ready)
            && !(chat.lost || chat.departing || chat.replaced)
    })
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
            if let Some(copy) = &backup.copy {
                send_copy(own, copy);
            }
        }
    }
    backup.seen = listed;
    save(conn, &backup)
}

/// Puts the copy after the archive key in the outbox, in place of an
/// older copy that did not go yet.
fn send_copy(own: &mut OwnDevices, copy: &SealedCopy) {
    own.outbox.retain(|app| !matches!(app, SelfApp::KeyCopy { .. }));
    own.outbox.push(SelfApp::KeyCopy {
        version: EVENT_VERSION,
        copy: copy.clone(),
    });
}

/// The print of the copy that the primary has to make now, if the one
/// that it has is not of this state. A device with no key of the roots
/// makes none.
fn new_print(backup: &BackupState, state: &State) -> Result<Option<Hash>> {
    let roots = backup.keys.as_ref().is_some_and(|k| k.roots.is_some());
    if !roots || other_primary(state).is_some() {
        return Ok(None);
    }
    // a copy for other devices waits for a settled epoch
    if let Some(own) = &state.own {
        let ready = own.pending.is_none() && own.log.is_some();
        if !ready && has_others(own) && backup.all_told(own) {
            return Ok(None);
        }
    }
    let print = KeyCopy::print(state)?;
    Ok((backup.copy_of.as_ref() != Some(&print)).then_some(print))
}

/// The keys of the words of a restore. The lost device knew the key of
/// the archives, so the client offers a new one. The opened copy stays
/// for an archive before the first sync.
pub(super) fn restored(
    conn: &Connection,
    state: &State,
    keys: BackupKeys,
    copy: SealedCopy,
    keep_old: bool,
) -> Result<()> {
    let backup = BackupState {
        keys: Some(keys),
        stale: true,
        copy: Some(copy),
        keep_old,
        chats: chat_ids(state),
        old_file: true,
        ..BackupState::default()
    };
    save(conn, &backup)
}

fn has_others(own: &OwnDevices) -> bool {
    own.devices.as_ref().is_some_and(|list| list.devices.len() > 1)
}

fn chat_ids(state: &State) -> BTreeSet<Vec<u8>> {
    let returning = state.returning.iter().map(|one| &one.gid);
    copied_chats(state)
        .filter_map(|chat| chat.group.clone())
        .chain(returning.map(|gid| gid.data().to_vec()))
        .collect()
}

/// Whether `refresh_copy` has work. It writes nothing, so a quiet pass
/// costs no transaction.
fn copy_is_old(conn: &Connection, state: &State) -> Result<bool> {
    let backup = load(conn)?;
    Ok(backup.keys.is_some()
        && (super::kept::any_live(conn, state)
            || backup.chats != chat_ids(state)
            || new_print(&backup, state)?.is_some()))
}

/// Notes a new chat on each device. The primary also makes a new copy
/// of the roots after a change and sends it to the other own devices.
pub(super) fn refresh_copy(
    conn: &Connection,
    state: &mut State,
    now: u64,
) -> Result<()> {
    let mut backup = load(conn)?;
    if backup.keys.is_none() {
        return Ok(());
    }
    super::kept::drop_live(conn, state)?;
    let chats = chat_ids(state);
    if !chats.is_subset(&backup.chats) {
        backup.chat_at = Some(now);
    }
    backup.chats = chats;
    let made = make_copy(conn, state, &mut backup, now)?;
    // a device with no key skips the copy: `follow_devices` sends the
    // key, and then this copy
    if let (true, Some(own)) = (made, state.own.as_mut()) {
        if let Some(copy) = &backup.copy {
            if has_others(own) && backup.all_told(own) {
                send_copy(own, copy);
            }
        }
    }
    save(conn, &backup)
}

/// Makes a new copy of the roots if the last one is old. False when
/// this device has nothing to make.
fn make_copy(
    conn: &Connection,
    state: &State,
    backup: &mut BackupState,
    now: u64,
) -> Result<bool> {
    let print = new_print(backup, state)?;
    let (Some(print), Some(keys)) = (print, &backup.keys) else {
        return Ok(false);
    };
    // the devices keep the copy with the highest time, also when the
    // clock of the primary went back
    let last = backup.copy.as_ref().map(|copy| copy.at);
    let at = last.map_or(now, |last| now.max(last.saturating_add(1)));
    let mut copy = KeyCopy::of(conn, state)?;
    copy.keep_old = backup.keep_old;
    let copy = copy.seal(keys, at)?;
    backup.copy = Some(copy);
    backup.copy_at = Some(now);
    backup.copy_of = Some(print);
    Ok(true)
}

/// The sealed copy for an archive with the key `id`.
pub(super) fn copy_for(
    conn: &Connection,
    id: &[u8; 8],
) -> Result<Option<SealedCopy>> {
    Ok(load(conn)?.copy.filter(|copy| copy.id == *id))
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
    state: &State,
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
    save(conn, &backup.with_keys(keys, state))
}

/// The primary made a copy of the roots. A copy of another key or an
/// older one is skipped.
pub(super) fn took_copy(
    conn: &Connection,
    copy: SealedCopy,
) -> Result<()> {
    let mut backup = load(conn)?;
    let known = backup.copy.as_ref().is_some_and(|old| old.at >= copy.at);
    if known || !backup.has_id(&copy.id) {
        return Ok(());
    }
    backup.copy = Some(copy);
    backup.copy_at = Some(now()?);
    save(conn, &backup)
}

/// Another own device wrote an archive.
pub(super) fn made(
    conn: &Connection,
    state: &State,
    id: &[u8],
    at: u64,
) -> Result<()> {
    let mut backup = load(conn)?;
    let at = Some(at.min(now()?));
    if !backup.has_id(id) || backup.last_any >= at {
        return Ok(());
    }
    backup.last_any = at;
    backup.old_file &= !came_back(state);
    save(conn, &backup)
}

impl Client {
    pub(super) fn refresh_key_copy(&mut self) -> Result<()> {
        let state = self.state()?;
        if !self.vault.read(|conn| copy_is_old(conn, &state))? {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            refresh_copy(conn, &mut state, now()?)?;
            state.save(conn)
        })
    }

    /// Starts to use a recovery key that the person wrote down. It
    /// replaces the old one; the old archives need the old words. The
    /// copy of the roots comes at once, for the first archive. When a
    /// chat has no root here, or this device cannot open the copy that
    /// it holds, it gives `DeviceProblem::NoRoots`: the new copy could
    /// have fewer chats than the old one.
    pub fn set_recovery_key(&mut self, key: &RecoveryKey) -> Result<()> {
        self.set_key(key, false)
    }

    /// The same with a loss (`chats_without_root` counts the live chats
    /// of it): the new files cannot bring such a chat back, and the copy
    /// that could do it goes.
    pub fn set_recovery_key_with_loss(
        &mut self,
        key: &RecoveryKey,
    ) -> Result<()> {
        self.set_key(key, true)
    }

    fn set_key(&mut self, key: &RecoveryKey, loss: bool) -> Result<()> {
        let keys = key.keys();
        self.vault.transaction(|conn| {
            let state = State::load(conn)?;
            let old = load(conn)?;
            ensure!(
                other_primary(&state).is_none(),
                DeviceProblem::NotPrimary
            );
            ensure!(
                loss || !old.is_locked()
                    && without_root(conn, &state) == 0,
                DeviceProblem::NoRoots
            );
            let keep_old = old.keep_old || loss;
            let replaces = old.keys.is_some() && !keep_old;
            let mut backup = old.with_keys(keys, &state);
            backup.keep_old = keep_old;
            backup.replaces = replaces;
            make_copy(conn, &state, &mut backup, now()?)?;
            // each file with this key has the copy: it makes none due
            backup.copy_at = None;
            save(conn, &backup)
        })
    }

    /// The primary that took the role from a lost one opens its copy
    /// with the words, and gets the roots of its chats and the key of
    /// the roots. The chats that only the copy has stay for the next
    /// copies. Other words give `FileError::OtherKey`, a device with no
    /// copy `DeviceProblem::NoCopy`, and both change nothing.
    pub fn take_roots(&mut self, key: &RecoveryKey) -> Result<Roots> {
        let keys = key.keys();
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(
                other_primary(&state).is_none(),
                DeviceProblem::NotPrimary
            );
            let mut backup = load(conn)?;
            let copy = backup.copy.as_ref();
            let copy = copy.ok_or(DeviceProblem::NoCopy)?;
            let copy = copy.open(&keys)?;
            backup.keep_old |= copy.keep_old;
            let roots = copy.keep_roots(conn, &mut state)?;
            state.save(conn)?;
            backup.keys = Some(keys);
            // the next pass makes the copy of this device
            backup.copy_of = None;
            save(conn, &backup)?;
            Ok(roots)
        })
    }

    /// The number of live chats whose root is not on this device. It can
    /// be 0 while `BackupView::words_needed` is true: the copy can also
    /// have chats that do not live here.
    pub fn chats_without_root(&self) -> Result<usize> {
        let state = self.state()?;
        self.vault.read(|conn| Ok(without_root(conn, &state)))
    }

    pub fn backup_keys(&self) -> Result<Option<BackupKeys>> {
        self.vault.read(|conn| Ok(load(conn)?.keys))
    }

    #[cfg(feature = "test-hooks")]
    pub fn backup_io(&self) -> crate::vault::RecordIo {
        self.vault.record_io(RECORD)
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
    /// reminder comes in a week. The request for a file after a restore
    /// goes only until the next start.
    pub fn backup_later(&mut self) -> Result<()> {
        self.backup_later_at(now()?)
    }

    pub fn backup_later_at(&mut self, now: u64) -> Result<()> {
        if self.backup_view_at(now)?.renew {
            self.renew_later = true;
            return Ok(());
        }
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
            backup.destroy_old = std::mem::take(&mut backup.replaces);
            if let Some(files) = files {
                backup.files = files;
                backup.last_own = Some(at);
            }
            let mut state = State::load(conn)?;
            // a file of before the return has the old tokens
            backup.old_file &= !came_back(&state);
            save(conn, &backup)?;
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
        // the words open the copy one time, and then the key is here
        let words_needed = primary.is_none()
            && state.replaced_at.is_none()
            && backup.is_locked();
        let without_root =
            if primary.is_none() && state.replaced_at.is_none() {
                self.vault.read(|conn| Ok(without_root(conn, &state)))?
            } else {
                0
            };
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
        // the members change the tokens after a return, so the file of
        // the restore brings nobody back again
        let used_up = backup.old_file
            && state.replaced_at.is_none()
            && came_back(&state);
        let renew = used_up && !self.renew_later;
        // an answer to the offer of a new key does not end this one
        let late = key
            && !used_up
            && !offer
            && !again
            && backup.folder.is_none()
            && waited
            && backup.last_any.is_none_or(|at| {
                // a chat that no file has does not come back
                old(at, now) || backup.chat_at.is_some_and(|new| new >= at)
            });
        Ok(BackupView {
            key,
            primary,
            last: backup.last_any,
            written: backup.last_own,
            problem: None,
            offer,
            remind: again || late || renew,
            late,
            renew,
            due: key
                && backup.folder.is_some()
                && (backup.last_own.is_none_or(|at| old(at, now))
                    || backup.copy_waits(now)),
            stale: backup.stale,
            words_needed,
            without_root,
            destroy_old: backup.destroy_old,
            keep_old: backup.keep_old,
            folder: backup.folder,
        })
    }
}
