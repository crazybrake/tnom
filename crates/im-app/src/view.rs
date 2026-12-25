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

pub struct PersonalInvitation {
    pub request: u64,
    pub visible: bool,
    pub pending: bool,
    pub code: Option<Zeroizing<String>>,
    pub error: Option<&'static str>,
}

pub struct ViewState {
    pub(crate) settings_bridge_error: Option<&'static str>,
    pub(crate) settings_code: Option<(u64, Zeroizing<String>)>,
    pub(crate) settings_result:
        Option<crate::native_settings::SettingsCompletion>,
    pub(crate) action_context: bool,
    pub active: Option<ChatId>,
    pub panel: Panel,
    pub personal_invitation: Option<PersonalInvitation>,
    pub group_creation_result: Option<Result<ChatId, &'static str>>,
    pub link_pending: bool,
    /// The own device that waits for the password of its removal.
    pub remove: Option<im_core::group::MemberId>,
    pub link_error: Option<&'static str>,
    pub search: Option<Matches>,
    pub at_bottom: bool,
    /// The end of the open chat is on screen in an active window: a new
    /// message there is read at once.
    pub reading: bool,
    pub new_marker: Option<usize>,
    /// True: a view with no chat opens the first free chat.
    pub auto_select: bool,
    pub(crate) composer_update: Option<Zeroizing<String>>,
    pub(crate) read_pending: bool,
    pub(crate) opened_chat: bool,
    /// A send of a code that waits for a second send of the same text.
    pub code_confirm: Option<CodeConfirm>,
    /// A terminal `/join` that waits for a second Enter.
    pub join_confirm: Option<JoinConfirm>,
}

/// A `/join` that the person sent once. A second Enter of the same
/// code and note joins; an edit, Esc, or a chat change drops it.
pub struct JoinConfirm {
    pub code: Zeroizing<String>,
    pub note: Option<String>,
    /// What the code names, and the note, with clean text.
    pub line: String,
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
            settings_bridge_error: None,
            settings_code: None,
            settings_result: None,
            action_context: false,
            active: None,
            panel: Panel::None,
            personal_invitation: None,
            group_creation_result: None,
            link_pending: false,
            remove: None,
            link_error: None,
            search: None,
            at_bottom: true,
            reading: false,
            new_marker: None,
            auto_select,
            composer_update: None,
            read_pending: false,
            opened_chat: false,
            code_confirm: None,
            join_confirm: None,
        }
    }

    // The view shows no chat: a chat moved away or is gone.
    pub(crate) fn clear(&mut self) {
        self.active = None;
        self.search = None;
        self.new_marker = None;
        self.read_pending = false;
        self.opened_chat = false;
        self.at_bottom = true;
        self.reading = false;
        self.code_confirm = None;
        self.join_confirm = None;
    }
}
