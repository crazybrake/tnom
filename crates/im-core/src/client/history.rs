//! The history of a chat: a shared list of entries that a change copies
//! once. It remembers the list of its last save, so a save writes only
//! the chunks that changed.

use super::state::History;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// The most entries of one stored chunk.
pub(super) const HISTORY_CHUNK: usize = 256;

/// The entries of a chat, and the entries of its last save or load.
#[derive(Clone, Default)]
pub(super) struct Messages {
    entries: Arc<Vec<History>>,
    saved: Arc<Vec<History>>,
}

impl Messages {
    /// A list as it is stored: no change to save.
    pub(super) fn loaded(entries: Vec<History>) -> Self {
        let entries = Arc::new(entries);
        Self { saved: entries.clone(), entries }
    }

    /// The list differs from the one of its last save or load.
    pub(super) fn is_changed(&self) -> bool {
        !Arc::ptr_eq(&self.entries, &self.saved)
    }

    pub(super) fn chunk_count(&self) -> usize {
        self.entries.len().div_ceil(HISTORY_CHUNK)
    }

    pub(super) fn chunk(&self, number: usize) -> &[History] {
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
                chunk_of(&self.entries, n) != chunk_of(&self.saved, n)
            })
            .collect()
    }

    pub(super) fn mark_saved(&mut self) {
        self.saved = self.entries.clone();
    }
}

fn chunk_of(entries: &[History], number: usize) -> &[History] {
    let start = (number * HISTORY_CHUNK).min(entries.len());
    let end = (start + HISTORY_CHUNK).min(entries.len());
    &entries[start..end]
}

impl Deref for Messages {
    type Target = Vec<History>;

    fn deref(&self) -> &Vec<History> {
        &self.entries
    }
}

impl DerefMut for Messages {
    fn deref_mut(&mut self) -> &mut Vec<History> {
        // The saved list holds a second reference, so the first change
        // copies the entries, and the list counts as changed.
        Arc::make_mut(&mut self.entries)
    }
}

impl Serialize for Messages {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.entries.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Messages {
    /// The form of an older state: the entries inside the state JSON.
    /// They are not stored as chunks yet, so they count as changed.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let entries = Vec::<History>::deserialize(d)?;
        Ok(Self { entries: Arc::new(entries), saved: Arc::default() })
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
        a[300].text = "new".into();
        assert_eq!(a.changed_chunks(), vec![1]);
        a.push(entry(600));
        assert_eq!(a.changed_chunks(), vec![1, 2]);
        a.truncate(200);
        assert_eq!(a.changed_chunks(), vec![0, 1, 2]);
        assert_eq!(a.chunk(0).len(), 200);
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
    fn an_old_inline_list_reads_as_changed() {
        let json = serde_json::to_value(vec![entry(1)]).unwrap();
        let a: Messages = serde_json::from_value(json).unwrap();
        assert_eq!(a.len(), 1);
        assert!(a.is_changed());
    }
}
