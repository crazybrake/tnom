//! The history of a chat: a shared list of entries that a change copies
//! once. It remembers the list of its last save, so a save writes only
//! the chunks that changed.

use super::state::History;
use crate::vault::{record_delete_prefix, record_get, record_put};
use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// The most entries of one stored chunk.
pub(super) const HISTORY_CHUNK: usize = 256;

/// One entry, shared: a change of a chat copies the pointers of its
/// entries and the one entry that changes, never the other texts.
pub(super) type Entry = Arc<History>;

/// The entries of a chat, and the entries of its last save or load.
#[derive(Clone)]
pub(super) struct Messages {
    entries: Arc<Vec<Entry>>,
    saved: Arc<Vec<Entry>>,
}

/// An empty list with nothing to save: a new chat, or a stored chat of
/// the new form, whose entries the load reads from the chunks.
impl Default for Messages {
    fn default() -> Self {
        Self::loaded(Vec::new())
    }
}

fn key(chat: &str, number: usize) -> String {
    format!("history/{chat}/{number}")
}

/// The stored form of a chunk: a JSON list of entries.
pub(super) fn chunk_form(chunk: &[Entry]) -> Vec<&History> {
    chunk.iter().map(|entry| &**entry).collect()
}

/// The stored entries of a chat, the oldest first.
pub(super) fn load(conn: &Connection, chat: &str) -> Result<Vec<History>> {
    let mut entries = Vec::new();
    for number in 0.. {
        let Some(chunk) =
            record_get::<Vec<History>>(conn, &key(chat, number))?
        else {
            break;
        };
        entries.extend(chunk);
    }
    Ok(entries)
}

/// Writes the chunks of a chat that changed since its last save, and
/// deletes the chunks past its end.
pub(super) fn store(
    conn: &Connection,
    chat: &str,
    messages: &Messages,
) -> Result<()> {
    for number in messages.changed_chunks() {
        let key = key(chat, number);
        if number < messages.chunk_count() {
            record_put(conn, &key, &chunk_form(messages.chunk(number)))?;
        } else {
            conn.execute("DELETE FROM im_records WHERE k=?1", [&key])?;
        }
    }
    Ok(())
}

/// Deletes each stored chunk of a chat.
pub(super) fn forget(conn: &Connection, chat: &str) -> Result<()> {
    record_delete_prefix(conn, &format!("history/{chat}/"))
}

impl Messages {
    /// A list as it is stored: no change to save.
    pub(super) fn loaded(entries: Vec<History>) -> Self {
        let entries: Arc<Vec<Entry>> =
            Arc::new(entries.into_iter().map(Arc::new).collect());
        Self { saved: entries.clone(), entries }
    }

    /// The list differs from the one of its last save or load.
    pub(super) fn is_changed(&self) -> bool {
        !Arc::ptr_eq(&self.entries, &self.saved)
    }

    pub(super) fn chunk_count(&self) -> usize {
        self.entries.len().div_ceil(HISTORY_CHUNK)
    }

    pub(super) fn chunk(&self, number: usize) -> &[Entry] {
        chunk_of(&self.entries, number)
    }

    /// The chunks that differ from the last save, also the ones that
    /// the list does not have any more.
    pub(super) fn changed_chunks(&self) -> Vec<usize> {
        if !self.is_changed() {
            return Vec::new();
        }
        let saved = self.saved.len().div_ceil(HISTORY_CHUNK);
        (0..self.chunk_count().max(saved))
            .filter(|&n| {
                let (now, then) =
                    (chunk_of(&self.entries, n), chunk_of(&self.saved, n));
                now.len() != then.len()
                    || now
                        .iter()
                        .zip(then)
                        .any(|(a, b)| !Arc::ptr_eq(a, b))
            })
            .collect()
    }

    pub(super) fn mark_saved(&mut self) {
        self.saved = self.entries.clone();
    }

