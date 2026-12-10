//! Native editing document identity and replacement ordering.

use std::sync::atomic::{AtomicU64, Ordering};

pub struct NativeDocument {
    pub token: u64,
    pub revision: u64,
    pub sequence: u64,
    pub focus_request: u64,
    pub dismiss_request: u64,
    pub send_request: u64,
    pub focused: bool,
    pub height: f32,
}

impl Default for NativeDocument {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            revision: 1,
            sequence: 0,
            focus_request: 0,
            dismiss_request: 0,
            send_request: 0,
            focused: false,
            height: 44.,
        }
    }
}

impl NativeDocument {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn replace(&mut self) {
        self.revision += 1;
    }

    pub fn edit(&mut self, token: u64, revision: u64, seq: u64) -> bool {
        if token != self.token
            || revision != self.revision
            || seq <= self.sequence
        {
            return false;
        }
        self.sequence = seq;
        true
    }

    pub fn replace_if_current(&mut self, sequence: u64) -> bool {
        if sequence != self.sequence {
            return false;
        }
        self.replace();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_input_rejects_old_chat_and_replacement_edits() {
        let mut doc = NativeDocument::default();
        let old = doc.token;
        assert!(doc.edit(old, 1, 1));
        assert!(!doc.edit(old, 1, 1));
        doc.replace();
        assert!(!doc.edit(old, 1, 2));
        assert!(doc.edit(old, 2, 2));
        doc.reset();
        assert_ne!(doc.token, old);
        assert!(!doc.edit(old, 2, 3));
        assert!(doc.edit(doc.token, 1, 1));
    }

    #[test]
    fn native_input_clear_cannot_erase_newer_typing() {
        let mut doc = NativeDocument::default();
        assert!(doc.edit(doc.token, 1, 1));
        let sent = doc.sequence;
        assert!(doc.edit(doc.token, 1, 2));
        assert!(!doc.replace_if_current(sent));
        assert_eq!(doc.revision, 1);
        assert!(doc.replace_if_current(2));
        assert_eq!(doc.revision, 2);
    }
}
