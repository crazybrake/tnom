//! The composer text, its history, and the secret checks.
use im_app::action::Action;
use im_app::commands::{
    invitation_code, secret_kind, SecretKind, LINK_CODE_REFUSED,
};
use im_app::history::InputHistory;
use zeroize::Zeroizing;

pub const SERVER_CODE_REFUSED: &str =
    "This is a server code; use it in Settings > Server";
const INVITATION_REFUSED: &str =
    "This is an invitation code; paste it to accept it";

#[derive(Debug, PartialEq, Eq)]
pub enum PasteResult {
    Inserted,
    Invitation(Zeroizing<String>),
    ServerCode,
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
    /// Adds a pasted text at the end. A secret never goes into `text`.
    pub fn paste(&mut self, text: &str) -> PasteResult {
        match secret_kind(text) {
            Some(SecretKind::ServerCode) => {
                self.refused = Some(SERVER_CODE_REFUSED);
                PasteResult::ServerCode
            }
            Some(SecretKind::LinkCode) => {
                self.refused = Some(LINK_CODE_REFUSED);
                PasteResult::LinkCode
            }
            Some(SecretKind::Invitation) => {
                self.refused = None;
                PasteResult::Invitation(invitation_code(text))
            }
            None => {
                self.refused = None;
                self.text.push_str(text);
                PasteResult::Inserted
            }
        }
    }

    /// The send action for the text. The text stays until the send is
    /// done; the state then gives an empty composer text.
    pub fn enter(&mut self) -> Option<Action> {
        self.walking = false;
        if self.text.trim().is_empty() {
            return None;
        }
        match secret_kind(&self.text) {
            Some(SecretKind::ServerCode) => {
                self.refused = Some(SERVER_CODE_REFUSED);
                return None;
            }
            Some(SecretKind::LinkCode) => {
                self.refused = Some(LINK_CODE_REFUSED);
                return None;
            }
            Some(SecretKind::Invitation) => {
                self.refused = Some(INVITATION_REFUSED);
                return None;
            }
            None => {}
        }
        self.refused = None;
        self.history.push(&self.text);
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
    fn a_pasted_invitation_with_box_characters_is_not_inserted() {
        let mut composer = Composer::default();
        let result = composer.paste("│ im1:abc\n│ def │");
        let code = Zeroizing::new("im1:abcdef".to_owned());
        assert_eq!(result, PasteResult::Invitation(code));
        assert_eq!(composer.text.as_str(), "");
    }

    #[test]
    fn a_pasted_server_code_is_refused() {
        let mut composer = with("note ");
        let code = "ims1:AQAQY2hhdC5leGFtcGxl";
        assert_eq!(composer.paste(code), PasteResult::ServerCode);
        assert_eq!(composer.text.as_str(), "note ");
        assert_eq!(composer.refused, Some(SERVER_CODE_REFUSED));
    }

    #[test]
    fn a_pasted_link_code_is_refused() {
        let mut composer = with("note ");
        let code = "im:SU1MTkswMDIAAAAA";
        assert_eq!(composer.paste(code), PasteResult::LinkCode);
        assert_eq!(composer.text.as_str(), "note ");
        assert_eq!(composer.refused, Some(LINK_CODE_REFUSED));
    }

    #[test]
    fn a_typed_link_code_is_not_sent_or_kept() {
        let mut composer = with("im:SU1MTkswMDIAAAAA");
        assert!(composer.enter().is_none());
        assert_eq!(composer.refused, Some(LINK_CODE_REFUSED));
        composer.text = Zeroizing::new(String::new());
        assert!(!composer.up());
    }

    #[test]
    fn a_plain_paste_is_inserted() {
        let mut composer = Composer::default();
        assert_eq!(composer.paste("hello"), PasteResult::Inserted);
        assert_eq!(composer.text.as_str(), "hello");
    }

    #[test]
    fn a_typed_invitation_is_not_sent() {
        let mut composer = with("im1:abcdef");
        assert!(composer.enter().is_none());
        assert!(composer.refused.is_some());
        assert_eq!(composer.text.as_str(), "im1:abcdef");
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
    fn a_framed_multi_line_invitation_is_not_inserted() {
        let mut composer = with("note ");
        composer.refused = Some(SERVER_CODE_REFUSED);
        let panel = "╭ Invitation ──╮\n\
                     │ im1:abc     │\n\
                     │ def         │\n\
                     ╰──────────────╯";
        let code = Zeroizing::new("im1:abcdef".to_owned());
        assert_eq!(composer.paste(panel), PasteResult::Invitation(code));
        assert_eq!(composer.text.as_str(), "note ");
        assert_eq!(composer.refused, None);
    }

    #[test]
    fn a_framed_multi_line_server_code_is_refused() {
        let mut composer = Composer::default();
        let panel = "╭ Server code ─╮\n\
                     │ ims1:AQAQ    │\n\
                     │ Y2hh         │\n\
                     ╰──────────────╯";
        assert_eq!(composer.paste(panel), PasteResult::ServerCode);
        assert_eq!(composer.text.as_str(), "");
        composer.text = Zeroizing::new(panel.to_owned());
        assert!(composer.enter().is_none());
        assert_eq!(composer.refused, Some(SERVER_CODE_REFUSED));
    }
}
