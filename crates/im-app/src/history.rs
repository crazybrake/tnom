//! The input history of one chat. It lives only in memory.

use zeroize::Zeroizing;

const MAX_ENTRIES: usize = 100;

#[derive(Default)]
pub struct InputHistory {
    entries: Vec<Zeroizing<String>>,
    /// The entry on the screen, while a person walks the history.
    position: Option<usize>,
    /// The text that was in the composer before the walk.
    saved: Option<Zeroizing<String>>,
}

impl InputHistory {
    /// Adds a sent text, and ends a walk.
    pub fn push(&mut self, text: &str) {
        self.reset();
        if text.is_empty()
            || self
                .entries
                .last()
                .is_some_and(|last| last.as_str() == text)
        {
            return;
        }
        self.entries.push(Zeroizing::new(text.to_owned()));
        if self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
    }

    /// The entry before the one on the screen; none at the oldest one.
    pub fn older(&mut self, current: &str) -> Option<String> {
        let position = match self.position {
            None if self.entries.is_empty() => return None,
            None => {
                self.saved = Some(Zeroizing::new(current.to_owned()));
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(position) => position - 1,
        };
        self.position = Some(position);
        Some(self.entries[position].to_string())
    }

    /// The entry after the one on the screen, and after the newest one
    /// the text from before the walk.
    pub fn newer(&mut self) -> Option<String> {
        let position = self.position?;
        if position + 1 < self.entries.len() {
            self.position = Some(position + 1);
            return Some(self.entries[position + 1].to_string());
        }
        self.position = None;
        let saved = self.saved.take();
        Some(saved.map_or_else(String::new, |text| text.to_string()))
    }

    pub fn reset(&mut self) {
        self.position = None;
        self.saved = None;
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_walks_back_and_next_restores_the_draft() {
        let mut history = InputHistory::default();
        history.push("one");
        history.push("two");
        assert_eq!(history.older("draft").as_deref(), Some("two"));
        assert_eq!(history.older("two").as_deref(), Some("one"));
        assert_eq!(history.older("one"), None);
        assert_eq!(history.newer().as_deref(), Some("two"));
        assert_eq!(history.newer().as_deref(), Some("draft"));
        assert_eq!(history.newer(), None);
    }

    #[test]
    fn the_same_entry_twice_is_kept_once() {
        let mut history = InputHistory::default();
        history.push("again");
        history.push("again");
        assert_eq!(history.older("").as_deref(), Some("again"));
        assert_eq!(history.older("again"), None);
    }

    #[test]
    fn history_keeps_at_most_100_entries() {
        let mut history = InputHistory::default();
        for index in 0..150 {
            history.push(&index.to_string());
        }
        let mut oldest = None;
        while let Some(entry) = history.older("") {
            oldest = Some(entry);
        }
        assert_eq!(oldest.as_deref(), Some("50"));
    }

    #[test]
    fn an_empty_text_is_not_recorded() {
        let mut history = InputHistory::default();
        history.push("");
        assert!(history.is_empty());
    }
}
