mod adopt;
mod appearance;
mod asks;
mod backup;
mod backup_state;
mod bring_back;
mod chain;
mod comeback;
mod delete;
mod devices;
mod direct_tokens;
mod gateway;
mod gateway_alias;
mod gateways;
mod group;
mod history;
mod history_move;
mod join;
mod kept;
mod key_copy;
mod keycheck;
mod names;
mod own_data;
mod restore;
mod return_record;
mod saved;
mod state;
mod sync;
mod tokens;
mod tor;
mod transfer;
mod tree_object;
mod watch;

pub use appearance::{
    Appearance, AppearanceField, Colors, CHAT_CIRCLE_COUNT,
};
pub use asks::{AccessFailure, AskEnd, AskView, ASK_LIFE};
pub use backup::ArchiveJob;
pub use backup_state::{BackupProblem, BackupView};
#[cfg(feature = "test-hooks")]
pub use bring_back::{FalseAnswer, LostLeaf};
pub use comeback::ReturnState;
pub use devices::{DeviceProblem, DeviceView, LinkView};
pub use gateway::{
    AccessProblem, GatewayId, GatewayProblem, ServerKey,
    CHOOSE_SERVER_TEXT,
};
pub use gateways::{single, Connector};
pub use group::{ChatServerDown, GroupProblem, InviteOptions};
pub use history_move::{HistoryPhase, HistoryView};
pub use kept::Roots;
#[cfg(feature = "test-hooks")]
pub use key_copy::open_key_copy;
pub use restore::{delete_restored, restore, restored_views, Restore};
pub use tokens::{GRANT_LIFE, PERSONAL_LIFE};
pub use tor::{
    bridges as vault_bridges, check_bridges,
    set_bridges as set_vault_bridges, BridgeProblem, Bridges,
};
pub use transfer::{TransferProgress, TransferState, TransferView};
pub use watch::{WatchPlan, WatchTarget, WATCH_FEATURE};

use crate::{
    chat_crypto,
    group::{
        contact::{
            seal_request, ContactCode, DeviceLinkCode, ExpiredCode,
            JoinRequest, NewerCode, UnsupportedCode, LIFETIME,
            REQUEST_VERSION,
        },
        extension::{valid_note, valid_title},
        new_identity, AnswerRef, GroupKind, GroupState, InviteKind,
        MemberId, Rights, Role,
    },
    identity::request_symbols,
    mailbox::ServiceError,
    vault::{random_bytes, Vault},
};
use anyhow::{anyhow, ensure, Result};
use gateway::Gateway;
use gateways::Mailboxes;
use im_wire::{
    voucher::{VoucherCode, VoucherError},
    Blob, Code, Fixed, Hash, Operation, Reply, Token, MAX_TEXT,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use state::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use tls_codec::Serialize as TlsSerialize;
use zeroize::Zeroizing;

pub type ChatId = String;
pub type MessageId = String;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionInfo {
    pub endpoint: String,
    pub pin: Token,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Verification {
    Unverified,
    Verified,
    KeyChanged,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Delivery {
    Queued,
    ServerAccepted,
    PeerReceived,
    Failed,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Setup {
    Pending,
    Ready,
    Expired,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Problem {
    Unauthorized,
    Expired,
    Quota,
    Unavailable,
    Invalid,
    Conflict,
    RetentionExpired,
    /// The server no longer has records that this group member did
    /// not read, so the group is read-only.
    MissedHistory,
    ProfileFull,
    OutboxFull,
    Changed,
    Removed,
    EnrollmentRejected,
    /// The peer deleted this direct chat.
    PeerLeft,
    /// The profile has no way to pay for a new log on this gateway.
    NoAccess,
    /// The server refuses more tokens for new chats.
    ChatLimit,
    /// The server takes only newer versions of the protocol.
    Upgrade,
    /// The asked member's app cannot give access yet.
    OldPeer,
    /// The gateway has no invitation left for this person now.
    NoBudget,
    /// The gateway refused the right of a grant.
    Refused,
    /// The profile has access but no registration: no invitations.
    NoRegistration,
    /// The asker has a registration on the asked gateway already.
    HasAccess,
    /// A manager of the group refused the join request.
    RequestRefused,
    /// The join attempt ended by its time with no answer.
    NoAnswer,
    /// The welcome of an add is above `MAX_ANSWER`: a group this large
    /// cannot add a person by a link.
    GroupTooLarge,
    /// The tree of the group that the welcome named is gone from the
    /// server, or it does not match: the join cannot go on.
    GroupTreeMissing,
    /// The group has no room for one more person or device.
    GroupFull,
    /// A commit took this device from the chat by mistake; the primary
    /// adds it again.
    Lost,
    /// A commit took the primary from the chat by mistake; no device
    /// adds it again.
    LostPrimary,
    /// The person came back with a recovery key on another device, and
    /// this one is out of the chat.
    Replaced,
    /// The server has an onion address and Tor is not ready.
    WaitingForTor,
    /// This server's transport is being established independently.
    Connecting,
}

/// The line of a chat that a commit took this device from.
pub const LOST_TEXT: &str = "This device was taken from this chat. It \
    comes back when your main device is online.";

/// The line of a chat that a commit took the primary from.
pub const LOST_PRIMARY_TEXT: &str = "This device was taken from this \
    chat by mistake. Leave the chat and ask a member to add you again.";

impl Problem {
    pub fn description(self) -> &'static str {
        match self {
            Self::Unauthorized => "Write permission rejected",
            Self::Expired => "Write grant expired; create a new chat",
            Self::Quota => "Service quota reached",
            Self::Unavailable => "Service unavailable",
            Self::Invalid => "Service rejected request",
            Self::Conflict => "Envelope conflict; delivery stopped",
            Self::RetentionExpired => "Outbox retention expired",
            Self::MissedHistory => "Missed group history",
            Self::ProfileFull => "Local profile capacity reached",
            Self::OutboxFull => "Local outbox is full",
            Self::Changed => "The group changed; try again",
            Self::Removed => "You are no longer in this group",
            Self::PeerLeft => "The other person left this chat",
            Self::NoAccess => gateway::NO_ACCESS_TEXT,
            Self::ChatLimit => "Chat limit of this server reached",
            Self::Upgrade => "Update the app to use this server",
            Self::OldPeer => AccessProblem::OldPeer.description(),
            Self::NoBudget => AccessProblem::NoBudget.description(),
            Self::Refused => AccessProblem::Refused.description(),
            Self::NoRegistration => {
                AccessProblem::NoRegistration.description()
            }
            Self::HasAccess => AccessProblem::HasAccess.description(),
            Self::RequestRefused => "Your request to join was refused",
            Self::NoAnswer => "The invitation ended with no answer",
            Self::GroupTooLarge => {
                "This group is too large to add a person by a link"
            }
            Self::GroupFull => "This group is full",
            Self::GroupTreeMissing => {
                "The data of the group for this join is gone; ask for a \
                 new invitation"
            }
            Self::Lost => LOST_TEXT,
            Self::LostPrimary => LOST_PRIMARY_TEXT,
            Self::Replaced => {
                "This profile was restored on another device"
            }
            Self::WaitingForTor => "Waiting for Tor",
            Self::Connecting => "Connecting",
            Self::EnrollmentRejected => {
                "Enrollment rejected; enroll again with the current secret"
            }
        }
    }

    pub fn from_error(error: &anyhow::Error) -> Option<Self> {
        if let Some(ClientProblem(problem)) = error.downcast_ref() {
            return Some(*problem);
        }
        if let Some(problem) = error.downcast_ref::<AccessProblem>() {
            return Some(match problem {
                AccessProblem::NoAccess => Self::NoAccess,
                AccessProblem::OldPeer => Self::OldPeer,
                AccessProblem::NoBudget => Self::NoBudget,
                AccessProblem::Refused => Self::Refused,
                AccessProblem::NoRegistration => Self::NoRegistration,
                AccessProblem::HasAccess => Self::HasAccess,
            });
        }
        error.downcast_ref::<ServiceError>().map(|error| match &error.0 {
            im_wire::Code::Unauthorized => Self::Unauthorized,
            im_wire::Code::Expired => Self::Expired,
            im_wire::Code::Quota => Self::Quota,
            im_wire::Code::Unavailable => Self::Unavailable,
            im_wire::Code::Invalid => Self::Invalid,
            im_wire::Code::Conflict => Self::Conflict,
            im_wire::Code::Closed => Self::Expired,
            im_wire::Code::Upgrade => Self::Upgrade,
        })
    }
}

/// The problem of a code that cannot be read or is expired.
fn code_problem(error: anyhow::Error) -> anyhow::Error {
    if error.is::<UnsupportedCode>() {
        return JoinProblem::Unsupported.into();
    }
    if error.is::<NewerCode>() {
        return JoinProblem::Newer.into();
    }
    if error.is::<DeviceLinkCode>() {
        return JoinProblem::LinkCode.into();
    }
    match error.downcast_ref::<ExpiredCode>() {
        Some(ExpiredCode { kind: GroupKind::Group }) => {
            JoinProblem::Expired.into()
        }
        _ => JoinProblem::Invalid.into(),
    }
}

/// What a code names, read without the network and without a vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodePreview {
    /// A direct chat. `note` is the note of the inviter, if the code
    /// holds one; `access` is true when the code gives a right.
    Direct { note: Option<String>, access: bool },
    /// A group, with its title. `at_once` is true for a one-time code:
    /// it admits with no approval, so a note is read by nobody.
    Group { title: String, at_once: bool },
    /// A voucher of an operator: it gives access to the server, not a
    /// chat. `server` is the host of its endpoint.
    Voucher { server: String },
}

/// The input of a new direct chat: the local name of the chat for its
/// creator and the optional note for the receiver of the code.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewDirect {
    /// The local name. It has the rules of a local label, and it is not
    /// empty. It never leaves the device.
    pub name: String,
    /// The note of the code, with the rules of `valid_note`.
    pub note: Option<String>,
}

impl NewDirect {
    /// The trimmed name and the note, or an error. Nothing is made on
    /// the server before this check.
    fn checked(&self) -> Result<(String, Option<String>)> {
        let name = self.name.trim();
        ensure!(valid_title(name), "invalid chat name");
        let note = self.note.as_deref().map(str::trim);
        if let Some(note) = note {
            ensure!(valid_note(note), "invalid note");
        }
        Ok((name.to_owned(), note.map(str::to_owned)))
    }
}

/// Reads a code and says what it names. An unknown or damaged code is a
/// `JoinProblem`. An expired direct code still previews.
pub fn preview_code(text: &str) -> Result<CodePreview, JoinProblem> {
    if let Ok(voucher) = VoucherCode::decode_checked(text.trim()) {
        let server = gateway::host_of(&voucher.endpoint).to_owned();
        return Ok(CodePreview::Voucher { server });
    }
    let code =
        ContactCode::read(text.trim()).map_err(
            |error| match code_problem(error).downcast::<JoinProblem>() {
                Ok(problem) => problem,
                Err(_) => JoinProblem::Invalid,
            },
        )?;
    Ok(match (&code.admission, code.title) {
        (Some(admission), Some(title)) => CodePreview::Group {
            title,
            at_once: admission.kind == InviteKind::Once,
        },
        _ => CodePreview::Direct {
            note: code.note,
            access: code.right.is_some(),
        },
    })
}

#[derive(Debug)]
pub struct ClientProblem(pub Problem);

impl fmt::Display for ClientProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.description())
    }
}

