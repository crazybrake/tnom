//! The archive of a profile: what goes into it from the client state
//! and from the chats of an earlier backup (docs/storage.md, "archive
//! of a profile").

use super::history_move::{chat_for, chat_list, fit, moves, PART_BYTES};
use super::key_copy::SealedCopy;
use super::names;
use super::state::{now, Chat, GroupEvent, History, State};
use super::{backup_state, comeback, restore, Client};
use crate::backup::{BackupKeys, Writer};
use crate::group::{GroupKind, MemberId};
use anyhow::Result;
use im_wire::Blob;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;
use zeroize::Zeroizing;

/// The plain form of one part. A later version may add fields and
/// kinds: a reader skips what it does not know.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ArchivePart {
    Manifest {
        made_at: u64,
        /// The name of the device that wrote the file.
        device: String,
        chats: u32,
    },
    Chat(Box<ArchivedChat>),
    /// Entries of one chat, the oldest first; its chat part is before.
    History {
        gid: Blob,
        entries: Vec<History>,
    },
    /// The roots and the tokens for the return into the chats, sealed
    /// with a key that this device may not have.
    Keys(SealedCopy),
}

/// A chat with no key, no token, and no server.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ArchivedChat {
    /// The group ID. Saved messages have the one of the self group.
    pub gid: Blob,
    #[serde(default)]
    pub saved: bool,
    pub kind: GroupKind,
    pub label: String,
    #[serde(default)]
    pub title: String,
    pub own: MemberId,
    #[serde(default)]
    pub peer: Option<MemberId>,
    #[serde(default)]
    pub names: Vec<(MemberId, String)>,
    #[serde(default)]
    pub own_names: Vec<(MemberId, String)>,
    #[serde(default)]
    pub aliases: Vec<(MemberId, String)>,
    /// The members of a group at the time of the archive.
    #[serde(default)]
    pub members: Vec<MemberId>,
    /// The person compared the code of the peer of a direct chat.
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub checked: Vec<(MemberId, u64)>,
}

impl ArchivedChat {
    fn new(gid: Blob, chat: &Chat) -> Self {
        let title = names::title(chat);
        let group = chat
            .group_state
            .as_ref()
            .map(|group| group.roles.keys().cloned().collect());
        Self {
            gid,
            saved: chat.saved,
            kind: chat.kind,
            label: names::shown_label(chat),
            title: title.unwrap_or_default(),
            own: chat.own.clone(),
            peer: chat.peer.clone(),
            names: chat.names.clone(),
            own_names: chat.own_names.clone(),
            aliases: chat.aliases.clone(),
            members: group.unwrap_or_default(),
            verified: names::compared(chat),
            checked: chat.checked.clone(),
        }
    }

    /// Adds the names of people that only an older chat of this group
    /// knows.
    fn add_names(&mut self, older: &Chat) {
        for (list, more) in [
            (&mut self.names, &older.names),
            (&mut self.own_names, &older.own_names),
            (&mut self.aliases, &older.aliases),
        ] {
            for (id, name) in more {
                if !list.iter().any(|(known, _)| known == id) {
                    list.push((id.clone(), name.clone()));
                }
            }
        }
    }
}

/// All that one archive needs. It holds no lock and no vault, so
/// another thread can write it while the client goes on.
pub struct ArchiveJob {
    keys: BackupKeys,
    made_at: u64,
    state: Arc<State>,
    restored: Vec<(ArchivedChat, Vec<History>)>,
    copy: Option<SealedCopy>,
}

impl ArchiveJob {
    /// The time of the state in the archive.
    pub fn made_at(&self) -> u64 {
        self.made_at
    }

