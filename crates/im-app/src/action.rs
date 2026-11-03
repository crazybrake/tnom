use crate::worker::SetupInput;
use im_core::client::ChatId;
use zeroize::Zeroizing;

/// Each user operation. A slash command and a later GUI control make the
/// same value.
pub enum Action {
    Help(Option<String>),
    ShowChats,
    Open(String),
    SelectChat(ChatId),
    Contact,
    Join(Zeroizing<String>),
    ShowVerify,
    ConfirmVerify,
    Rename(String),
    Search(String),
    SearchNext,
    SearchPrevious,
    ClosePanel,
    Status,
    Debug,
    Quit,
    Send(Zeroizing<String>),
    EditDraft(Zeroizing<String>),
    MarkRead,
    Unlock { password: Zeroizing<String>, setup: Option<SetupInput> },
    Setup(SetupInput),
}