impl std::error::Error for ClientProblem {}

#[derive(Clone)]
pub struct MessageView {
    pub id: MessageId,
    pub outgoing: bool,
    pub text: String,
    pub timestamp: u64,
    pub delivery: Delivery,
    /// The alias or local name of the sender of an incoming group text.
    pub sender: Option<String>,
    /// The member who sent an incoming group text. A view finds the
    /// member by it, as two members can have the same shown name.
    pub sender_id: Option<MemberId>,
    /// The own name of the sender, as a hint.
    pub sender_own_name: Option<String>,
    /// Another member uses the same own name as the sender.
    pub sender_clash: bool,
    /// The text was deleted; `text` is then empty.
    pub deleted: bool,
    /// The own client may delete this message.
    pub can_delete: bool,
    /// The text of a system line of a group change; none for a message.
    pub event: Option<String>,
}

#[derive(Clone)]
pub struct MemberView {
    pub id: MemberId,
    /// A local name; it never leaves this device.
    pub name: String,
    /// The name that the member set; only a hint after `name`.
    pub own_name: Option<String>,
    /// A local alias that replaces `name` on the screen.
    pub alias: Option<String>,
    /// Another member uses the same own name.
    pub name_clash: bool,
    pub role: Role,
    pub verified: bool,
    pub own: bool,
    /// The verification code with this member; empty for the own entry.
    pub code: String,
    /// The number of devices of this member.
    pub devices: usize,
    /// The member named `access-v1`: its app can take an ask or an
    /// offer of access.
    pub access: bool,
}

/// The other person of a direct chat and whether its app takes an ask
/// or an offer of access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerAccess {
    pub id: MemberId,
    pub access: bool,
}

/// A join request that waits for a manager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestView {
    /// The local name of the joiner.
    pub name: String,
    /// The note of the joiner; only a valid note shows.
    pub note: Option<String>,
    /// The symbols that the joiner sees too.
    pub code: [usize; 12],
}

/// The request code of an own group attempt that waits, from the
/// signature key of the own key package and the expected group.
fn waiting_code(chat: &Chat) -> Option<[usize; 12]> {
    if !matches!(
        chat.stage,
        Stage::PreparingGroupJoin { .. }
            | Stage::Joining { group: true, .. }
    ) {
        return None;
    }
    let pending = chat.pending_join.as_ref()?;
    let package = sync::valid_package(pending.package.data()).ok()?;
    Some(request_symbols(
        &pending.group_id.0,
        package.leaf_node().signature_key().as_slice(),
    ))
}

#[derive(Clone)]
pub struct InviteView {
    pub kind: InviteKind,
    pub uses_left: u32,
    pub expires_at: u64,
    pub approval: bool,
}

#[derive(Clone)]
pub struct ChatView {
    pub id: ChatId,
    /// From a backup: only to read, on this device only.
    pub restored: bool,
    /// Saved messages: the notes of the person to self.
    pub saved: bool,
    pub label: String,
    pub setup: Setup,
    pub verification: Verification,
    pub verification_code: String,
    pub messages: Vec<MessageView>,
    pub draft: String,
    pub problem: Option<Problem>,
    pub unread: usize,
    pub first_unread: Option<usize>,
    pub kind: GroupKind,
    /// The group title; empty for a direct chat.
    pub title: String,
    /// The own role in a group.
    pub role: Option<Role>,
    pub members: Vec<MemberView>,
    /// The join requests that wait for approval.
    pub requests: Vec<RequestView>,
    /// While the own group attempt waits: the code that the approver
    /// sees with the request, so that both sides can compare it.
    pub request_code: Option<[usize; 12]>,
    pub invites: Vec<InviteView>,
    /// The own rights in a group; none in a direct chat.
    pub rights: Rights,
    /// The rights that the admin role gives in this group.
    pub admin_rights: Rights,
    /// The server showed this member a different group history.
    pub history_differs: bool,
    /// The own name in this group, if one is set.
    pub own_name: Option<String>,
    /// The shown name of the gateway of the chat.
    pub gateway: String,
    /// The profile has access on the gateway of the chat: it can make
    /// a log there (an invitation, a link).
    pub can_create: bool,
    /// The asks for access of this person and to this person, and the
    /// offers to this person.
    pub asks: Vec<AskView>,
    /// The other person of a direct chat, to ask or offer access.
    pub peer_access: Option<PeerAccess>,
    /// The persons that lost all devices and wait for an old client of
    /// another member.
    pub return_waits: Vec<ReturnWait>,
    /// This client comes back into the chat with a restored backup.
    pub returning: Option<ReturnState>,
    /// This client came back into a group, and no known person but the
    /// maker of the welcome wrote since: the name of the maker, who can
    /// have made a false group.
    pub unproved: Option<String>,
}

/// One server of the profile, as the screens show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatewayView {
    /// A reply was received in a completed sync in this open session.
    pub confirmed: bool,
    pub key: ServerKey,
    /// Why local removal is blocked; None means it is currently unused.
    pub remove_problem: Option<&'static str>,
    /// A device-local display name, independent of the endpoint and pin.
    pub alias: Option<String>,
    pub id: GatewayId,
    pub name: String,
    pub endpoint: String,
    pub registered: bool,
    /// This profile can create a log here, including enrollment access.
    pub can_create: bool,
    pub chat_tokens: usize,
    /// The last network problem of a sync; none after a good pass.
    pub problem: Option<Problem>,
    /// Why new chats on this gateway are stopped.
    pub halted: Option<GatewayProblem>,
    /// The chat whose record showed the other key.
    pub halted_chat: Option<ChatId>,
    /// The last `Balance` reply of the gateway: the invitations left
    /// and the time of the next step. Kept in memory only; none until
    /// the first read in this process.
    pub invite_balance: Option<(u32, u64)>,
    /// The balance came with the delay of a person who joined by an
    /// invitation: `next_at` is the end of that delay.
    pub invite_delayed: bool,
    /// The server of the self-group log, or its bootstrap candidate.
    /// This marker grants no default for creation of new chats.
    pub self_group: bool,
}

impl GatewayView {
    pub fn display_name(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }

    /// The server has an onion address: it is reached only through Tor.
    pub fn via_tor(&self) -> bool {
        crate::mailbox::is_onion_endpoint(&self.endpoint)
    }
}

/// An own device that the primary brought back into a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnView {
    pub device: String,
    pub chat: String,
    /// When the primary brought it back, in unix seconds.
    pub at: u64,
}

#[derive(Clone)]
pub struct Snapshot {
    pub chats: Vec<ChatView>,
    pub own_label: String,
    /// The endpoint of the first gateway.
    pub server: String,
    /// The gateways of the profile, by ID.
    pub gateways: Vec<GatewayView>,
    /// The chat of the main window at the last close, if it is there.
    pub last_chat: Option<ChatId>,
    /// The devices of this person; empty with no self group.
    pub devices: Vec<DeviceView>,
    /// The profile has a self group. A profile that started from a code
    /// has none until it gets access.
    pub has_self: bool,
    /// At least one server grants creation access, including enrollment.
    /// Invitation budgets and each server's availability are separate.
    pub has_access: bool,
    /// The open link code of the primary.
    pub link: Option<LinkView>,
    /// The SAS of a new device while it waits for the primary.
    pub link_sas: Option<String>,
    /// Another own device removed this one: its sync stopped.
    pub removed: bool,
    /// The self log refused the appends of this device in 3 passes in
    /// a row: another device may have taken it.
    pub self_log_closed: bool,
    /// The shown name of a device that this device tried to remove:
    /// another device rotated the tokens first, and the removal went.
    pub removal_lost: Option<String>,
    /// The last returns of own devices into chats, the oldest first
    /// (the primary only).
    pub returns: Vec<ReturnView>,
    /// The chats that a new device did not join yet.
    pub transfers: Vec<TransferView>,
    /// The move of the older history to this device, while it runs.
    pub history: Option<HistoryView>,
    /// A warning shows before a code goes into a chat (the default).
    pub code_warning: bool,
    /// The chats of a restore that wait for a member to come online.
    pub returning: usize,
    /// The person came back on another device: this one is an old one.
    pub replaced: bool,
    /// The guide of a restore: none with no restore that brought keys;
    /// true until the person closes it.
    pub guide: Option<bool>,
}

/// A person that cannot come back into a chat yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReturnWait {
    pub name: String,
    /// The other members that must update their client first.
    pub late: Vec<String>,
    /// The lost device itself is too old, and it never updates: only a
    /// new invitation helps.
    pub never: bool,
}

