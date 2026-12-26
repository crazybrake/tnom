//! The composer text, its history, and the secret checks. A code in
//! the text goes to the state, which asks before it goes into a chat; a
//! device link code never goes into the field.
use im_app::action::Action;
use im_app::commands::{is_secret_text, never_sent, secret_kind};
use im_app::history::InputHistory;
use zeroize::Zeroizing;

#[derive(Debug, PartialEq, Eq)]
pub enum PasteResult {
    Inserted,
    LinkCode,
}

/// The text of one chat. The view copies the field text into `text`
/// at each change and writes `text` back after `up` and `down`.
#[derive(Default)]
pub struct Composer {
    pub text: Zeroizing<String>,
    pub history: InputHistory,
    /// The reason for the last refused paste or send.
    pub refused: Option<&'static str>,
    walking: bool,
}

impl Composer {
    pub fn walking_history(&self) -> bool {
        self.walking
    }

    /// Refuses a paste that makes a text of `length` bytes, above the
    /// limit of a message. A part of a text is worse than none here.
    pub fn too_long(&mut self, length: usize) -> bool {
        let long = length > im_wire::MAX_TEXT;
        if long {
            self.refused =
                Some("The text is too long for a message (32768 bytes)");
        }
        long
    }

    /// Adds a pasted text at the end. A device link code never goes
    /// into `text`; another code stays there, and the send asks first.
    pub fn paste(&mut self, text: &str) -> PasteResult {
        if let Some(reason) = secret_kind(text).and_then(never_sent) {
            self.refused = Some(reason);
            return PasteResult::LinkCode;
        }
        self.refused = None;
        self.text.push_str(text);
        PasteResult::Inserted
    }

    /// The send action for the text. The text stays until the send is
    /// done; the state then gives an empty composer text.
    pub fn enter(&mut self) -> Option<Action> {
        self.walking = false;
        if self.text.trim().is_empty() {
            return None;
        }
        if let Some(reason) = secret_kind(&self.text).and_then(never_sent)
        {
            self.refused = Some(reason);
            return None;
        }
        self.refused = None;
        // A code is never kept for Up.
        if !is_secret_text(&self.text) {
            self.history.push(&self.text);
        }
        Some(Action::Send(self.text.clone()))
    }

    /// Up shows an older sent text, but only in an empty composer or
    /// while a person walks the history.
    pub fn up(&mut self) -> bool {
        if !self.walking && !self.text.is_empty() {
            return false;
        }
        match self.history.older(&self.text) {
            Some(text) => {
                self.text = Zeroizing::new(text);
                self.walking = true;
                true
            }
            None => false,
        }
    }

    /// Down shows a newer sent text while a person walks the history.
    pub fn down(&mut self) -> bool {
        if !self.walking {
            return false;
        }
        match self.history.newer() {
            Some(text) => {
                self.text = Zeroizing::new(text);
                self.walking = !self.text.is_empty();
                true
            }
            None => false,
        }
    }

    /// A typed change ends a walk of the history.
    pub fn edited(&mut self, text: Zeroizing<String>) {
        if self.text.as_str() != text.as_str() {
            self.walking = false;
            self.history.reset();
            self.refused = None;
        }
        self.text = text;
    }

    pub fn newline(&mut self) {
        self.text.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_app::commands::LINK_CODE_REFUSED;

    /// A real voucher code: the same `tnom:` form as the other codes.
    fn voucher() -> String {
        im_wire::voucher::VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: im_wire::Fixed([1; 32]),
            right: im_wire::Fixed([2; 32]),
        }
        .encode()
        .to_string()
    }

    /// A real direct code with a right, the personal invitation.
    fn personal() -> String {
        use im_core::group::contact::{ContactCode, LIFETIME};
        use im_core::group::GroupKind;
        use im_wire::Fixed;
        let pin = Fixed([1; 32]);
        let expires_at = 1_800_000_000 + LIFETIME;
        let right = im_wire::AccessRight {
            endpoint: "127.0.0.1:7443".into(),
            pin: pin.clone(),
            right: Fixed([5; 32]),
            expires_at,
            chat_key: im_wire::KeyId([6; 32]),
            invite_key: im_wire::KeyId([7; 32]),
            chat_start: 11,
            invite_start: 12,
        };
        ContactCode {
            endpoint: "127.0.0.1:7443".into(),
            pin,
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at,
            kind: GroupKind::Direct,
            title: None,
            admission: None,
            right: Some(right),
            note: None,
        }
        .encode()
        .unwrap()
        .to_string()
    }

    fn with(text: &str) -> Composer {
        Composer {
            text: Zeroizing::new(text.to_owned()),
            ..Composer::default()
        }
    }