    /// Writes the whole file and gives the output back.
    pub fn write<W: Write>(mut self, out: W) -> Result<W> {
        let copy = self.copy.take();
        let state = &self.state;
        let live: Vec<(ArchivedChat, &Chat, Vec<&Chat>)> =
            chat_list(state)
                .into_iter()
                .filter_map(|gid| {
                    let index = chat_for(state, gid.data())?;
                    let chat = &state.chats[index];
                    // a removal and a new join leave a closed chat of the
                    // same group; the archive can be its only copy
                    let closed: Vec<&Chat> = state
                        .chats
                        .iter()
                        .enumerate()
                        .filter(|(at, one)| {
                            *at != index
                                && one.group.as_deref() == Some(gid.data())
                        })
                        .map(|(_, one)| one)
                        .collect();
                    let mut head = ArchivedChat::new(gid, chat);
                    for one in &closed {
                        head.add_names(one);
                    }
                    let known = &mut head.members;
                    for one in comeback::hidden(state, &head.gid) {
                        if !known.contains(one) {
                            known.push(one.clone());
                        }
                    }
                    Some((head, chat, closed))
                })
                .collect();
        // a chat that is live again takes the old entries under its ID
        let old = |chat: &ArchivedChat| {
            !live.iter().any(|(known, ..)| known.gid == chat.gid)
        };
        let alone =
            self.restored.iter().filter(|(chat, _)| old(chat)).count();
        let mut writer = Writer::new(out, &self.keys)?;
        put(
            &mut writer,
            &ArchivePart::Manifest {
                made_at: self.made_at,
                device: device_name(state),
                chats: u32::try_from(live.len() + alone)?,
            },
        )?;
        if let Some(copy) = copy {
            put(&mut writer, &ArchivePart::Keys(copy))?;
        }
        for (chat, entries) in &self.restored {
            if old(chat) {
                put(
                    &mut writer,
                    &ArchivePart::Chat(Box::new(chat.clone())),
                )?;
                put_history(&mut writer, &chat.gid, entries.iter())?;
            }
        }
        for (chat, source, closed) in &live {
            put(&mut writer, &ArchivePart::Chat(Box::new(chat.clone())))?;
            // the live state of an entry is newer, also a deletion
            let known: HashSet<&str> = closed
                .iter()
                .chain([source])
                .flat_map(|chat| chat.messages.iter())
                .map(|entry| entry.id.as_str())
                .collect();
            for (before, entries) in &self.restored {
                if before.gid == chat.gid {
                    let entries = entries
                        .iter()
                        .filter(|entry| !known.contains(&*entry.id));
                    put_history(&mut writer, &chat.gid, entries)?;
                }
            }
            for one in closed {
                let entries = one.messages.iter().map(|entry| &**entry);
                put_history(&mut writer, &chat.gid, entries)?;
            }
            let entries = source.messages.iter().map(|entry| &**entry);
            put_history(&mut writer, &chat.gid, entries)?;
        }
        writer.finish()
    }
}

fn put(writer: &mut Writer<impl Write>, part: &ArchivePart) -> Result<()> {
    writer.part(&Zeroizing::new(serde_json::to_vec(part)?))
}

/// Writes the entries in parts of about `PART_BYTES`.
fn put_history<'a>(
    writer: &mut Writer<impl Write>,
    gid: &Blob,
    entries: impl Iterator<Item = &'a History>,
) -> Result<()> {
    let (mut part, mut size) = (Vec::new(), 0);
    for entry in entries.filter(|entry| stays(entry)) {
        // the token deletes the record on the server
        let entry = History { record_token: None, ..fit(entry) };
        let bytes = Zeroizing::new(serde_json::to_vec(&entry)?).len();
        if size + bytes > PART_BYTES && !part.is_empty() {
            let entries = std::mem::take(&mut part);
            put(
                writer,
                &ArchivePart::History { gid: gid.clone(), entries },
            )?;
            size = 0;
        }
        size += bytes;
        part.push(entry);
    }
    if part.is_empty() {
        return Ok(());
    }
    put(writer, &ArchivePart::History { gid: gid.clone(), entries: part })
}

/// An entry of an archive: not deleted, not a line of this device only,
/// and not a line that names a server.
fn stays(entry: &History) -> bool {
    moves(entry) && !matches!(entry.event, Some(GroupEvent::Access { .. }))
}

fn device_name(state: &State) -> String {
    state
        .own
        .as_ref()
        .and_then(|own| {
            let devices = &own.devices.as_ref()?.devices;
            devices.iter().find(|entry| entry.leaf == own.leaf)
        })
        .map(|entry| entry.name.clone())
        .unwrap_or_default()
}