    /// Adds an entry at the end.
    pub(super) fn push(&mut self, entry: History) {
        Arc::make_mut(&mut self.entries).push(Arc::new(entry));
    }

    /// Adds an entry at `at`.
    pub(super) fn insert(&mut self, at: usize, entry: History) {
        Arc::make_mut(&mut self.entries).insert(at, Arc::new(entry));
    }

    /// One entry to change: the change copies this entry only.
    pub(super) fn entry_mut(&mut self, at: usize) -> &mut History {
        Arc::make_mut(&mut Arc::make_mut(&mut self.entries)[at])
    }
}

fn chunk_of(entries: &[Entry], number: usize) -> &[Entry] {
    let start = (number * HISTORY_CHUNK).min(entries.len());
    let end = (start + HISTORY_CHUNK).min(entries.len());
    &entries[start..end]
}

impl Deref for Messages {
    type Target = Vec<Entry>;

    fn deref(&self) -> &Vec<Entry> {
        &self.entries
    }
}

impl DerefMut for Messages {
    fn deref_mut(&mut self) -> &mut Vec<Entry> {
        // The saved list holds a second reference, so the first change
        // copies the entries, and the list counts as changed.
        Arc::make_mut(&mut self.entries)
    }
}

impl Serialize for Messages {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        chunk_form(&self.entries).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Messages {
    /// The form of an older state: the entries inside the state JSON.
    /// They are not stored as chunks yet, so they count as changed.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let entries = Vec::<History>::deserialize(d)?;
        let entries = entries.into_iter().map(Arc::new).collect();
        Ok(Self { entries: Arc::new(entries), saved: Arc::default() })
    }
}

#[cfg(feature = "test-hooks")]
impl super::Client {
    /// Adds `count` incoming texts of `size` bytes to a chat, with no
    /// server: a long history for a test.
    pub fn push_history(
        &mut self,
        chat: &str,
        count: usize,
        size: usize,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = super::state::State::load(conn)?;
            let index = state.chat_index(chat)?;
            let messages = &mut state.chats[index].messages;
            for number in 0..count {
                let text = format!("t{number}");
                messages.push(test_entry(number, text, size));
            }
            state.save(conn)
        })
    }

    /// The reads and writes of one stored chunk of a chat.
    pub fn history_io(
        &self,
        chat: &str,
        number: usize,
    ) -> crate::vault::RecordIo {
        self.vault.record_io(&key(chat, number))
    }

    /// The keys of the stored chunks of a chat.
    pub fn history_keys(&mut self, chat: &str) -> Result<Vec<String>> {
        self.vault.transaction(|conn| {
            crate::vault::record_keys(conn, &format!("history/{chat}/"))
        })
    }

    /// Erases the text of one entry on this device only.
    pub fn delete_here_entry(
        &mut self,
        chat: &str,
        at: usize,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = super::state::State::load(conn)?;
            let index = state.chat_index(chat)?;
            let entry = state.chats[index].messages.entry_mut(at);
            entry.text.clear();
            entry.deleted = true;
            state.save(conn)
        })
    }

    /// Saves a new entry of a chat, then fails the transaction.
    pub fn save_then_fail(&mut self, chat: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = super::state::State::load(conn)?;
            let index = state.chat_index(chat)?;
            let entry = test_entry(9999, "lost".into(), 0);
            state.chats[index].messages.push(entry);
            state.save(conn)?;
            Err(anyhow::anyhow!("stop"))
        })
    }
}