pub const MAX_LABEL: usize = 64;

/// Why an invitation cannot be used. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinProblem {
    Invalid,
    OwnInvitation,
    Used,
    Expired,
    /// A code of an older format.
    Unsupported,
    /// A code of a newer version.
    Newer,
    /// A device link code: it is for a new device, not for a chat.
    LinkCode,
    /// A note with a one-time group code, which admits with no approval.
    NoNoteAtOnce,
}

impl JoinProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::Invalid => {
                "Invitation is damaged or expired; ask for a new code"
            }
            Self::OwnInvitation => {
                "This is your own invitation; use it in the other client"
            }
            Self::Used => "This invitation was already used",
            Self::Expired => "This invitation is used up or expired",
            Self::Unsupported => {
                "This code is from an older version; ask for a new code"
            }
            Self::LinkCode => {
                "This is a device link code. Use it on your new device."
            }
            Self::Newer => {
                "This code is from a newer version; update the app"
            }
            Self::NoNoteAtOnce => {
                "This code admits you at once; nobody reads a note"
            }
        }
    }
}

impl std::fmt::Display for JoinProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for JoinProblem {}

/// Why a voucher cannot be used. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedeemProblem {
    /// The code is damaged or the gateway does not know it.
    Invalid,
    Used,
    /// The gateway is at its daily number of new people.
    Full,
    /// This profile has a registration on this gateway.
    Registered,
    /// The reply did not come. The same code can be tried again.
    Lost,
    /// The right of the code ended.
    Ended,
    /// The gateway shows another key than the code names for the same
    /// period. Nothing is used and nothing is stopped.
    Split,
    /// The code is from an older version of the app.
    Older,
    /// The code is from a newer version of the app.
    Newer,
}

impl RedeemProblem {
    fn from_code_error(error: VoucherError) -> Self {
        match error {
            VoucherError::Invalid => Self::Invalid,
            VoucherError::Older => Self::Older,
            VoucherError::Newer => Self::Newer,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Invalid => "This code is damaged; ask for a new code",
            Self::Used => "This code was used; ask for another",
            Self::Full => {
                "This server takes no new people today; try again tomorrow"
            }
            Self::Registered => "You already have access to this server",
            Self::Ended => "This code has ended; ask for a new code",
            Self::Split => {
                "This server showed you a different token key than \
                 the code names; the code was not used"
            }
            Self::Lost => {
                "The server did not answer; try the same code again \
                 in a while"
            }
            Self::Older => {
                "This code is from an older version; ask for a new code"
            }
            Self::Newer => {
                "This code is from a newer version; update the app"
            }
        }
    }
}

impl std::fmt::Display for RedeemProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for RedeemProblem {}

