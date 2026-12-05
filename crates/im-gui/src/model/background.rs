//! Decisions for generic background notices; no native APIs.

use std::collections::BTreeSet;

#[derive(Default)]
pub struct BackgroundNotice {
    previous: Option<BTreeSet<String>>,
}

impl BackgroundNotice {
    /// Count distinct unread incoming messages in the latest open snapshot.
    pub fn unread_count(&self) -> usize {
        self.previous.as_ref().map_or(0, BTreeSet::len)
    }

    /// Observe unread incoming IDs in memory; emit no routing data.
    pub fn observe<'a>(
        &mut self,
        enabled: bool,
        background: bool,
        incoming: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        if !enabled {
            self.previous = None;
            return false;
        }
        let current: BTreeSet<String> =
            incoming.into_iter().map(str::to_owned).collect();
        let alert = background
            && self.previous.as_ref().is_some_and(|old| {
                current.iter().any(|id| !old.contains(id))
            });
        self.previous = Some(current);
        alert
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_unread_messages_in_background_alert() {
        let mut notice = BackgroundNotice::default();
        assert!(!notice.observe(true, false, ["old"]));
        assert!(notice.observe(true, true, ["old", "new"]));
        assert!(!notice.observe(true, true, ["old", "new"]));
        assert!(!notice.observe(true, false, ["foreground"]));
        assert!(!notice.observe(true, true, ["foreground"]));
    }

    #[test]
    fn unread_count_tracks_distinct_incoming_and_resets_when_off() {
        let mut notice = BackgroundNotice::default();
        assert_eq!(notice.unread_count(), 0);
        notice.observe(true, false, ["a", "a", "b"]);
        assert_eq!(notice.unread_count(), 2);
        notice.observe(true, false, ["b"]);
        assert_eq!(notice.unread_count(), 1);
        notice.observe(false, false, ["b"]);
        assert_eq!(notice.unread_count(), 0);
    }

    #[test]
    fn off_and_cold_start_do_not_alert() {
        let mut notice = BackgroundNotice::default();
        assert!(!notice.observe(true, true, ["existing"]));
        assert!(!notice.observe(false, true, ["off"]));
        assert!(!notice.observe(true, true, ["off", "still-old"]));
        assert!(notice.observe(true, true, ["fresh"]));
    }

    #[test]
    fn a_read_message_or_removed_chat_does_not_alert() {
        let mut notice = BackgroundNotice::default();
        assert!(!notice.observe(true, false, ["a", "b"]));
        assert!(!notice.observe(true, true, ["b"]));
        assert!(!notice.observe(true, true, []));
    }
}