    fn sent(action: Option<Action>) -> Option<String> {
        match action {
            Some(Action::Send(text)) => Some(text.to_string()),
            _ => None,
        }
    }

    #[test]
    fn a_pasted_code_stays_in_the_field() {
        let codes = [
            voucher(),
            personal(),
            "imv1:AQAM".to_owned(),
            "ims1:AQAQY2hhdC5leGFtcGxl".to_owned(),
        ];
        for code in codes {
            let mut composer = with("note ");
            let (head, tail) = code.split_at(5);
            let pasted = format!("│ {head}\n│ {tail} │");
            assert_eq!(composer.paste(&pasted), PasteResult::Inserted);
            assert_eq!(composer.text.as_str(), format!("note {pasted}"));
            assert_eq!(composer.refused, None);
        }
    }

    #[test]
    fn send_of_a_code_asks_first() {
        use crate::model::fixtures::{chat, state};
        for code in [voucher(), personal()] {
            let mut composer = with(&format!("my code {code}"));
            let mut app = state(vec![chat("a", "Ann")]);
            let action = composer.enter().expect("a send");
            assert!(app.dispatch(action).is_empty());
            let confirm = app.view().code_confirm.as_ref().expect("asked");
            assert!(confirm.warning.contains("access to your server"));
            assert!(confirm.warning.contains("Ann"));
            // The second send of the same text goes out.
            let again = composer.enter().expect("a send");
            assert!(!app.dispatch(again).is_empty());
            // A code is never kept for Up.
            composer.text = Zeroizing::new(String::new());
            assert!(!composer.up());
        }
    }

    /// A real link code, and an old plain one (IMLNK004, the form
    /// before the envelope).
    fn link_codes() -> [String; 2] {
        let current = im_core::group::link_code::LinkCode {
            endpoint: "gw.test:7443".into(),
            pin: im_wire::Fixed([1; 32]),
            join_box: im_wire::Fixed([2; 32]),
            write: im_wire::Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 99,
            primary: im_core::group::MemberId(im_wire::Fixed([5; 32])),
        }
        .encode()
        .unwrap()
        .to_string();
        [current, "tnom:SU1MTkswMDQAAAAA".to_owned()]
    }

    #[test]
    fn a_pasted_link_code_is_refused() {
        for code in link_codes() {
            let mut composer = with("note ");
            assert_eq!(composer.paste(&code), PasteResult::LinkCode);
            assert_eq!(composer.text.as_str(), "note ");
            assert_eq!(composer.refused, Some(LINK_CODE_REFUSED));
        }
    }

    #[test]
    fn a_typed_link_code_is_not_sent_or_kept() {
        for code in link_codes() {
            let mut composer = with(&code);
            assert!(composer.enter().is_none());
            assert_eq!(composer.refused, Some(LINK_CODE_REFUSED));
            composer.text = Zeroizing::new(String::new());
            assert!(!composer.up());
        }
    }

    #[test]
    fn a_plain_paste_is_inserted() {
        let mut composer = Composer::default();
        assert_eq!(composer.paste("hello"), PasteResult::Inserted);
        assert_eq!(composer.text.as_str(), "hello");
    }

    #[test]
    fn an_empty_text_is_not_sent() {
        let mut composer = Composer::default();
        assert!(composer.enter().is_none());
        composer.text = Zeroizing::new(" \n ".to_owned());
        assert!(composer.enter().is_none());
        assert!(composer.refused.is_none());
    }

    #[test]
    fn up_in_an_empty_composer_recalls_the_last_sent_text() {
        let mut composer = with("first");
        assert_eq!(sent(composer.enter()).as_deref(), Some("first"));
        composer.text = Zeroizing::new("draft".to_owned());
        assert!(!composer.up());
        composer.text = Zeroizing::new(String::new());
        assert!(composer.up());
        assert_eq!(composer.text.as_str(), "first");
    }

    #[test]
    fn a_text_that_starts_with_a_slash_is_sent() {
        let mut composer = with("/help");
        assert_eq!(sent(composer.enter()).as_deref(), Some("/help"));
    }

    #[test]
    fn newline_adds_a_line_break() {
        let mut composer = with("a");
        composer.newline();
        assert_eq!(composer.text.as_str(), "a\n");
    }

    #[test]
    fn a_paste_above_the_limit_of_a_message_is_refused() {
        let mut composer = Composer::default();
        assert!(!composer.too_long(im_wire::MAX_TEXT));
        assert_eq!(composer.refused, None);
        assert!(composer.too_long(im_wire::MAX_TEXT + 1));
        assert!(composer.refused.is_some());
        assert_eq!(composer.text.as_str(), "");
    }
}