impl Client {
    /// The content of an archive of this moment.
    pub fn archive_job(&self, keys: BackupKeys) -> Result<ArchiveJob> {
        let copy = self
            .vault
            .read(|conn| backup_state::copy_for(conn, &keys.id))?;
        let restored = self.vault.read(|conn| {
            restore::list(conn)?
                .into_iter()
                // the copy brings such a chat into the next file too
                .filter(|one| !one.empty)
                .map(|one| {
                    Ok((one.chat, restore::history(conn, &one.id)?))
                })
                .collect::<Result<Vec<_>>>()
        })?;
        Ok(ArchiveJob {
            keys,
            made_at: now()?,
            state: self.state()?,
            restored,
            copy,
        })
    }

    /// How often the list of the restored chats was decoded.
    #[cfg(feature = "test-hooks")]
    pub fn restored_io(&self) -> usize {
        self.vault.record_io(restore::LIST).decodes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::{Reader, RecoveryKey};
    use crate::client::Delivery;
    use im_wire::Fixed;

    fn entry(event: Option<GroupEvent>) -> History {
        History {
            id: "m1".into(),
            outgoing: true,
            text: "hi".into(),
            timestamp: 1,
            delivery: Delivery::PeerReceived,
            sender: None,
            seq: Some(1),
            record_token: Some(Fixed([9; 32])),
            deleted: false,
            event,
        }
    }

    fn written(
        write: impl Fn(&mut Writer<Vec<u8>>) -> Result<()>,
    ) -> Vec<ArchivePart> {
        let keys = RecoveryKey::from_bytes([7; 32]).keys();
        let mut writer = Writer::new(Vec::new(), &keys).unwrap();
        write(&mut writer).unwrap();
        let file = writer.finish().unwrap();
        Reader::new(&file[..], &keys)
            .unwrap()
            .map(|part| serde_json::from_slice(&part.unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn a_token_and_a_server_line_stay_out() {
        let gid = Blob::new(vec![1; 16]).unwrap();
        let access = GroupEvent::Access {
            server: "example.org".into(),
            invite_from: None,
        };
        let list = [entry(None), entry(Some(access))];
        let parts =
            written(|writer| put_history(writer, &gid, list.iter()));
        let [ArchivePart::History { entries, .. }] = &parts[..] else {
            panic!("one part");
        };
        assert_eq!(entries.len(), 1);
        assert!(entries[0].record_token.is_none());
    }

    #[test]
    fn a_long_history_splits_and_keeps_its_order() {
        let gid = Blob::new(vec![1; 16]).unwrap();
        let list: Vec<History> = (0..100)
            .map(|n| History {
                id: n.to_string(),
                text: "x".repeat(8000),
                ..entry(None)
            })
            .collect();
        let parts =
            written(|writer| put_history(writer, &gid, list.iter()));
        assert!(parts.len() > 5);
        let ids: Vec<String> = parts
            .into_iter()
            .flat_map(|part| match part {
                ArchivePart::History { entries, .. } => entries,
                _ => panic!("history only"),
            })
            .map(|entry| entry.id)
            .collect();
        let wanted: Vec<_> = (0..100).map(|n| n.to_string()).collect();
        assert_eq!(ids, wanted);
    }

    #[test]
    fn many_large_groups_fit() {
        let id = |n: u16| {
            let mut bytes = [0; 32];
            bytes[..2].copy_from_slice(&n.to_be_bytes());
            MemberId(Fixed(bytes))
        };
        // a quotation mark takes two bytes in JSON
        let names: Vec<_> =
            (0..300).map(|n| (id(n), "\"".repeat(128))).collect();
        let chat = ArchivedChat {
            gid: Blob::new(vec![1; 16]).unwrap(),
            saved: false,
            kind: GroupKind::Group,
            label: "Team".into(),
            title: "Team".into(),
            own: id(0),
            peer: None,
            names: names.clone(),
            own_names: names.clone(),
            aliases: names,
            members: (0..300).map(id).collect(),
            verified: false,
            checked: (0..300).map(|n| (id(n), u64::MAX)).collect(),
        };
        let parts = written(|writer| {
            (0..20).try_for_each(|_| {
                put(writer, &ArchivePart::Chat(Box::new(chat.clone())))
            })
        });
        assert_eq!(parts.len(), 20);
    }
}