// Characters that can change how a terminal or a list shows nearby text.
pub fn unsafe_display_char(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{061c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

pub struct Client {
    vault: Vault,
    mailboxes: Mailboxes,
    /// The problem of each gateway that was down in the last sync.
    status: BTreeMap<GatewayId, Problem>,
    /// A verified final history part received during this open session.
    history_received: bool,
    /// An explicit history request in this session awaits its response.
    history_request_pending: bool,
    /// The gateways that refused the smallest batch of tokens. They
    /// get no more `Issue` in this process.
    dry: BTreeSet<GatewayId>,
    /// The gateways whose key list this process checked.
    keyed: BTreeSet<GatewayId>,
    /// The last `Balance` reply of each gateway and when it came.
    balances: BTreeMap<GatewayId, tokens::Balance>,
    /// The last join found the right of its code already used: the
    /// chat opened, the access did not.
    right_used: bool,
    /// The chats of an earlier backup, read once.
    restored: std::cell::OnceCell<restore::Restored>,
    /// The longest pause after the add of a device to a chat.
    link_pause: std::time::Duration,
    /// The shortest pause, in seconds.
    link_pause_min: u64,
    /// The person wants no new file after a restore now. It lives in
    /// memory only, so the next start asks again.
    renew_later: bool,
    /// A test code that the next device add append fails with.
    #[cfg(feature = "test-hooks")]
    refuse_append: Option<im_wire::Code>,
    /// A test code and a count: the next `RotateTokens` requests fail.
    #[cfg(feature = "test-hooks")]
    refuse_rotate: Option<(im_wire::Code, u8)>,
    /// A test code that the next self log event append fails with.
    #[cfg(feature = "test-hooks")]
    refuse_self_append: Option<im_wire::Code>,
    /// A test code that each self log event append fails with, until
    /// a test clears it.
    #[cfg(feature = "test-hooks")]
    refuse_self_appends: Option<im_wire::Code>,
    /// The self log was read after the last counted refusal, so a
    /// refused self append may count (`OwnDevices::self_refusals`).
    self_read: bool,
    /// A test switch: the rekey of the own leaf does not start.
    #[cfg(feature = "test-hooks")]
    hold_rekey: bool,
    /// A test switch: this device tells no own leaves (`Leaves`).
    #[cfg(feature = "test-hooks")]
    hold_leaves: bool,
    /// A test switch: stop after the append of the rekey commit.
    #[cfg(feature = "test-hooks")]
    stop_after_rekey: bool,
    /// A test switch: the primary gives no self log tokens.
    #[cfg(feature = "test-hooks")]
    hold_tokens: bool,
    /// A test switch: stop after the rotation of the self log tokens.
    #[cfg(feature = "test-hooks")]
    stop_after_self_rotation: bool,
    /// A test switch: stop after the rotation of the group tokens.
    #[cfg(feature = "test-hooks")]
    stop_after_group_rotation: bool,
    /// A test switch: stop after the join of a return.
    #[cfg(feature = "test-hooks")]
    stop_after_return: bool,
    /// A test switch: stop before each part of a tree upload.
    #[cfg(feature = "test-hooks")]
    stop_before_tree_part: bool,
    /// A test switch: stop after the service took the new tokens of a
    /// direct chat, before this device saves them.
    #[cfg(feature = "test-hooks")]
    stop_after_direct_rotation: bool,
    /// A test switch: the reply to the next append of an own `tokens`
    /// record is lost after the service keeps the record.
    #[cfg(feature = "test-hooks")]
    lose_tokens_reply: bool,
    /// A test switch: after the lost reply, the self log cannot be
    /// reached until the next sync.
    #[cfg(feature = "test-hooks")]
    self_offline: bool,
    /// A test switch: the next leave proposal append of a departing
    /// chat fails. With true, the server keeps the record.
    #[cfg(feature = "test-hooks")]
    fail_departure: Option<bool>,
    /// A test switch: the primary takes no `lost` record.
    #[cfg(feature = "test-hooks")]
    hold_returns: bool,
    /// The `lost` records that this primary took, in this process.
    #[cfg(feature = "test-hooks")]
    lost_taken: usize,
}

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

/// A random read token for the answer of a join post. The post names
/// its hash, the same hash that the server checks in `FetchAnswer`.
pub(crate) fn new_read() -> Result<Token> {
    Ok(Fixed(random_bytes::<32>()?))
}

/// Only the enrollment secret can be wrong when a new log is refused.
/// `tnomd --setup` makes a new one, so the person needs a clear way out.
fn enrollment_error(error: anyhow::Error) -> anyhow::Error {
    match error.downcast_ref::<ServiceError>() {
        Some(ServiceError(Code::Unauthorized)) => {
            ClientProblem(Problem::EnrollmentRejected).into()
        }
        _ => error,
    }
}

/// A message as the screens show it. `coming` is the device that the
/// older messages come from.
fn message_view(
    chat: &Chat,
    message: &state::History,
    coming: Option<&str>,
) -> MessageView {
    let sender = message.sender.as_ref();
    MessageView {
        id: message.id.clone(),
        outgoing: message.outgoing,
        text: message.text.clone(),
        timestamp: message.timestamp,
        delivery: message.delivery,
        sender: sender.map(|member| names::shown(chat, member)),
        sender_id: message.sender.clone(),
        sender_own_name: sender
            .and_then(|member| names::own_name(chat, member))
            .map(str::to_owned),
        sender_clash: sender
            .is_some_and(|member| names::clash(chat, member)),
        deleted: message.deleted,
        can_delete: delete::allowed(chat, message, delete::Actor::Own),
        event: message.event.as_ref().map(|event| match (event, coming) {
            (GroupEvent::MovedHere, Some(device)) => {
                names::coming_line(device)
            }
            _ => names::event_line(chat, event),
        }),
    }
}

impl Client {
    /// Defer transport setup during worker background network work.
    /// The profile and all RPC handling stay on its owning worker.
    pub fn background_connections(&mut self, enabled: bool) -> Result<()> {
        self.mailboxes.background(enabled);
        if enabled {
            let state = self.state()?;
            self.mailboxes.prepare(&state);
        }
        Ok(())
    }

    pub fn connections_changed(&mut self) -> bool {
        self.mailboxes.changed()
    }

    pub fn pause_connections(&mut self) {
        self.mailboxes.pause();
    }

    /// An explicit Send bypasses dial backoff for its own server only.
    pub fn retry_chat_connection(&mut self, chat: &ChatId) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(chat)?;
        let gateway = state.gateway(state.chats[index].gateway)?;
        self.mailboxes.retry(&gateway.connection);
        Ok(())
    }
    pub fn connection(vault: &Vault) -> Result<Option<ConnectionInfo>> {
        let Some(state) = vault.get::<State>(STATE)? else {
            return Ok(None);
        };
        let first = state.first_gateway()?;
        // A first link or a voucher that did not finish leaves this
        // state. It is no profile: setup resumes.
        if state.unfinished()? {
            return Ok(None);
        }
        Ok(Some(first.connection.clone()))
    }

    pub fn initialize(
        mut vault: Vault,
        connector: Box<dyn Connector>,
        connection: ConnectionInfo,
        enrollment: Token,
    ) -> Result<Self> {
        Self::ensure_no_profile(&mut vault)?;
        let mut gateway = Gateway::new(0, connection);
        gateway.enrollment = Some(enrollment.clone());
        let state = State {
            gateways: vec![gateway],
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: None,
        };
        let mut mailboxes = Mailboxes::new(connector);
        let reply = mailboxes
            .get(&state, 0)?
            .request(Operation::CheckEnrollment { enrollment })?;
        ensure!(
            matches!(reply, Reply::Done),
            "unexpected service response"
        );
        vault.transaction(|conn| state.save(conn))?;
        Ok(Self::from_parts(vault, mailboxes))
    }

    /// A setup overwrites the state, so it needs a vault with no profile.
    /// The state of a setup that did not finish is none.
    fn ensure_no_profile(vault: &mut Vault) -> Result<()> {
        ensure!(
            Self::connection(vault)?.is_none()
                && !vault.transaction(state::has_foreign_records)?,
            "profile could not open"
        );
        Ok(())
    }

    fn from_parts(vault: Vault, mailboxes: Mailboxes) -> Self {
        Self {
            vault,
            mailboxes,
            status: BTreeMap::new(),
            history_received: false,
            history_request_pending: false,
            dry: BTreeSet::new(),
            keyed: BTreeSet::new(),
            balances: BTreeMap::new(),
            right_used: false,
            restored: std::cell::OnceCell::new(),
            link_pause: transfer::MAX_PAUSE,
            link_pause_min: transfer::MIN_PAUSE,
            renew_later: false,
            #[cfg(feature = "test-hooks")]
            refuse_append: None,
            #[cfg(feature = "test-hooks")]
            refuse_rotate: None,
            #[cfg(feature = "test-hooks")]
            refuse_self_append: None,
            #[cfg(feature = "test-hooks")]
            refuse_self_appends: None,
            self_read: false,
            #[cfg(feature = "test-hooks")]
            hold_rekey: false,
            #[cfg(feature = "test-hooks")]
            hold_leaves: false,
            #[cfg(feature = "test-hooks")]
            stop_after_rekey: false,
            #[cfg(feature = "test-hooks")]
            hold_tokens: false,
            #[cfg(feature = "test-hooks")]
            stop_after_self_rotation: false,
            #[cfg(feature = "test-hooks")]
            stop_after_group_rotation: false,
            #[cfg(feature = "test-hooks")]
            stop_after_return: false,
            #[cfg(feature = "test-hooks")]
            stop_before_tree_part: false,
            #[cfg(feature = "test-hooks")]
            stop_after_direct_rotation: false,
            #[cfg(feature = "test-hooks")]
            lose_tokens_reply: false,
            #[cfg(feature = "test-hooks")]
            self_offline: false,
            #[cfg(feature = "test-hooks")]
            fail_departure: None,
            #[cfg(feature = "test-hooks")]
            hold_returns: false,
            #[cfg(feature = "test-hooks")]
            lost_taken: 0,
        }
    }

    /// Makes a new profile whose first gateway comes from a voucher.
    /// The state with the secret of the registration is saved before
    /// the request. A try that got no answer is resumed by the same
    /// code. A refused code leaves a state that is no profile.
    pub fn initialize_with_voucher(
        mut vault: Vault,
        connector: Box<dyn Connector>,
        code: &str,
    ) -> Result<Self> {
        let code = VoucherCode::decode_checked(code)
            .map_err(RedeemProblem::from_code_error)?;
        let connection =
            ConnectionInfo { endpoint: code.endpoint, pin: code.pin };
        let stored = vault.get::<State>(STATE)?;
        let state = match stored {
            Some(old) => {
                ensure!(old.unfinished()?, "profile could not open");
                // A state of another gateway is dropped with its secret.
                if old.first_gateway()?.connection.pin == connection.pin {
                    old
                } else {
                    Self::voucher_state(connection)
                }
            }
            None => {
                ensure!(
                    !vault.transaction(state::has_foreign_records)?,
                    "profile could not open"
                );
                Self::voucher_state(connection)
            }
        };
        vault.transaction(|conn| state.save(conn))?;
        let mut client =
            Self::from_parts(vault, Mailboxes::new(connector));
        let id = state.first_gateway()?.id;
        client
            .redeem_voucher(&state, id, code.right, true, None, false)?;
        client.keyed.insert(id);
        client.want_self(id)?;
        // The token for the self group is in the stock. A failure here
        // does not undo the registration: a later sync or link makes the group.
        let _ = client.create_self();
        Ok(client)
    }

    fn voucher_state(connection: ConnectionInfo) -> State {
        State {
            gateways: vec![Gateway::new(0, connection)],
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: None,
        }
    }

    /// Uses a voucher on a gateway of this profile, or adds the gateway.
    /// A gateway takes one registration for each profile. A new gateway
    /// stays in the profile when the voucher fails after the request
    /// was prepared: it holds the secret of the try.
    pub fn redeem(&mut self, code: &str) -> Result<GatewayId> {
        let code = VoucherCode::decode_checked(code)
            .map_err(RedeemProblem::from_code_error)?;
        let connection =
            ConnectionInfo { endpoint: code.endpoint, pin: code.pin };
        self.redeem_on(connection, code.right, None)
    }

    /// The redeem of a voucher or of a right on the gateway of
    /// `connection`. `named` holds the key IDs that a right names.
    fn redeem_on(
        &mut self,
        connection: ConnectionInfo,
        right: Token,
        named: Option<tokens::Named>,
    ) -> Result<GatewayId> {
        let mut state = (*self.state()?).clone();
        let known = state.gateway_by_pin(&connection.pin);
        if let Some(id) = known {
            ensure!(
                state.gateway(id)?.registration.is_none(),
                RedeemProblem::Registered
            );
        }
        let id = state.add_gateway(connection.clone())?;
        // The token for the self group is asked on the gateway that
        // will hold it: the lowest one with access.
        let extra = state.own.is_none()
            && state.self_gateway().is_none_or(|lowest| id <= lowest);
        // The secret of the registration goes on a connection of its
        // own: the shared one may carry chat traffic.
        let result = self.redeem_voucher(
            &state,
            id,
            right,
            extra,
            named.as_ref(),
            true,
        );
        if known.is_none() && result.is_err() {
            // A mailbox stays only for a gateway that the state holds.
            let held = self.state().is_ok_and(|now| {
                now.gateway_by_pin(&connection.pin) == Some(id)
            });
            if !held {
                self.mailboxes.forget(id);
            }
        }
        result?;
        self.keyed.insert(id);
        self.dry.remove(&id);
        if extra {
            self.want_self(id)?;
        }
        // A failure does not undo the registration; each sync tries
        // again.
        let _ = self.ensure_self();
        Ok(id)
    }

    /// Marks that the self group of this gateway is still to be made.
    fn want_self(&mut self, id: GatewayId) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            state.gateway_mut(id)?.self_wanted = true;
            state.save(conn)
        })
    }

    /// The retry of a self group that a voucher did not make: it runs
    /// in each sync, and only for a gateway marked by a voucher.
    pub(super) fn retry_self(&mut self) -> Result<()> {
        let state = self.state()?;
        let wanted = state.self_gateway().is_some_and(|id| {
            state.gateway(id).is_ok_and(|gateway| gateway.self_wanted)
        });
        if wanted {
            self.ensure_self()?;
        }
        Ok(())
    }

    /// Makes the self group when it is missing and a gateway gives
    /// access. A profile that started from a code has no self group
    /// until a voucher or an enrollment gives it a gateway.
    pub fn ensure_self(&mut self) -> Result<()> {
        let state = self.state()?;
        if state.has_self() || state.self_gateway().is_none() {
            return Ok(());
        }
        self.create_self()
    }

    /// Makes a new profile that has one chat and no secret: the first
    /// gateway is the one of a contact code or a group code. A joiner
    /// makes nothing on the server, so a person with no registration
    /// can start here. The profile has no self group and no access
    /// until a voucher, an enrollment, or the right of a personal
    /// code (`IMINV010`) gives it a gateway.
    ///
    /// The state with the gateway is saved before the join. A refusal
    /// of the code or of the server, also a refusal that came as an
    /// answer, removes the chat that the try made: the state is no
    /// profile and setup resumes. A try with no answer (the
    /// connection broke) keeps the chat of the attempt: the next sync
    /// goes on with it. A finished profile is never overwritten.
    /// This call gives the first error as an `Err` and drops the
    /// client; use `start_from_code` when a registered profile must
    /// stay open.
    pub fn initialize_from_code(
        vault: Vault,
        connector: Box<dyn Connector>,
        code: &str,
    ) -> Result<(Self, ChatId)> {
        let (client, joined) =
            Self::start_from_code(vault, connector, code)?;
        Ok((client, joined?))
    }

    /// Like `initialize_from_code`, but when the right of a personal
    /// code registered the profile and the join then failed, the
    /// profile is finished (it has access and a self group). The call
    /// then gives the opened client; the inner result holds the chat
    /// of a kept attempt (the next sync goes on with it) or else the
    /// error of the join. Any other failure is the outer
    /// `Err`, as before: no profile, setup resumes.
    pub fn start_from_code(
        mut vault: Vault,
        connector: Box<dyn Connector>,
        code: &str,
    ) -> Result<(Self, Result<ChatId>)> {
        // A link code starts a device, not a chat: it is no code here.
        if Self::link_connection(code.trim()).is_ok() {
            return Err(JoinProblem::Invalid.into());
        }
        let parsed =
            ContactCode::read(code.trim()).map_err(code_problem)?;
        let connection = ConnectionInfo {
            endpoint: parsed.endpoint.clone(),
            pin: parsed.pin.clone(),
        };
        let state = match vault.get::<State>(STATE)? {
            Some(old) => {
                ensure!(old.unfinished()?, "profile could not open");
                // A state of another gateway is dropped.
                if old.first_gateway()?.connection.pin == connection.pin {
                    old
                } else {
                    Self::voucher_state(connection)
                }
            }
            None => {
                ensure!(
                    !vault.transaction(state::has_foreign_records)?,
                    "profile could not open"
                );
                Self::voucher_state(connection)
            }
        };
        let mut state = state;
        // The mark is stored: a profile that leaves its only chat is
        // still no device that waits for a link.
        state.gateway_mut(state.first_gateway()?.id)?.from_code = true;
        vault.transaction(|conn| state.save(conn))?;
        let mut client =
            Self::from_parts(vault, Mailboxes::new(connector));
        match client.join(code) {
            Ok(id) => Ok((client, Ok(id))),
            Err(error) => {
                // An answer of the server or of the client ends the
                // try. No answer leaves the attempt.
                let ended = error.is::<ServiceError>()
                    || error.is::<JoinProblem>()
                    || error.is::<ClientProblem>()
                    || error.is::<AccessProblem>();
                if ended {
                    client.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        state.chats.clear();
                        state.save(conn)
                    })?;
                }
                // The right of the code may have registered the
                // profile: it is a profile now, with no chat.
                // A kept attempt resumes with the next sync.
                let state = client.state()?;
                if state.first_gateway()?.registration.is_some() {
                    let kept = state.chats.first().map(|c| c.id.clone());
                    return Ok((client, kept.ok_or(error)));
                }
                Err(error)
            }
        }
    }

    pub fn open(
        mut vault: Vault,
        connector: Box<dyn Connector>,
    ) -> Result<Self> {
        vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            names::refresh_cached_names(conn, &mut state)
        })?;
        Ok(Self::from_parts(vault, Mailboxes::new(connector)))
    }

    /// Replaces the enrollment secret after the service got a new one.
    /// The service checks it first, so a wrong value changes nothing.
    pub fn set_enrollment(&mut self, enrollment: Token) -> Result<()> {
        let state = self.state()?;
        let reply = self
            .mailboxes
            .get(&state, state.first_gateway()?.id)?
            .request(Operation::CheckEnrollment {
                enrollment: enrollment.clone(),
            })
            .map_err(enrollment_error)?;
        ensure!(
            matches!(reply, Reply::Done),
            "unexpected service response"
        );
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let id = state.first_gateway()?.id;
            state.gateway_mut(id)?.enrollment = Some(enrollment.clone());
            state.save(conn)
        })
    }

    /// The decodes and the SQL writes of the client state since the
    /// vault opened.
    #[cfg(feature = "test-hooks")]
    pub fn state_io(&self) -> crate::vault::RecordIo {
        self.vault.record_io(STATE)
    }

    /// The client state to read, shared with the cache of the vault: a
    /// read copies nothing. A change goes through `State::load` in a
    /// transaction.
    fn state(&self) -> Result<std::sync::Arc<State>> {
        self.vault
            .get_shared_with(STATE, State::fill_history)?
            .ok_or_else(|| anyhow!("stored client missing"))
    }

    /// Whether the last `join` found the right of its code used
    /// already: the join gave the chat only, no access.
    pub fn right_used(&self) -> bool {
        self.right_used
    }

    /// Creates a personal invitation on the only eligible server.
    /// Multiple eligible servers require `create_invitation_on`.
    pub fn create_invitation(
        &mut self,
        new: &NewDirect,
    ) -> Result<String> {
        let gateway = self.state()?.creation_gateway()?;
        self.create_invitation_on(gateway, new)
    }

    /// Creates a direct code on the only eligible server.
    /// Multiple eligible servers require `create_contact_on`.
    pub fn create_contact(&mut self, new: &NewDirect) -> Result<String> {
        let gateway = self.state()?.creation_gateway()?;
        self.create_contact_on(gateway, new)
    }

    /// The features that the server of a gateway names in its
    /// `hello`. One `hello` for each connection.
    pub fn server_features(
        &mut self,
        gateway: GatewayId,
    ) -> Result<std::collections::BTreeSet<String>> {
        let state = self.state()?;
        Ok(self.mailboxes.features(&state, gateway)?.clone())
    }

    /// Creates a code for a new direct chat on a gateway. The chat
    /// waits for one join request in its join box.
    pub fn create_contact_on(
        &mut self,
        gateway: GatewayId,
        new: &NewDirect,
    ) -> Result<String> {
        self.create_direct(gateway, new, false)
    }

    /// Creates a direct code that also holds a right to register on
    /// the gateway (a personal invitation, magic `IMINV010`). One
    /// invitation of the budget pays the right. The budget is checked
    /// before anything is made. The expiry of the code is the expiry
    /// of the right. A new person opens it at the first start.
    pub fn create_invitation_on(
        &mut self,
        gateway: GatewayId,
        new: &NewDirect,
    ) -> Result<String> {
        self.create_direct(gateway, new, true)
    }

    fn create_direct(
        &mut self,
        gateway: GatewayId,
        new: &NewDirect,
        with_right: bool,
    ) -> Result<String> {
        let (name, note) = new.checked()?;
        if with_right {
            self.need_invitation(gateway)?;
        }
        let state = self.state()?;
        ensure!(
            state.chats.len() < MAX_CHATS,
            ClientProblem(Problem::ProfileFull)
        );
        let (log, manage, paid) =
            self.create_log(gateway, im_wire::LogKind::Chat)?;
        let made = tokens::box_payment(&state, gateway, paid).and_then(
            |enrollment| {
                self.mailboxes.get(&state, gateway)?.request(
                    Operation::CreateJoinBox {
                        enrollment,
                        token: None,
                        log: log.log.clone(),
                        manage: manage.clone(),
                    },
                )
            },
        );
        let (join_box, write) = match made {
            Ok(Reply::JoinBox { join_box, write }) => (join_box, write),
            other => {
                // No chat holds the log: take back the place.
                self.drop_new_log(gateway, &log, &manage, paid);
                return Err(other.err().unwrap_or_else(|| {
                    anyhow!("unexpected service response")
                }));
            }
        };
        let secret = token()?;
        let mut expires_at = now()? + LIFETIME;
        let mut right = None;
        if with_right {
            match self.make_right(gateway, PERSONAL_LIFE) {
                Ok(made) => {
                    expires_at = made.expires_at;
                    right = Some(made);
                }
                Err(error) => {
                    self.drop_new_log(gateway, &log, &manage, paid);
                    return Err(error);
                }
            }
        }
        let connection = &state.gateway(gateway)?.connection;
        let code = ContactCode {
            endpoint: connection.endpoint.clone(),
            pin: connection.pin.clone(),
            join_box: join_box.clone(),
            write,
            secret: Zeroizing::new(secret.0),
            expires_at,
            kind: crate::group::GroupKind::Direct,
            title: None,
            admission: None,
            right,
            note,
        };
        let text = code.encode()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let (signer, credential, own) = new_identity(conn)?;
            let group_state = GroupState::direct(
                log.log.clone(),
                log.read.clone(),
                log.write.clone(),
            );
            let gid = chat_crypto::create_group(
                conn,
                &signer,
                credential,
                &group_state,
            )?;
            let mut chat = Chat::new(
                own.clone(),
                Stage::Creating {
                    join_box: join_box.clone(),
                    secret: secret.clone(),
                    expires_at,
                    after: 0,
                    pending: None,
                },
                gateway,
            )?;
            chat.group = Some(gid);
            chat.label = Some(name.clone());
            chat.creator = Some(own);
            chat.paid = paid;
            chat.log = Some(log.clone());
            chat.manage = Some(manage.clone());
            state.chats.push(chat);
            state.save(conn)
        })?;
        Ok(text.to_string())
    }

    /// Sends a join request for a contact code. The chat is ready when the
    /// creator answers in the slot of the post. The joiner makes nothing
    /// on the server. A code for a group
    /// that the profile is in, or waits for, opens that chat: it posts no
    /// request, also when the code is expired.
    pub fn join(&mut self, text: &str) -> Result<ChatId> {
        self.join_checked(text, None, true)
    }

    /// Like `join`, with a note for the approver of a group. The note
    /// has the rules of an own name; an invalid or empty note is an
    /// error before any post. A direct code and a group that the
    /// profile already has ignore the note.
    pub fn join_with_note(
        &mut self,
        text: &str,
        note: Option<&str>,
    ) -> Result<ChatId> {
        self.join_checked(text, note, true)
    }

    /// Like `join_with_note`, but sends the note as it is.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn join_with_note_unchecked(
        &mut self,
        text: &str,
        note: Option<&str>,
    ) -> Result<ChatId> {
        self.join_checked(text, note, false)
    }

    fn join_checked(
        &mut self,
        text: &str,
        note: Option<&str>,
        check: bool,
    ) -> Result<ChatId> {
        if check {
            if let Some(note) = note {
                ensure!(valid_note(note), "invalid note");
            }
        }
        self.right_used = false;
        let code = ContactCode::read(text.trim()).map_err(code_problem)?;
        // a one-time code admits at once: nobody reads a note, so none
        // goes to the server.
        let at_once = code
            .admission
            .as_ref()
            .is_some_and(|admission| admission.kind == InviteKind::Once);
        ensure!(!(at_once && note.is_some()), JoinProblem::NoNoteAtOnce);
        let state = self.state()?;
        let own_box = state.chats.iter().any(|chat| {
            matches!(&chat.stage, Stage::Creating { join_box, .. }
                if *join_box == code.join_box)
        });
        ensure!(!own_box, JoinProblem::OwnInvitation);
        if let Some(admission) = &code.admission {
            if let Some(id) = join::existing(&state, &admission.group_id) {
                self.resume_join(&id)?;
                return Ok(id);
            }
        }
        code.check_expiry(now()?).map_err(code_problem)?;
        ensure!(
            state.chats.len() < MAX_CHATS,
            ClientProblem(Problem::ProfileFull)
        );
        let (mut state, mut gateway) = self.gateway_of(&code)?;
        if let Some(right) = &code.right {
            if state.gateway(gateway)?.registration.is_none() {
                // The right is used first. A spent right still gives
                // the chat: the chat needs no access.
                match self.redeem_right(right) {
                    Ok(_) => {}
                    Err(error)
                        if error.downcast_ref::<RedeemProblem>()
                            == Some(&RedeemProblem::Used) =>
                    {
                        self.right_used = true;
                    }
                    Err(error) => return Err(error),
                }
                (state, gateway) = self.gateway_of(&code)?;
            }
        }
        self.need_answers(&state, gateway)?;
        if code.admission.is_some() {
            return self.start_group_join(
                &code,
                gateway,
                note.map(str::to_owned),
            );
        }
        let (own, package) = self.vault.transaction(|conn| {
            let (signer, credential, own) = new_identity(conn)?;
            let package = chat_crypto::key_package(
                conn,
                &signer,
                credential,
                openmls::prelude::Extensions::empty(),
            )?
            .tls_serialize_detached()?;
            Ok((own, package))
        })?;
        let read = new_read()?;
        let number =
            self.post_join(&state, gateway, &code, package, &read)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let mut chat = Chat::new(
                own.clone(),
                Stage::Joining {
                    reply: None,
                    answer: AnswerRef {
                        join_box: code.join_box.clone(),
                        number,
                        read: read.clone(),
                    },
                    expires_at: code.expires_at,
                    group: false,
                    expected: None,
                },
                gateway,
            )?;
            // The note is the text of the creator: it names the chat
            // only when it is valid, else no label is set.
            chat.label = code.note.clone();
            let id = chat.id.clone();
            state.chats.push(chat);
            state.save(conn)?;
            Ok(id)
        })
    }

    /// The gateway names `feature`, or the app is too old for it.
    fn need_feature(
        &mut self,
        state: &State,
        gateway: GatewayId,
        feature: &str,
    ) -> Result<()> {
        let named =
            self.mailboxes.features(state, gateway)?.contains(feature);
        ensure!(named, ClientProblem(Problem::Upgrade));
        Ok(())
    }

    /// The gateway names `answers`, or the app is too old for it.
    fn need_answers(
        &mut self,
        state: &State,
        gateway: GatewayId,
    ) -> Result<()> {
        self.need_feature(state, gateway, im_wire::features::ANSWERS)
    }

    /// Posts a join request that names the hash of the read token. The
    /// refusals of the box become the problems of a join. Gives the
    /// number of the post.
    fn post_join(
        &mut self,
        state: &State,
        gateway: GatewayId,
        code: &ContactCode,
        package: Vec<u8>,
        read: &Token,
    ) -> Result<u64> {
        let request = seal_request(
            &code.secret,
            &JoinRequest {
                version: REQUEST_VERSION,
                key_package: package,
                note: None,
            },
        )?;
        let posted = self.mailboxes.get(state, gateway)?.request(
            Operation::PostJoin {
                join_box: code.join_box.clone(),
                write: code.write.clone(),
                answer_hash: hash(read),
                request: Blob::new(request)?,
            },
        );
        match posted {
            Ok(Reply::Posted { number }) => Ok(number),
            Ok(_) => Err(anyhow!("unexpected service response")),
            Err(error) => {
                Err(match error.downcast_ref::<ServiceError>() {
                    Some(ServiceError(Code::Closed)) => {
                        JoinProblem::Used.into()
                    }
                    Some(ServiceError(Code::Unauthorized)) => {
                        JoinProblem::Invalid.into()
                    }
                    _ => error,
                })
            }
        }
    }

    /// The gateway of a code. A new pin adds a gateway with no way to
    /// pay; it stays in the profile also when the join fails.
    fn gateway_of(
        &mut self,
        code: &ContactCode,
    ) -> Result<(State, GatewayId)> {
        let state = (*self.state()?).clone();
        if let Some(id) = state.gateway_by_pin(&code.pin) {
            return Ok((state, id));
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let id = state.add_gateway(ConnectionInfo {
                endpoint: code.endpoint.clone(),
                pin: code.pin.clone(),
            })?;
            state.save(conn)?;
            Ok((state, id))
        })
    }

    pub fn send(&mut self, id: ChatId, text: &str) -> Result<MessageId> {
        if self.is_saved(&id)? {
            return self.send_note(text);
        }
        self.send_text(id, text, true)
    }

    fn is_saved(&self, id: &str) -> Result<bool> {
        let state = self.state()?;
        Ok(state.chats.iter().any(|chat| chat.id == id && chat.saved))
    }

    /// The number of MLS groups in the vault, for tests that check that
    /// a deleted chat leaves no keys.
    #[cfg(feature = "test-hooks")]
    pub fn stored_groups(&mut self) -> Result<usize> {
        self.vault.transaction(|conn| {
            let count: i64 = conn.query_row(
                "SELECT count(DISTINCT group_id) FROM openmls_group_data",
                [],
                |row| row.get(0),
            )?;
            Ok(usize::try_from(count)?)
        })
    }

    /// Whether this client sent caps to a chat, and whether the chat is
    /// ready for devices.
    #[cfg(feature = "test-hooks")]
    pub fn caps_state(&mut self, id: &str) -> Result<(bool, bool)> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let ready = self
            .vault
            .transaction(|conn| state::devices_ready(conn, chat))?;
        Ok((chat.caps_sent, ready))
    }

    /// Whether each other writer of a chat named a feature.
    #[cfg(feature = "test-hooks")]
    pub fn chat_has(&mut self, id: &str, feature: &str) -> Result<bool> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        self.vault.transaction(|conn| state::chat_has(conn, chat, feature))
    }

    /// While set, this device tells no own leaves to the other own
    /// devices. The switch lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn hold_leaves(&mut self, hold: bool) {
        self.hold_leaves = hold;
    }

    /// While set, the primary gives no self log tokens to the other
    /// own devices. The switch lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn hold_tokens(&mut self, hold: bool) {
        self.hold_tokens = hold;
    }

    /// Makes sync fail right after the rotation of the self log tokens
    /// at a removal. The switch lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn stop_after_self_rotation(&mut self, stop: bool) {
        self.stop_after_self_rotation = stop;
    }

    /// Makes sync fail right after the rotation of the group tokens
    /// of a chat whose commit waits for its append. The switch lives
    /// in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn stop_after_group_rotation(&mut self, stop: bool) {
        self.stop_after_group_rotation = stop;
    }

    /// Makes sync fail right after this client joins a chat with the
    /// answer to its return request. The switch lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn stop_after_return(&mut self, stop: bool) {
        self.stop_after_return = stop;
    }

    /// Makes sync fail before each part of a tree upload. The switch
    /// lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn stop_before_tree_part(&mut self, stop: bool) {
        self.stop_before_tree_part = stop;
    }

    /// The largest welcome of a group that keeps its tree, for the
    /// commits of this thread; none is the normal limit.
    #[cfg(feature = "test-hooks")]
    pub fn test_tree_inline(limit: Option<usize>) {
        tree_object::set_inline(limit);
    }

    /// Lower limits of an add for the commits of this thread: the
    /// members of a group and the bytes of a commit; none is normal.
    #[cfg(feature = "test-hooks")]
    pub fn test_add_limits(limits: Option<(usize, usize)>) {
        group::set_add_limits(limits);
    }

    /// Makes sync fail after the service took the new tokens of a
    /// direct chat, before this device saves them. The switch lives in
    /// memory only.
    #[cfg(feature = "test-hooks")]
    pub fn stop_after_direct_rotation(&mut self, stop: bool) {
        self.stop_after_direct_rotation = stop;
    }

    /// Makes the next append of an own `tokens` record fail with a
    /// network error after the service keeps the record. The self log
    /// then cannot be reached until the next sync. The switch lives in
    /// memory only.
    #[cfg(feature = "test-hooks")]
    pub fn lose_next_tokens_reply(&mut self) {
        self.lose_tokens_reply = true;
    }

    /// While set, the primary skips each `lost` record, but counts it.
    /// The switch lives in memory only.
    #[cfg(feature = "test-hooks")]
    pub fn hold_returns(&mut self, hold: bool) {
        self.hold_returns = hold;
    }

    /// The number of `lost` records that this primary took.
    #[cfg(feature = "test-hooks")]
    pub fn lost_taken(&mut self) -> Result<usize> {
        Ok(self.lost_taken)
    }

    /// The number of returns of own devices that the primary keeps.
    #[cfg(feature = "test-hooks")]
    pub fn returned_count(&mut self) -> Result<usize> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| own.returned.len()))
    }

    /// Clears the leaves that the other own devices named.
    #[cfg(feature = "test-hooks")]
    pub fn forget_bindings(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.bindings.clear();
            }
            state.save(conn)
        })
    }

    /// The self log, its write token, and the manage token.
    #[cfg(feature = "test-hooks")]
    pub fn self_tokens(
        &mut self,
    ) -> Result<(im_wire::LogId, Token, Option<Token>)> {
        let state = self.state()?;
        let own = state.own.clone().ok_or_else(|| anyhow!("no own"))?;
        let log = own.log.ok_or_else(|| anyhow!("no self log"))?;
        Ok((log.log, log.write, own.manage))
    }

    /// The log of a chat and the write token that this device holds.
    #[cfg(feature = "test-hooks")]
    pub fn log_write(
        &mut self,
        id: &str,
    ) -> Result<(im_wire::LogId, Token)> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let log = chat.log.clone().ok_or_else(|| anyhow!("no log"))?;
        Ok((log.log, log.write))
    }

    /// The manage token of a chat that this device holds.
    #[cfg(feature = "test-hooks")]
    pub fn chat_manage(&mut self, id: &str) -> Result<Option<Token>> {
        let state = self.state()?;
        Ok(state.chats[state.chat_index(id)?].manage.clone())
    }

    /// The number of leaves in the group of a chat.
    #[cfg(feature = "test-hooks")]
    pub fn leaf_count(&mut self, id: &str) -> Result<usize> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let gid = chat.group.clone().ok_or_else(|| anyhow!("no group"))?;
        self.vault.transaction(|conn| {
            Ok(crate::chat_crypto::leaf_map(conn, &gid)?.len())
        })
    }

    /// The link numbers of the leaves of the own person in a chat, the
    /// lowest first. A link of version 1 has the number 0.
    #[cfg(feature = "test-hooks")]
    pub fn link_numbers(&mut self, id: &str) -> Result<Vec<u64>> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let gid = chat.group.clone().ok_or_else(|| anyhow!("no group"))?;
        let links = self.vault.transaction(|conn| {
            crate::chat_crypto::leaf_links(conn, &gid)
        })?;
        let own = links.into_values().filter(|link| link.root == chat.own);
        let mut numbers: Vec<_> = own.map(|link| link.number).collect();
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Whether each leaf of a chat lists `im.device.v1`.
    #[cfg(feature = "test-hooks")]
    pub fn leaves_ready(&mut self, id: &str) -> Result<bool> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let gid = chat.group.clone().ok_or_else(|| anyhow!("no group"))?;
        self.vault.transaction(|conn| {
            crate::chat_crypto::leaves_ready(conn, &gid)
        })
    }

    /// Makes the new leaves of this thread list no `im.device.v1`, as
    /// the leaves of a client before stage 1 did.
    #[cfg(feature = "test-hooks")]
    pub fn make_old_leaves(on: bool) {
        crate::chat_crypto::make_old_leaves(on);
    }

    /// Makes the clients of this thread refuse a device link of version
    /// 2 and name no `return-v1`, as an older client does.
    #[cfg(feature = "test-hooks")]
    pub fn make_old_links(on: bool) {
        crate::group::device::make_old_links(on);
    }

    /// Moves the client clock of this thread forward.
    #[cfg(feature = "test-hooks")]
    pub fn advance_clock(seconds: u64) {
        state::advance_clock(seconds);
    }

    /// Sets the client clock of this thread to `unix` seconds.
    #[cfg(feature = "test-hooks")]
    pub fn set_clock_at(unix: u64) {
        state::set_clock_at(unix);
    }

    /// Sets the longest pause after the add of a device to a chat.
    #[cfg(feature = "test-hooks")]
    pub fn set_link_pause(&mut self, max: std::time::Duration) {
        self.link_pause = max;
    }

    /// Makes the service refuse the next append of a device add
    /// commit with `code`.
    #[cfg(feature = "test-hooks")]
    pub fn refuse_next_append(&mut self, code: im_wire::Code) {
        self.refuse_append = Some(code);
    }

    /// Makes the next `count` `RotateTokens` requests of this client
    /// fail with `code`, without a call to the service.
    #[cfg(feature = "test-hooks")]
    pub fn refuse_next_rotate(&mut self, code: im_wire::Code, count: u8) {
        self.refuse_rotate = Some((code, count));
    }

    /// Makes the next self log event append of this client fail with
    /// `code`, without a call to the service.
    #[cfg(feature = "test-hooks")]
    pub fn refuse_next_self_append(&mut self, code: im_wire::Code) {
        self.refuse_self_append = Some(code);
    }

    /// Makes each self log event append of this client fail with
    /// `code` until a call with `None`, without a call to the service.
    #[cfg(feature = "test-hooks")]
    pub fn refuse_self_appends(&mut self, code: Option<im_wire::Code>) {
        self.refuse_self_appends = code;
    }

    /// The self flushes in a row that the self log refused.
    #[cfg(feature = "test-hooks")]
    pub fn self_refusals(&mut self) -> Result<u8> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| own.self_refusals))
    }

    /// Makes the next leave proposal append of a departing chat fail.
    /// With `lost`, the append is done and only the reply is lost.
    #[cfg(feature = "test-hooks")]
    pub fn fail_next_departure(&mut self, lost: bool) {
        self.fail_departure = Some(lost);
    }

    /// Whether the vault holds the root key of a chat.
    #[cfg(feature = "test-hooks")]
    pub fn holds_root(&mut self, id: &str) -> Result<bool> {
        let state = self.state()?;
        let own = state.chats[state.chat_index(id)?].own.clone();
        self.vault.transaction(|conn| {
            Ok(crate::group::load_signer(conn, &own).is_ok())
        })
    }

    /// Makes commits of this thread take only the first waiting leave
    /// proposal, as a manager that read the log in the middle would.
    #[cfg(feature = "test-hooks")]
    pub fn commit_only_first_leave(on: bool) {
        crate::chat_crypto::only_first_leave(on);
    }

    /// Whether the vault holds the key of a root.
    #[cfg(feature = "test-hooks")]
    pub fn holds_root_key(&mut self, root: &MemberId) -> Result<bool> {
        self.vault.transaction(|conn| {
            Ok(crate::group::load_signer(conn, root).is_ok())
        })
    }

    /// The number of self group events that wait to be sent.
    #[cfg(feature = "test-hooks")]
    pub fn self_outbox_len(&self) -> Result<usize> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| own.outbox.len()))
    }

    /// The number of `lost` events that wait in the self outbox.
    #[cfg(feature = "test-hooks")]
    pub fn self_outbox_lost(&self) -> Result<usize> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| {
            own.outbox
                .iter()
                .filter(|app| {
                    matches!(app, transfer::SelfApp::Lost { .. })
                })
                .count()
        }))
    }

    /// The root of a chat on this device.
    #[cfg(feature = "test-hooks")]
    pub fn root_of_chat(&self, id: &str) -> Result<MemberId> {
        let state = self.state()?;
        Ok(state.chats[state.chat_index(id)?].own.clone())
    }

    /// Stops the rekey of the own leaf, or lets it go on.
    #[cfg(feature = "test-hooks")]
    pub fn hold_rekey(&mut self, on: bool) {
        self.hold_rekey = on;
    }

    /// Makes sync fail after the append of a rekey commit.
    #[cfg(feature = "test-hooks")]
    pub fn stop_after_rekey_append(&mut self, on: bool) {
        self.stop_after_rekey = on;
    }

    /// Fixes the pause after the add of a device to a chat.
    #[cfg(feature = "test-hooks")]
    pub fn set_link_pause_fixed(&mut self, pause: std::time::Duration) {
        self.link_pause = pause;
        self.link_pause_min = pause.as_secs();
    }

    /// Sends with no check of own rights, as a modified client would.
    #[cfg(feature = "test-hooks")]
    pub fn send_unchecked(
        &mut self,
        id: ChatId,
        text: &str,
    ) -> Result<MessageId> {
        self.send_text(id, text, false)
    }

    /// Sends the bytes as a chat record, as a client of another
    /// version would. They need not be a known `App`.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn send_raw_app(&mut self, id: ChatId, json: &[u8]) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            ensure!(chat.ready(), "chat is not ready");
            let gid = chat.group.as_ref().ok_or_else(invalid)?;
            let signer = crate::group::load_signer(conn, chat.own_leaf())?;
            let payload =
                Blob::new(chat_crypto::seal(conn, gid, &signer, json)?)?;
            state.outbox.push(Outgoing {
                chat: id.clone(),
                payload,
                purpose: Purpose::Receipt,
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
            state.save(conn)
        })
    }

    fn send_text(
        &mut self,
        id: ChatId,
        text: &str,
        check: bool,
    ) -> Result<MessageId> {
        ensure!(text.len() <= MAX_TEXT, "message limit");
        let message = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            ensure!(
                state.outbox.len() < MAX_OUTBOX,
                ClientProblem(Problem::OutboxFull)
            );
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            ensure!(
                !chat.lost,
                ClientProblem(transfer::lost_problem(&state, chat))
            );
            ensure!(
                chat.ready()
                    && chat.candidate.is_none()
                    && !chat.departing,
                "chat is not ready"
            );
            if chat.kind == GroupKind::Group {
                let allowed =
                    chat.group_state.as_ref().is_some_and(|group| {
                        group.rights_of(&chat.own).has(Rights::SEND)
                    });
                ensure!(allowed || !check, GroupProblem::NotAllowed);
            }
            let message_id = token()?;
            let timestamp = now()?;
            let payload = seal(
                conn,
                chat,
                &App::Text {
                    version: 1,
                    message_id: message_id.clone(),
                    text: text.to_owned(),
                    timestamp,
                    // A member with a hole in its chain claims nothing.
                    chain: (chat.kind == GroupKind::Group
                        && !chat.chain_broken)
                        .then(|| chat.chain.clone()),
                },
            )?;
            let message = message_id.encode();
            let record_token = token()?;
            let record_hash = hash(&record_token);
            state.chats[index].messages.push(History {
                id: message.clone(),
                outgoing: true,
                text: text.to_owned(),
                timestamp,
                delivery: Delivery::Queued,
                sender: None,
                seq: None,
                record_token: Some(record_token),
                deleted: false,
                event: None,
            });
            state.chats[index].draft.clear();
            state.outbox.push(Outgoing {
                chat: id.clone(),
                payload,
                purpose: Purpose::Text { message: message.clone() },
                to: None,
                record_hash: Some(record_hash),
                attempted: false,
                joiner: None,
            });
            state.save(conn)?;
            Ok(message)
        })?;
        Ok(message)
    }

    pub fn verify(&mut self, id: ChatId, snapshot: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            let peer = chat.peer.clone().ok_or_else(invalid)?;
            ensure!(
                chat.ready()
                    && chat.candidate.is_none()
                    && code(&chat.own, &peer)? == snapshot,
                "displayed identity is no longer current"
            );
            let mark =
                Compared { own: chat.own.clone(), peer, at: now()? };
            state.chats[index].verified = Some(mark.clone());
            own_data::queue(&mut state, index, |data| {
                data.verified = Some(Some(mark));
            });
            state.save(conn)
        })
    }

    /// Marks one group member as compared. The code must be the one on
    /// the screen; a changed code refuses it.
    pub fn verify_member(
        &mut self,
        id: ChatId,
        member: &MemberId,
        shown: &str,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &mut state.chats[index];
            let present = chat
                .group_state
                .as_ref()
                .is_some_and(|group| group.roles.contains_key(member));
            ensure!(
                present
                    && *member != chat.own
                    && code(&chat.own, member)? == shown,
                "displayed identity is no longer current"
            );
            let at = now()?;
            chat.checked.retain(|(known, _)| known != member);
            chat.checked.push((member.clone(), at));
            own_data::queue(&mut state, index, |data| {
                data.checked = vec![(member.clone(), Some(at))];
            });
            state.save(conn)
        })
    }

    pub fn set_draft(&mut self, id: ChatId, text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_TEXT, "draft limit");
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            state.chats[index].draft = text.to_owned();
            state.save(conn)
        })
    }

    /// Keeps the open chat of the main window in the encrypted profile.
    pub fn set_last_chat(&mut self, id: Option<ChatId>) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if state.last_chat == id {
                return Ok(());
            }
            state.last_chat = id;
            state.save(conn)
        })
    }

    /// Turns the warning before a code goes into a chat on or off. The
    /// profile keeps it, so each client of the profile reads it.
    pub fn set_code_warning(&mut self, on: bool) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if state.code_warning == on {
                return Ok(());
            }
            state.code_warning = on;
            state.save(conn)
        })
    }

    pub fn rename(&mut self, id: ChatId, name: &str) -> Result<()> {
        ensure!(!self.is_saved(&id)?, "saved messages keep their name");
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.len() <= MAX_LABEL
                && !name.chars().any(unsafe_display_char),
            "invalid chat name"
        );
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            state.chats[index].label = Some(name.to_owned());
            own_data::queue(&mut state, index, |data| {
                data.label = Some(Some(name.to_owned()));
            });
            state.save(conn)
        })
    }

    /// Forgets the lost removal of `Snapshot::removal_lost` after the
    /// app showed its notice.
    pub fn clear_removal_lost(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            match state.own.as_mut() {
                Some(own) if own.removal_lost.is_some() => {
                    own.removal_lost = None;
                    state.save(conn)
                }
                _ => Ok(()),
            }
        })
    }

    /// Removes the local name, so that the chat shows its group title
    /// or the peer again.
    pub fn clear_label(&mut self, id: ChatId) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            state.chats[index].label = None;
            own_data::queue(&mut state, index, |data| {
                data.label = Some(None);
            });
            state.save(conn)
        })
    }

    /// Sends the read markers that wait, with no quiet time: the main
    /// chat changed, or the client closes.
    pub fn flush_reads(&mut self) -> Result<()> {
        self.queue_reads(true)?;
        self.flush_self()
    }

    pub fn mark_read(&mut self, id: ChatId) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &mut state.chats[index];
            if chat.mark_read_up_to(chat.last_incoming_seq()) {
                chat.read_at = now()?;
            }
            state.save(conn)
        })
    }

    fn gateway_views(&self, state: &State) -> Result<Vec<GatewayView>> {
        let aliases = gateway_alias::view_aliases(&self.vault, state)?;
        let home = state.self_group_gateway().map(|home| home.id).ok();
        let now = now().unwrap_or(0);
        let mut views: Vec<GatewayView> = state
            .gateways
            .iter()
            .map(|gateway| GatewayView {
                confirmed: self
                    .mailboxes
                    .confirmed(gateway.id, &gateway.connection),
                key: ServerKey(gateway.connection.pin.0),
                remove_problem: state.gateway_remove_problem(gateway.id),
                alias: aliases
                    .get(&ServerKey(gateway.connection.pin.0))
                    .cloned(),
                id: gateway.id,
                name: gateway.name.clone(),
                endpoint: gateway.connection.endpoint.clone(),
                registered: gateway.registration.is_some(),
                can_create: state.access(gateway.id).is_ok(),
                chat_tokens: gateway.chat.len(),
                problem: self.status.get(&gateway.id).copied(),
                halted: gateway.halted.as_ref().map(|h| h.problem),
                halted_chat: gateway
                    .halted
                    .as_ref()
                    .and_then(|halt| halt.chat.clone()),
                invite_balance: self
                    .balances
                    .get(&gateway.id)
                    .map(|balance| (balance.invite, balance.next_at)),
                invite_delayed: self
                    .balances
                    .get(&gateway.id)
                    .is_some_and(|balance| {
                        tokens::delay_runs(
                            balance.delayed,
                            balance.next_at,
                            now,
                        )
                    }),
                self_group: home == Some(gateway.id),
            })
            .collect();
        views.sort_by_key(|view| view.id);
        Ok(views)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let state = self.state()?;
        // While the older messages come, the moved line names the device.
        let coming = history_move::view(&state, false, false)
            .filter(|history| !history.failed)
            .map(|history| history.from);
        let mut chats = Vec::new();
        for chat in state.chats.iter().filter(|chat| !chat.departing) {
            // Notes to self have no peer: nothing to compare.
            let verification = if chat.saved {
                Verification::Verified
            } else if chat.candidate.is_some() {
                Verification::KeyChanged
            } else if names::compared(chat) {
                Verification::Verified
            } else {
                Verification::Unverified
            };
            let setup = match chat.stage {
                Stage::Creating { .. }
                | Stage::Joining { .. }
                | Stage::PreparingGroupJoin { .. } => Setup::Pending,
                Stage::Ready => Setup::Ready,
                Stage::Closed => Setup::Expired,
            };
            let verification_code = match &chat.peer {
                Some(peer) => code(&chat.own, peer)?,
                None => String::new(),
            };
            let group = chat.group_state.as_ref();
            let members = group
                .map(|group| {
                    group
                        .roles
                        .iter()
                        .map(|(member, role)| {
                            let own = *member == chat.own;
                            Ok(MemberView {
                                id: member.clone(),
                                name: chat.name_of(member),
                                own_name: names::own_name(chat, member)
                                    .map(str::to_owned),
                                alias: names::alias(chat, member)
                                    .map(str::to_owned),
                                name_clash: names::clash(chat, member),
                                role: *role,
                                verified: chat
                                    .checked
                                    .iter()
                                    .any(|(known, _)| known == member),
                                own,
                                code: if own {
                                    String::new()
                                } else {
                                    code(&chat.own, member)?
                                },
                                devices: chat.devices_of(member),
                                access: chat.caps.get(member).is_some_and(
                                    |names| names.contains(ACCESS_V1),
                                ),
                            })
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?
                .unwrap_or_default();
            let waits = chat
                .group
                .as_ref()
                .and_then(|gid| comeback::waiting(&state, gid))
                .map(|one| one.state);
            chats.push(ChatView {
                restored: false,
                saved: chat.saved,
                id: chat.id.clone(),
                title: names::title(chat).unwrap_or_default(),
                role: group
                    .and_then(|group| group.roles.get(&chat.own).copied()),
                rights: group
                    .filter(|group| group.kind == GroupKind::Group)
                    .map_or(Rights(0), |group| group.rights_of(&chat.own)),
                admin_rights: group
                    .map_or(Rights(0), |group| group.admin_rights),
                history_differs: chat.history_differs,
                own_name: names::own_name(chat, &chat.own)
                    .map(str::to_owned),
                gateway: state.gateway(chat.gateway)?.name.clone(),
                can_create: state.access(chat.gateway).is_ok(),
                asks: asks::views(chat, now()?),
                peer_access: chat
                    .peer
                    .as_ref()
                    .filter(|_| chat.kind == GroupKind::Direct)
                    .map(|peer| PeerAccess {
                        id: peer.clone(),
                        access: chat.caps.get(peer).is_some_and(|names| {
                            names.contains(ACCESS_V1)
                        }),
                    }),
                return_waits: bring_back::waits(chat),
                returning: waits,
                unproved: comeback::maker(&state, chat)
                    .map(|maker| names::shown(chat, maker)),
                label: names::shown_label(chat),
                setup,
                verification,
                verification_code,
                messages: chat
                    .messages
                    .iter()
                    .map(|message| {
                        message_view(chat, message, coming.as_deref())
                    })
                    .collect(),
                draft: chat.draft.clone(),
                // A removed device shows no lost chat: it does not
                // come back.
                problem: if waits.is_some() {
                    // it comes back by itself
                    None
                } else if chat.replaced || (chat.lost && !state.removed())
                {
                    Some(transfer::lost_problem(&state, chat))
                } else if chat.chain_broken {
                    Some(Problem::MissedHistory)
                } else {
                    chat.problem
                },
                unread: chat.unread(),
                first_unread: chat.first_unread(),
                kind: chat.kind,
                members,
                requests: chat
                    .requests
                    .iter()
                    .filter(|r| !r.auto)
                    .map(|r| RequestView {
                        name: chat.name_of(&r.member),
                        note: r.note.clone(),
                        code: request_symbols(
                            chat.group.as_deref().unwrap_or(&[]),
                            &r.member.0 .0,
                        ),
                    })
                    .collect(),
                request_code: waiting_code(chat),
                invites: group
                    .map(|group| {
                        group
                            .invites
                            .iter()
                            .map(|record| InviteView {
                                kind: record.kind,
                                uses_left: record.uses_left,
                                expires_at: record.expires_at,
                                approval: record.approval,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        }
        chats.extend(self.restored()?.views(&state.returning));
        // Saved messages are first in each list.
        chats.sort_by_key(|chat| !chat.saved);
        let (devices, link, link_sas) = devices::views(&state)?;
        Ok(Snapshot {
            chats,
            has_self: state.has_self(),
            has_access: state
                .gateways
                .iter()
                .any(|gateway| state.access(gateway.id).is_ok()),
            devices,
            link,
            link_sas,
            removed: state.removed(),
            self_log_closed: state.own.as_ref().is_some_and(|own| {
                own.self_refusals >= transfer::SELF_CLOSED_AFTER
            }),
            removal_lost: devices::removal_lost(&state),
            returns: transfer::return_views(&state),
            transfers: transfer::views(&state),
            history: history_move::view(
                &state,
                self.history_received,
                self.history_request_pending,
            ),
            own_label: "no name".to_owned(),
            server: state.first_gateway()?.connection.endpoint.clone(),
            gateways: self.gateway_views(&state)?,
            last_chat: state
                .last_chat
                .clone()
                .filter(|id| state.chats.iter().any(|c| &c.id == id)),
            code_warning: state.code_warning,
            returning: self.returning()?,
            replaced: state.replaced_at.is_some(),
            guide: self.guide()?,
        })
    }
}