#[cfg(feature = "test-hooks")]
// An incoming text, filled with `x` up to `size` bytes.
fn test_entry(number: usize, mut text: String, size: usize) -> History {
    let fill = size.saturating_sub(text.len());
    text.push_str(&"x".repeat(fill));
    History {
        id: format!("test-{number}"),
        outgoing: false,
        text,
        timestamp: number as u64,
        delivery: super::Delivery::PeerReceived,
        sender: None,
        seq: None,
        record_token: None,
        deleted: false,
        event: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Delivery;

    fn entry(number: usize) -> History {
        History {
            id: format!("m{number}"),
            outgoing: false,
            text: format!("text {number}"),
            timestamp: number as u64,
            delivery: Delivery::PeerReceived,
            sender: None,
            seq: Some(number as u64),
            record_token: None,
            deleted: false,
            event: None,
        }
    }

    fn list(count: usize) -> Messages {
        Messages::loaded((0..count).map(entry).collect())
    }

    #[test]
    fn a_clone_shares_the_entries() {
        let a = list(1000);
        let b = a.clone();
        assert!(Arc::ptr_eq(&a.entries, &b.entries));
    }

    #[test]
    fn a_read_marks_nothing() {
        let a = list(3);
        assert_eq!(a.len(), 3);
        assert_eq!(a.iter().count(), 3);
        assert!(a.last().is_some());
        assert_eq!(a[1].id, "m1");
        assert!(!a.is_changed());
    }

    #[test]
    fn a_change_marks_the_list_and_keeps_the_clone() {
        let a = list(3);
        let mut b = a.clone();
        b.push(entry(3));
        assert!(b.is_changed());
        assert!(!a.is_changed());
        assert_eq!(a.len(), 3);
    }

    #[test]
    fn changed_chunks_name_only_the_changed_chunk() {
        let mut a = list(600);
        assert_eq!(a.chunk_count(), 3);
        a.entry_mut(300).text = "new".into();
        assert_eq!(a.changed_chunks(), vec![1]);
        a.push(entry(600));
        assert_eq!(a.changed_chunks(), vec![1, 2]);
        a.truncate(200);
        assert_eq!(a.changed_chunks(), vec![0, 1, 2]);
        assert_eq!(a.chunk(0).len(), 200);
    }

    #[test]
    fn a_change_of_one_entry_copies_no_other_entry() {
        let a = list(1000);
        let mut b = a.clone();
        b.entry_mut(500).text = "x".into();
        assert_eq!(b[500].text, "x");
        assert_eq!(a[500].text, "text 500");
        for i in (0..1000).filter(|&i| i != 500) {
            assert!(Arc::ptr_eq(&a[i], &b[i]), "{i}");
        }
        assert_eq!(b.changed_chunks(), vec![1]);
    }

    #[test]
    fn the_stored_chunk_form_is_unchanged() {
        let a = list(3);
        let json = serde_json::to_value(chunk_form(a.chunk(0))).unwrap();
        let plain =
            serde_json::to_value((0..3).map(entry).collect::<Vec<_>>())
                .unwrap();
        assert_eq!(json, plain);
    }

    #[test]
    fn mark_saved_clears_the_change() {
        let mut a = list(3);
        a.push(entry(3));
        a.mark_saved();
        assert!(!a.is_changed());
        assert!(a.changed_chunks().is_empty());
    }

    #[test]
    fn a_shorter_history_removes_its_last_chunks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        let mut vault = crate::vault::Vault::create(
            &path,
            b"synthetic test password",
        )?;
        let json =
            serde_json::to_value((0..600).map(entry).collect::<Vec<_>>())?;
        let mut list: Messages = serde_json::from_value(json)?;
        vault.transaction(|c| store(c, "c", &list))?;
        list.mark_saved();
        list.truncate(200);
        vault.transaction(|c| store(c, "c", &list))?;
        let keys = vault
            .transaction(|c| crate::vault::record_keys(c, "history/c/"))?;
        assert_eq!(keys, vec!["history/c/0".to_owned()]);
        let back = vault.transaction(|c| load(c, "c"))?;
        assert_eq!(back.len(), 200);
        Ok(())
    }

    #[test]
    fn an_old_inline_list_reads_as_changed() {
        let json = serde_json::to_value(vec![entry(1)]).unwrap();
        let a: Messages = serde_json::from_value(json).unwrap();
        assert_eq!(a.len(), 1);
        assert!(a.is_changed());
    }
}
