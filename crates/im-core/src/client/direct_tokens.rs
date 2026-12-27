//! The tokens of a direct chat after a device removal: the holder of
//! the manage token rotates them, and sends them to each other leaf in
//! a `DirectAccess` record of the new epoch. A removed leaf gets none.

use super::devices::removed_leaves;
use super::group::Access;
use super::state::*;
use crate::chat_crypto;
use crate::group::{load_signer, DeviceChange, MemberId};
use anyhow::Result;
use im_wire::Blob;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};
use zeroize::Zeroizing;

/// The version of the `DirectAccess` record that this build writes.
const VERSION: u16 = 1;

/// The leaves of a direct chat now.
pub(super) fn leaves(
    conn: &Connection,
    chat: &Chat,
) -> Result<BTreeSet<MemberId>> {
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    Ok(chat_crypto::leaf_map(conn, gid)?.into_keys().collect())
}

/// Whether a commit removed a leaf of a person: a person has fewer
/// leaves after it. A rekey removes one leaf and adds one for the same
/// person, so it removes no device.
pub(super) fn lost_leaf(changes: &[DeviceChange]) -> bool {
    let mut count: BTreeMap<&MemberId, i64> = BTreeMap::new();
    for change in changes {
        *count.entry(&change.root).or_default() +=
            if change.added { 1 } else { -1 };
    }
    count.values().any(|delta| *delta < 0)
}

/// Saves new tokens after a merged commit that removed a leaf, when
/// this device holds the manage token and the peer named
/// `direct-access-v1`. An older peer cannot take a `DirectAccess`
/// record and would lose write for good, so its chat keeps the old
/// tokens. A saved rotation that did not end yet stays: no device
/// holds its new tokens, so they cover this removal too.
pub(super) fn start(state: &mut State, index: usize) -> Result<()> {
    if peer_takes_access(&state.chats[index]) {
        start_by_itself(state, index)?;
    }
    Ok(())
}

/// Each start of new tokens that no person asked for, in a direct chat
/// and in a group, after a commit in the log. It does not look at the
/// caps: after a return they are those of the lost client. While a
/// returned manager has no proof of its group, it only notes the start:
/// `settle` does it after the proof.
pub(super) fn start_by_itself(
    state: &mut State,
    index: usize,
) -> Result<()> {
    if !super::comeback::holds_start(state, index) {
        set_new(&mut state.chats[index])?;
    }
    Ok(())
}

/// Saves new tokens, with no look at the return of the chat.
pub(super) fn set_new(chat: &mut Chat) -> Result<()> {
    if chat.rotation.is_some() {
        return Ok(());
    }
    let Some(old_manage) = chat.manage.clone() else {
        return Ok(());
    };
    chat.rotation =
        Some(Rotation { write: token()?, manage: token()?, old_manage });
    Ok(())
}

/// Whether the peer named `direct-access-v1` in its caps record.
fn peer_takes_access(chat: &Chat) -> bool {
    chat.peer
        .as_ref()
        .and_then(|peer| chat.caps.get(peer))
        .is_some_and(|names| names.contains(DIRECT_ACCESS_V1))
}

/// Queues a `DirectAccess` record for each leaf of the chat but the
/// own leaf and the leaves of removed own devices.
pub(super) fn queue(
    conn: &Connection,
    state: &mut State,
    index: usize,
) -> Result<()> {
    let chat = &state.chats[index];
    let removed = removed_leaves(conn, state.own.as_ref(), chat)?;
    let own_leaf = chat.own_leaf().clone();
    let chat_id = chat.id.clone();
    for leaf in leaves(conn, chat)? {
        if leaf == own_leaf
            || removed.contains(&leaf)
            || state.outbox.len() >= MAX_OUTBOX
        {
            continue;
        }
        // The record is sealed when it is sent, so it carries the
        // tokens of that moment and goes in the epoch of that moment.
        state.outbox.push(Outgoing {
            chat: chat_id.clone(),
            payload: Blob::new(vec![0])?,
            purpose: Purpose::Access { to: leaf },
            to: None,
            record_hash: None,
            attempted: false,
            joiner: None,
        });
    }
    Ok(())
}

/// Seals a `DirectAccess` record for one leaf with the current tokens,
/// or gives `None` when the leaf is gone or removed, or this device
/// holds no manage token.
pub(super) fn seal(
    conn: &Connection,
    own: Option<&OwnDevices>,
    chat: &Chat,
    leaf: &MemberId,
) -> Result<Option<Blob>> {
    if chat.manage.is_none()
        || removed_leaves(conn, own, chat)?.contains(leaf)
    {
        return Ok(None);
    }
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let log = chat.log.clone().ok_or_else(invalid)?;
    let leaves = chat_crypto::leaf_map(conn, &gid)?;
    let Some(root) = leaves.get(leaf) else {
        return Ok(None);
    };
    // The peer holds no manage token: only the own leaves get it.
    let access = Access {
        read: log.read,
        write: Some(log.write),
        manage: chat.manage.clone().filter(|_| *root == chat.own),
    };
    let plaintext = Zeroizing::new(serde_json::to_vec(&access)?);
    let sealed =
        chat_crypto::seal_to_leaf(conn, &gid, &leaves, leaf, &plaintext)?;
    let payload = super::state::seal(
        conn,
        chat,
        &App::DirectAccess {
            version: VERSION,
            to: leaf.clone(),
            sealed: Blob::new(sealed)?,
        },
    )?;
    Ok(Some(payload))
}

/// Takes the tokens of a `DirectAccess` record to the own leaf. Only
/// the person that made the chat holds the manage token, so a record
/// of the other person is skipped. A bad record changes nothing.
pub(super) fn receive(
    conn: &Connection,
    chat: &mut Chat,
    from: &MemberId,
    version: u16,
    sealed: &[u8],
) -> Result<()> {
    if version != VERSION || chat.creator.as_ref() != Some(from) {
        return Ok(());
    }
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let signer = load_signer(conn, chat.own_leaf())?;
    let Ok(plaintext) =
        chat_crypto::open_from_group(conn, &gid, &signer, sealed)
    else {
        return Ok(());
    };
    let plaintext = Zeroizing::new(plaintext);
    let Ok(access) = serde_json::from_slice::<Access>(&plaintext) else {
        return Ok(());
    };
    let own = chat.own == *from;
    let Some(log) = chat.log.as_mut() else {
        return Ok(());
    };
    // A record of another log cannot change this one.
    if access.read != log.read {
        return Ok(());
    }
    if let Some(write) = access.write {
        log.write = write;
    }
    if let (true, Some(manage)) = (own, access.manage) {
        chat.manage = Some(manage);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    fn change(root: u8, added: bool) -> DeviceChange {
        DeviceChange {
            root: MemberId(Fixed([root; 32])),
            added,
            own_proposal: false,
        }
    }

    #[test]
    fn a_rekey_loses_no_leaf() {
        assert!(!lost_leaf(&[]));
        assert!(!lost_leaf(&[change(1, true), change(1, false)]));
        assert!(lost_leaf(&[change(1, false)]));
        // an add of one person does not hide a removal of another
        assert!(lost_leaf(&[change(1, true), change(2, false)]));
    }
}
