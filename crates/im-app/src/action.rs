use crate::worker::Start;
use im_core::client::{AppearanceField, Bridges, ChatId, NewDirect};
use im_core::group::{MemberId, Role};
use im_core::server_code::ServerCode;
use im_wire::Token;
use zeroize::Zeroizing;

/// Each user operation. A slash command and a later GUI control make the
/// same value.
pub enum Action {
    Help(Option<String>),
    DismissNotice,
    ShowChats,
    Open(String),
    SelectChat(ChatId),
    /// The view shows no chat, as the GUI chat list does.
    Unselect,
    /// A code for a new direct chat, with its name and note.
    Contact(NewDirect),
    CreatePersonalInvitation {
        request: u64,
        server: im_core::client::ServerKey,
        new: NewDirect,
        with_access: bool,
    },
    DismissPersonalInvitation(u64),
    ContactOn(im_core::client::GatewayId, NewDirect),
    /// A contact code that also holds a right to register on the
    /// selected server (a personal invitation).
    ContactAccess(NewDirect),
    ContactAccessOn(im_core::client::GatewayId, NewDirect),
    /// A code and the optional note for the approver of a group.
    Join(Zeroizing<String>, Option<String>),
    /// The terminal `/join`: the first Enter shows what the code names
    /// and the note; a second Enter of the same text joins.
    JoinAsk(Zeroizing<String>, Option<String>),
    /// In a group, the value names a member.
    ShowVerify(Option<String>),
    /// Opens the verification of a member of the active group.
    ShowVerifyMember(MemberId),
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
    PreviewSend(Zeroizing<String>),
    /// Drops a send of a code that waits for a confirm; the text stays.
    CancelCodeSend,
    /// Lists the settings of the profile.
    ShowSettings,
    /// Turns the warning before a code goes into a chat on or off.
    SetCodeWarning(bool),
    /// Show the state of Tor and the bridges.
    ShowTor,
    /// Set the Tor bridges of the profile.
    SetBridges(Bridges),
    /// Go from Snowflake to no bridge; other bridges stay.
    DropSnowflake,
    /// `/tor off`: Tor cannot be turned off, so only say why.
    TorStaysOn,
    /// Add one own bridge line to the own lines.
    AddBridge(String),
    RememberGroupServer(im_core::client::ServerKey),
    RemoveServer(im_core::client::ServerKey),
    SetServerAlias(im_core::client::ServerKey, Option<String>),
    LoadAppearance,
    SetAppearance(Option<ChatId>, AppearanceField, Option<u32>),
    EditDraft(Zeroizing<String>),
    MarkRead,
    Unlock {
        password: Zeroizing<String>,
        setup: Option<Start>,
    },
    Setup(Start),
    CreateGroup(String),
    CreateGroupAt(im_core::client::ServerKey, String),
    CreateGroupOn(im_core::client::GatewayId, String),
    Invite,
    /// A reusable link; each join through it waits for approval.
    Link {
        uses: u32,
        days: u32,
    },
    ShowInvites,
    Revoke(usize),
    ShowRequests,
    Approve(usize),
    Reject(usize),
    ShowMembers,
    /// A member name or a unique prefix of one, and the new role.
    SetRole(String, Role),
    /// The same as `SetRole`, for a member by its ID.
    SetRoleOf(MemberId, Role),
    /// Admin rights to add (true) or take away (false).
    Rights(Vec<(bool, u8)>),
    Remove(String),
    /// The same as `Remove`, for a member by its ID.
    RemoveMember(MemberId),
    /// Leaves a group or deletes a direct chat. A direct chat needs a
    /// second unconfirmed Leave, or one confirmed by a dialog.
    Leave {
        confirmed: bool,
    },
    /// Deletes the active chat on this device only, with no record to
    /// its server (`/leave here`).
    DeleteHere,
    /// The same for the chat that the question names (the GUI sheet).
    DeleteHereOf(ChatId),
    /// Drops the question of a delete on this device only.
    CancelDeleteHere,
    /// Sets or removes the own name in the active group.
    SetName(Option<String>),
    /// A member, and a local alias for it, or none to remove one.
    Alias(String, Option<String>),
    /// The same as `Alias`, for a member by its ID.
    AliasOf(MemberId, Option<String>),
    /// Sets the title of the active group.
    Title(String),
    /// Deletes a message of the active chat by its ID.
    DeleteMessage(String),
    /// Opens a hidden input for a new enrollment secret.
    ShowEnroll,
    Enroll(Token),
    /// A server code in `/enroll`: it enrolls only on its own server.
    EnrollCode(ServerCode),
    ShowDevices,
    /// Opens a hidden input for the profile password of a link.
    StartLink,
    LinkPassword(Zeroizing<String>),
    /// Opens a hidden input for the profile password of the removal of
    /// the own device with this name.
    StartRemove(String),
    /// The same for the own device with this leaf (a screen row).
    StartRemoveLeaf(im_core::group::MemberId),
    RemovePassword(Zeroizing<String>),
    /// The code is a secret; the name is for the new device.
    JoinDevice {
        code: Zeroizing<String>,
        name: String,
    },
    /// Accepts (true) or rejects (false) the device link.
    ConfirmLink(bool),
    /// Asks the primary again for the older messages of the chats.
    AskHistory,
    /// Opens saved messages; the chat comes at its first open.
    OpenSaved,
    /// The state of the backups (`/backup`).
    ShowBackup,
    /// Makes a new recovery key and shows its words once.
    StartRecoveryKey,
    /// The guide of a restore again.
    ShowGuide,
    /// Asks for the words of the recovery key on a device that lives.
    StartTakeRoots,
    /// These 24 words.
    TakeRoots(Zeroizing<String>),
    /// The person does not have these words any more.
    LostWords,
    /// Yes to a new key that loses chats (`Panel::KeyLoss`).
    AcceptLoss,
    /// The three asked words: the key starts to work.
    RecoveryWords(Zeroizing<String>),
    BackupFolder(std::path::PathBuf),
    BackupNow,
    BackupLater,
    /// Writes one backup file into this directory, to send it.
    ShareBackup(std::path::PathBuf),
    /// The person sent that file, or did not.
    BackupSent(bool),
    /// Reads the chats of a backup file into a new profile.
    Restore {
        file: std::path::PathBuf,
        words: Zeroizing<String>,
    },
    /// From the restored chats to the setup of a server, and back.
    ShowSetup,
    ReadRestored,
    /// Asks a member of the active group for access to its server. In
    /// a direct chat the name is empty or names the other person.
    AskAccess(String),
    /// The same as `AskAccess`, for a member by its ID.
    AskAccessOf(MemberId),
    /// Offers a member of the active group access on an own server.
    OfferAccess(String),
    /// The same as `OfferAccess`, for a member by its ID.
    OfferAccessOf(MemberId),
    /// Answers the open ask or offer to this person in the active
    /// chat. A name picks the asker when more than one is open.
    AnswerAsk(Option<String>, bool),
    /// The same as `AnswerAsk`, for an ask by its ID.
    AnswerAskOf(Token, bool),
    /// Cancels the open own ask of the active chat.
    CancelAsk,
    /// The same as `CancelAsk`, for an ask by its ID.
    CancelAskOf(Token),
}
