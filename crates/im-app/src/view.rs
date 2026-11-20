//! The state of one window: the open chat, its search, and its panel.
//! The terminal client has one view; the GUI has one per window.
use crate::commands::SecretKind;
use crate::state::{Matches, Panel};
use im_core::client::ChatId;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewId(pub u32);

impl ViewId {
    pub const MAIN: ViewId = ViewId(0);
}

pub struct ViewState {
    pub active: Option<ChatId>,
    pub panel: Panel,
    pub search: Option<Matches>,
    pub at_bottom: bool,
    pub new_marker: Option<usize>,
    /// True: a view with no chat opens the first free chat.
    pub auto_select: bool,
    pub(crate) composer_update: Option<Zeroizing<String>>,
    pub(crate) read_pending: bool,
    /// A send of a code that waits for a second send of the same text.
    pub code_confirm: Option<CodeConfirm>,
}

/// A text with a code that the person sent once in the open chat. A
/// second send of the same text sends it; an edit, Esc, or a chat
/// change drops it.
pub struct CodeConfirm {
    /// The chat of the first send.
    pub chat: ChatId,
    pub text: Zeroizing<String>,
    pub kind: SecretKind,
    /// The warning for the person, with the clean chat name.
    pub warning: String,
}

impl ViewState {
    pub fn new(auto_select: bool) -> Self {
        Self {
            active: None,
            panel: Panel::None,
            search: None,
            at_bottom: true,
            new_marker: None,
            auto_select,
            composer_update: None,
            read_pending: false,
            code_confirm: None,
        }
    }

    // The view shows no chat: a chat moved away or is gone.
    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.search = None;
        self.new_marker = None;
        self.read_pending = false;
        self.at_bottom = true;
        self.code_confirm = None;
    }
}
