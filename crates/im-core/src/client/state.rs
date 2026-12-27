use super::kept::Kept;
use super::{
    chain::ChainPoint,
    comeback::Returning,
    gateway::{Gateway, GatewayId},
    transfer::{ChatOffer, SelfApp},
    ClientProblem, ConnectionInfo, Delivery, Problem,
};
use crate::{
    chat_crypto,
    group::{
        device::{self, DeviceChange},
        load_signer, AnswerRef, GroupKind, GroupState, InviteKind, LogRef,
        MemberId, Role,
    },
    identity::{verification_code, SYMBOLS},
    vault::{
        cached_get_with, cached_peek, cached_put, random_bytes, record_get,
    },
};
use anyhow::{anyhow, Result};
use im_wire::{Blob, Fixed, LogId, SignedKeyList, Token};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub(super) const STATE: &str = "client-state-v2";
pub(super) const MAX_CHATS: usize = 128;
pub(super) const MAX_OUTBOX: usize = 1000;
const MAX_OWN_RECORDS: usize = 1024;
const MAX_STATE: usize = 16 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(from = "StoredState")]
pub(super) struct State {
    /// The servers of this profile. A device that waits for a link
    /// has a gateway without an enrollment and a registration.
    pub gateways: Vec<Gateway>,
    pub chats: Vec<Chat>,
    pub outbox: Vec<Outgoing>,
    /// The chat of the main window at the last close. It stays in the
    /// encrypted profile, because a chat ID is metadata.
    #[serde(default)]
    pub last_chat: Option<String>,
    /// The self group: the other devices of this person.
    #[serde(default)]
    pub own: Option<OwnDevices>,
    /// A warning before a code goes into a chat. Both clients of the
    /// profile read it; a profile of before this field has it on.
    #[serde(default = "warning_on")]
    pub code_warning: bool,
    /// The chats of a restored backup into which this client comes
    /// back.
    #[serde(default)]
    pub returning: Vec<Returning>,
    /// When this device first saw that the person came back on another
    /// one.
    #[serde(default)]
    pub replaced_at: Option<u64>,
    /// The chats of the copies of the keys that do not live here.
    #[serde(default)]
    pub kept: Vec<Kept>,
}

fn warning_on() -> bool {
    true
}

/// The stored form of `State`: it reads the old single connection
/// as gateway 0. The next save writes the new form.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredState {
    #[serde(default)]
    gateways: Vec<Gateway>,
    #[serde(default)]
    connection: Option<ConnectionInfo>,
    #[serde(default)]
    enrollment: Option<Token>,
    chats: Vec<Chat>,
    outbox: Vec<Outgoing>,
    #[serde(default)]
    last_chat: Option<String>,
    #[serde(default)]
    own: Option<OwnDevices>,
    #[serde(default = "warning_on")]
    code_warning: bool,
    #[serde(default)]
    returning: Vec<Returning>,
    #[serde(default)]
    replaced_at: Option<u64>,
    #[serde(default)]
    kept: Vec<Kept>,
}

impl From<StoredState> for State {
    fn from(old: StoredState) -> Self {
        let mut gateways = old.gateways;
        if let Some(connection) = old.connection {
            let mut gateway = Gateway::new(0, connection);
            gateway.enrollment = old.enrollment;
            gateways.insert(0, gateway);
        }
        let mut state = Self {
            gateways,
            chats: old.chats,
            outbox: old.outbox,
            last_chat: old.last_chat,
            own: old.own,
            code_warning: old.code_warning,
            returning: old.returning,
            replaced_at: old.replaced_at,
            kept: old.kept,
        };
        state.close_old_joins();
        for chat in &mut state.chats {
            chat.load_read_marker();
        }
        state
    }
}

/// This device in the self group of the person.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnDevices {
    /// None while a new device waits for its welcome.
    pub gid: Option<Vec<u8>>,
    pub leaf: MemberId,
    /// The gateway of the self group. It is set when the group is made
    /// (or when a new device starts to link) and never moves. A state
    /// of before this field has the first gateway, which was the rule.
    #[serde(default)]
    pub gateway: GatewayId,
    pub log: Option<LogRef>,
    pub manage: Option<Token>,
    /// The log was paid with a token.
    #[serde(default)]
    pub paid: bool,
    pub cursor: u64,
    pub devices: Option<crate::group::SelfState>,
    /// The primary: a link code that is open.
    #[serde(default, deserialize_with = "current_or_none")]
    pub offer: Option<LinkOffer>,
    /// A new device: the link that waits for a welcome.
    #[serde(default, deserialize_with = "current_or_none")]
    pub joining: Option<LinkJoin>,
    pub pending: Option<PendingCommit>,
    /// The primary: the chats that new devices join.
    #[serde(default)]
    pub transfer: Vec<Transfer>,
    /// A new device: the chats that it joins.
    #[serde(default)]
    pub arrivals: Vec<Arrival>,
    /// Self group events that wait for the log. Each is sealed when
    /// it is sent, in the epoch of that time.
    #[serde(default)]
    pub outbox: Vec<SelfApp>,
    /// A device that made chats: the adds of the primary to them.
    #[serde(default)]
    pub adopts: Vec<Adopt>,
    /// Own data records, with their self log seq, for chats that are
    /// not on this device yet.
    #[serde(default)]
    pub waiting_data: Vec<(u64, super::own_data::ChatData)>,
    /// This device sent the own data of each chat once; a profile of
    /// before stage 3b has not.
    #[serde(default)]
    pub data_sent: bool,
    /// The group IDs of chats that this device deleted: their own data
    /// records are dropped, not kept waiting.
    #[serde(default)]
    pub gone_data: Vec<Vec<u8>>,
    /// The primary: the own devices that asked for the history, and
    /// the transfers that it uploads.
    #[serde(default)]
    pub history_asks: Vec<MemberId>,
    #[serde(default)]
    pub history_out: Vec<super::history_move::HistoryOut>,
    /// The primary: the own devices that got the history once.
    #[serde(default)]
    pub history_done: Vec<MemberId>,
    /// The history that this device takes from the primary.
    #[serde(default)]
    pub history_in: Option<super::history_move::HistoryIn>,
    /// This device asked the primary for the history by itself once.
    #[serde(default)]
    pub history_asked: bool,
    /// The leaf of each other own device in each chat, as that device
    /// told it in the self group (`SelfApp::Leaves`).
    #[serde(default)]
    pub bindings: Vec<Binding>,
    /// The leaves of this device that it told the others last.
    #[serde(default)]
    pub leaves_sent: Vec<(Vec<u8>, MemberId)>,
    /// The own devices that this device removed: their leaves go from
    /// each chat.
    #[serde(default)]
    pub removing: Vec<MemberId>,
    /// The chats (group IDs) where a leaf of a removed device may stay.
    #[serde(default)]
    pub sweep: Vec<Vec<u8>>,
    /// The primary: the own devices that got the write and manage
    /// tokens of the self log (`SelfApp::Tokens`).
    #[serde(default)]
    pub tokens_told: Vec<MemberId>,
    /// The new self log tokens of a removal by this device, saved with
    /// its commit; set on the service before the commit goes.
    #[serde(default)]
    pub rotation: Option<Rotation>,
    /// The primary: the last returns of own devices into chats that a
    /// removal took them from, the oldest first.
    #[serde(default)]
    pub returned: Vec<Returned>,
    /// The tokens of a rotation by this device are not in the self log
    /// yet: no other device holds newer ones, so each `tokens` record
    /// that comes is older and is skipped.
    #[serde(default)]
    pub tokens_unsent: bool,
    /// The seq of the last `tokens` record of this device: each
    /// `tokens` record before it is older.
    #[serde(default)]
    pub tokens_seq: u64,
    /// The newest `tokens` record of another device (seq, write,
    /// manage) that came while `tokens_unsent` was set. If the reply to
    /// the own record was lost, that record can be newer than the own
    /// one: the service then refuses the own tokens, and this device
    /// takes these.
    #[serde(default)]
    pub skipped_tokens: Option<(u64, Token, Token)>,
    /// The self log reads in a row after which a flush ended on a
    /// refused own append with no newer tokens; one count for each
    /// read, at most `SELF_CLOSED_AFTER`. A good append and new tokens
    /// set it to 0.
    #[serde(default)]
    pub self_refusals: u8,
    /// The leaf and the shown name of a device that this device tried
    /// to remove: another device rotated the self log tokens first.
    /// The app clears it after its notice.
    #[serde(default)]
    pub removal_lost: Option<(MemberId, String)>,
}

/// The primary brought an own device back into a chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Returned {
    /// The leaf of the device in the self group.
    pub device: MemberId,
    pub gid: Vec<u8>,
    pub at: u64,
}

/// The leaf of an own device in one chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    /// The leaf of the device in the self group.
    pub device: MemberId,
    pub gid: Vec<u8>,
    pub leaf: MemberId,
}

/// The maker brings the primary into one chat that it made.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Adopt {
    pub gid: Vec<u8>,
    pub step: AdoptStep,
    /// The key package of the primary for this chat.
    #[serde(default)]
    pub package: Option<Blob>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AdoptStep {
    /// The root went to the primary; its package is not here yet.
    RootSent,
    /// The add commit of the primary waits for the log.
    Committing,
    /// The add merged and the welcome went to the primary.
    Welcomed,
    /// The primary joined and holds the root; the rekey is due.
    Confirmed,
    /// The rekey commit of the own leaf waits for the log.
    Rekeying,
    Done,
}

/// An open link code of the primary, and the request that came to it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LinkOffer {
    pub join_box: LogId,
    pub write: Token,
    pub secret: Token,
    pub expires_at: u64,
    pub after: u64,
    pub request: Option<LinkWaiting>,
    /// The envelope salt of the code: the code must stay one text while
    /// it is open, and the text is made again from the offer and this
    /// salt (the text itself is not kept). Cleared when a request comes.
    /// An offer of an older build has none; each view seals it again.
    #[serde(default)]
    pub salt: Option<Fixed<16>>,
}

/// An offer or a join of an older build has other fields. It is
/// dropped at load, like an expired one: a new code replaces it.
fn current_or_none<'de, D, T>(de: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(de)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

/// A link request that waits for the person to compare the SAS.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LinkWaiting {
    /// The number of the request in the join box: its answer slot.
    pub number: u64,
    pub package: Blob,
    pub name: String,
    pub leaf: MemberId,
    pub sas: String,
    /// The HPKE key of the new device; the reply is sealed to it.
    pub reply_key: Token,
}

/// A new device that posted its request: where the welcome comes, and
/// what it must name.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LinkJoin {
    /// Where the reply comes: the slot of the post in the join box.
    /// `number` is 0 until the server took the post. The read token is
    /// saved before the first post.
    pub answer: AnswerRef,
    /// The write token of the box, for a post that is sent again.
    pub write: Token,
    /// The exact sealed request; a post sent again has the same bytes
    /// and the same hash.
    pub request: Blob,
    pub primary: MemberId,
    pub sas: String,
    /// Opens the reply; it holds the self log tokens.
    pub secret: Token,
    /// The HPKE private key of this link; never logged.
    pub reply_private: Token,
    pub expires_at: u64,
}

/// The primary brings one new device into one chat.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transfer {
    /// The MLS group ID of the chat.
    pub gid: Vec<u8>,
    /// The self group leaf of the new device.
    pub device: MemberId,
    pub step: Step,
    /// The add commit waits until this time.
    pub not_before: u64,
    /// The key package of the device for this chat.
    #[serde(default)]
    pub package: Option<Blob>,
    /// The persons whose clients the chat waits for.
    #[serde(default)]
    pub late: Vec<MemberId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Step {
    Offered,
    Linked,
    Committing,
    Done,
    Waiting(WaitReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum WaitReason {
    /// A person of the chat has a client with no devices.
    OldPeer,
    /// This person only reads the group.
    Reader,
    /// This client came back into the group, and no other member proved
    /// it: the new device would not know that.
    Unproved,
}

/// A new device joins one chat: the offer of the primary and the leaf
/// that this device made for the chat.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Arrival {
    pub offer: ChatOffer,
    pub leaf: MemberId,
    pub step: Step,
    /// The primary only: the self leaf that made the chat and sent
    /// the root. Its add commit carries the welcome.
    #[serde(default)]
    pub maker: Option<MemberId>,
}

/// The zero token: the value of a stored join of before the answer
/// slots, which has no read token.
fn no_token() -> Token {
    Fixed([0; 32])
}

/// Where a welcome goes. A stored `LogRef` loads as `Log`; the two
/// forms have different fields, so no tag is stored.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Target {
    /// A log that the joiner made: the reply log of a device link.
    Log(LogRef),
    /// The answer slot of a request in a join box.
    Answer { join_box: LogId, number: u64 },
}

/// A commit that waits for the server log. It is saved with the pending
/// MLS commit, so that a stop before the reply cannot lose it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PendingAdd {
    pub commit: Blob,
    pub welcome: Blob,
    pub reply: Target,
    pub peer: MemberId,
}

/// A join request that waits for a manager, or for the add that the
/// invitation allows without approval.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StoredRequest {
    pub invite: Token,
    pub package: Blob,
    pub reply: Target,
    pub member: MemberId,
    pub auto: bool,
    /// The note of the joiner; only a valid note is stored.
    #[serde(default)]
    pub note: Option<String>,
}

/// Leave proposals of a departing chat. They are void when the epoch
/// changes.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DepartureOut {
    pub epoch: u64,
    pub unsent: Vec<Blob>,
}

/// A group commit that waits for the server log. It merges only when the
/// client reads it as the first valid commit of its epoch.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PendingCommit {
    pub commit: Blob,
    pub seq: Option<u64>,
    pub welcome: Option<Blob>,
    pub replies: Vec<Target>,
    pub access: Vec<MemberId>,
    pub close: Vec<LogId>,
    /// A person asked for this change, so a lost race shows a notice.
    pub user: bool,
    /// The tokens changed before this commit, so each member that needs
    /// them gets an access record.
    #[serde(default)]
    pub rotated: bool,
    /// Members that lose a token in this change.
    #[serde(default)]
    pub exclude: Vec<MemberId>,
    /// Members that this commit removes by their own leave proposals.
    /// None for a commit saved before this field.
    #[serde(default)]
    pub leaving: Option<Vec<MemberId>>,
    /// The self group leaf of a device that this commit adds. The
    /// welcome goes to it after the merge.
    #[serde(default)]
    pub device: Option<MemberId>,
    /// The new leaf key of a rekey of the own leaf. After the merge,
    /// this device signs with it.
    #[serde(default)]
    pub rekey: Option<MemberId>,
    /// The person that this commit brings back. The answer goes to its
    /// new leaf after the merge.
    #[serde(default)]
    pub returned: Option<MemberId>,
    /// The local title preview while the commit waits for the log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// New write and manage tokens, saved before the service changes them,
/// so that a stop cannot lose them.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rotation {
    pub write: Token,
    pub manage: Token,
    pub old_manage: Token,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Stage {
    Creating {
        join_box: LogId,
        secret: Token,
        expires_at: u64,
        after: u64,
        pending: Option<PendingAdd>,
    },
    Joining {
        /// Where the welcome comes: the slot of the post in the join
        /// box. `number` is 0 until the server took the post.
        #[serde(default)]
        answer: AnswerRef,
        /// The reply log of a join of before the answer slots. It is
        /// read and dropped: such a join is closed at load.
        #[serde(default, skip_serializing)]
        reply: Option<serde_json::Value>,
        expires_at: u64,
        #[serde(default)]
        group: bool,
        /// The MLS ID of the group that the code names. A join from
        /// before codes named the group has none.
        #[serde(default)]
        expected: Option<Token>,
    },
    /// A group join attempt with its member key, before its reply log
    /// exists.
    PreparingGroupJoin {
        expires_at: u64,
    },
    Ready,
    Closed,
}

/// The state of the post of a join request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Posted {
    /// No post was tried.
    No,
    /// A post was tried, and the server may have stored it.
    Unknown,
    /// The server stored the request.
    Yes,
}

/// One durable attempt to join a group. A retry, a restart, or another
/// code of the same group goes on with it: the same member key, reply
/// log, and request bytes. It stays in the vault until the welcome.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PendingJoin {
    pub group_id: Token,
    pub kind: InviteKind,
    pub join_box: LogId,
    pub write: Token,
    /// The invitation secret, to seal the request.
    pub secret: Token,
    /// The random read token of the answer; the post names its hash.
    /// It is saved before the first post, so that a post sent again
    /// has the same bytes and the same hash.
    #[serde(default = "no_token")]
    pub read: Token,
    pub package: Blob,
    /// The exact sealed request; a retry posts the same bytes.
    pub request: Option<Blob>,
    pub posted: Posted,
    /// The note for the approver; the sealed request carries it.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Compared {
    pub own: MemberId,
    pub peer: MemberId,
    pub at: u64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    pub id: String,
    pub outgoing: bool,
    pub text: String,
    pub timestamp: u64,
    pub delivery: Delivery,
    /// The group member that sent an incoming text.
    #[serde(default)]
    pub sender: Option<MemberId>,
    /// The log number, once it is known.
    #[serde(default)]
    pub seq: Option<u64>,
    /// With this token the author deletes its own record on the server.
    #[serde(default)]
    pub record_token: Option<Token>,
    /// The text was deleted and erased.
    #[serde(default)]
    pub deleted: bool,
    /// A system line of a group change; it is not a message.
    #[serde(default)]
    pub event: Option<GroupEvent>,
}

/// A change of a group, made on this device from the group log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum GroupEvent {
    Joined(MemberId),
    Left(MemberId),
    Removed(MemberId),
    Role(MemberId, Role),
    Title(String),
    AdminRights,
    /// The peer of a direct chat deleted it.
    PeerLeft,
    /// A person got or lost a device; `root` names the person.
    Device {
        root: MemberId,
        added: bool,
    },
    /// A person that lost all devices came back with one new leaf, and
    /// its old leaves went.
    Returned {
        root: MemberId,
    },
    /// This client came back into the chat with a restored backup. The
    /// messages between the archive and this line are lost.
    CameBack,
    /// A member sent a record that this version cannot read: a kind
    /// or a version from a newer client.
    Newer {
        sender: MemberId,
    },
    /// The chat came to this device from another own device; its older
    /// messages stay there. A local line, never sent.
    MovedHere,
    /// The move of the older messages from another own device failed;
    /// the person can ask again. A local line, never sent.
    MoveFailed,
    /// A grant of this chat gave access to `server`. `invite_from` is
    /// the end of the delay of a new member, when the server told it.
    /// A local line, never sent.
    Access {
        server: String,
        invite_from: Option<u64>,
    },
}

/// The changes from `old` to `new`, in a fixed order. `by_leave` tells
/// whether a member that is gone left by its own proposal.
pub(super) fn group_events(
    old: &GroupState,
    new: &GroupState,
    by_leave: impl Fn(&MemberId) -> bool,
) -> Vec<GroupEvent> {
    let mut events: Vec<GroupEvent> = new
        .roles
        .keys()
        .filter(|member| !old.roles.contains_key(*member))
        .map(|member| GroupEvent::Joined(member.clone()))
        .collect();
    for member in old.roles.keys() {
        if !new.roles.contains_key(member) {
            events.push(if by_leave(member) {
                GroupEvent::Left(member.clone())
            } else {
                GroupEvent::Removed(member.clone())
            });
        }
    }
    for (member, role) in &new.roles {
        if old.roles.get(member).is_some_and(|before| before != role) {
            events.push(GroupEvent::Role(member.clone(), *role));
        }
    }
    if old.title != new.title {
        events.push(GroupEvent::Title(new.title.clone()));
    }
    if old.admin_rights != new.admin_rights {
        events.push(GroupEvent::AdminRights);
    }
    events
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chat {
    pub id: String,
    pub group: Option<Vec<u8>>,
    pub own: MemberId,
    /// The leaf key of this device. None means that `own` is the leaf.
    #[serde(default)]
    pub leaf: Option<MemberId>,
    pub creator: Option<MemberId>,
    pub peer: Option<MemberId>,
    pub log: Option<LogRef>,
    pub manage: Option<Token>,
    pub cursor: u64,
    pub own_records: Vec<u64>,
    pub stage: Stage,
    pub verified: Option<Compared>,
    pub candidate: Option<Token>,
    /// In chunks of their own (`history.rs`); an older state holds them
    /// here, and its next save moves them out.
    #[serde(default, skip_serializing)]
    pub messages: super::history::Messages,
    pub draft: String,
    pub label: Option<String>,
    /// The stored form of before `read_seq`, read only at load.
    #[serde(default, skip_serializing)]
    read_count: Option<u64>,
    /// The log seq of the last incoming record that the person read; 0
    /// means none. A state of before this field computes it at load.
    #[serde(default = "unset_seq")]
    pub read_seq: u64,
    /// The self log seq of the record that set each synced value.
    #[serde(default)]
    pub synced: super::own_data::Synced,
    /// The saved messages of the person: notes to self, no log, no peer.
    #[serde(default)]
    pub saved: bool,
    /// The read marker that this device last queued for its other
    /// devices, and the time of the last read.
    #[serde(default)]
    pub read_told: u64,
    #[serde(default)]
    pub read_at: u64,
    pub problem: Option<Problem>,
    #[serde(default = "direct_kind")]
    pub kind: GroupKind,
    /// The gateway of this chat log.
    #[serde(default)]
    pub gateway: GatewayId,
    /// The log was paid with a token.
    #[serde(default)]
    pub paid: bool,
    /// False until a group member gets the write token of its rights.
    #[serde(default = "yes")]
    pub writable: bool,
    /// The group state of the last merged epoch.
    #[serde(default)]
    pub group_state: Option<GroupState>,
    #[serde(default)]
    pub requests: Vec<StoredRequest>,
    #[serde(default)]
    pub box_cursors: Vec<(Token, u64)>,
    #[serde(default)]
    pub pending_commit: Option<PendingCommit>,
    /// Join boxes to close after their invitation ended.
    #[serde(default)]
    pub closing: Vec<LogId>,
    /// Join boxes of ended invitations that the server closed, so that a
    /// sync does not close them again.
    #[serde(default)]
    pub closed_boxes: Vec<LogId>,
    /// Added people whose welcome found the answer slot answered: an
    /// own commit removes each, as long as it stays a member.
    #[serde(default)]
    pub refused_joiners: Vec<MemberId>,
    /// A leave proposal waits for a commit.
    #[serde(default)]
    pub leaving: bool,
    /// An own device left the chat as a person: this device hides it
    /// and leaves too, in each epoch where its leaf stays.
    #[serde(default)]
    pub departing: bool,
    /// The leave proposals that `departure` made in an epoch and that
    /// are not appended yet. A failed append sends the same bytes again.
    #[serde(default)]
    pub departure_out: Option<DepartureOut>,
    /// A commit took this device from the chat, and it stays an own
    /// device: the chat keeps its history and sends nothing.
    #[serde(default)]
    pub lost: bool,
    /// The person came back on another device, which took this one from
    /// the chat. The chat is also `lost`, and no send clears the mark.
    #[serde(default)]
    pub replaced: bool,
    #[serde(default)]
    pub rotation: Option<Rotation>,
    /// Local names of group members. They never leave this device.
    #[serde(default)]
    pub names: Vec<(MemberId, String)>,
    /// Members whose code this person compared, with the time.
    #[serde(default)]
    pub checked: Vec<(MemberId, u64)>,
    /// The hash chain of the group log up to the cursor.
    #[serde(default)]
    pub chain: ChainPoint,
    /// The last chain points, to check the claims of other members.
    #[serde(default)]
    pub chain_points: Vec<ChainPoint>,
    /// The server showed this member a different group history.
    #[serde(default)]
    pub history_differs: bool,
    /// This member missed group records, so its chain has a hole. The
    /// group stays read-only for it until it joins again.
    #[serde(default)]
    pub chain_broken: bool,
    /// Deleted records of this fetch that no deletion record named yet.
    #[serde(default)]
    pub unexplained: Vec<u64>,
    /// Log numbers that deletion records named.
    #[serde(default)]
    pub deleted_seqs: Vec<u64>,
    /// Own names from the group leaves, the own one too.
    #[serde(default)]
    pub own_names: Vec<(MemberId, String)>,
    /// Local aliases of members. They go only to the own devices.
    #[serde(default)]
    pub aliases: Vec<(MemberId, String)>,
    /// The group join attempt, until the welcome.
    #[serde(default)]
    pub pending_join: Option<PendingJoin>,
    /// This client told the chat that it supports devices.
    #[serde(default)]
    pub caps_sent: bool,
    /// The names of the last caps record that this client sent. A
    /// state of an older build has none, so the record goes again.
    #[serde(default)]
    pub caps_names: BTreeSet<String>,
    /// The counter of the key list that this client told the chat
    /// last. Zero: none.
    #[serde(default)]
    pub keys_sent: u64,
    /// The features that each person (root) named in its caps record.
    /// A person with no record is not in the map. A stored `peer_caps`
    /// set loads as `devices-v1` for each member.
    #[serde(default, alias = "peer_caps", with = "caps_form")]
    pub caps: BTreeMap<MemberId, BTreeSet<String>>,
    /// The leaves of a person, when more than one. It follows the
    /// device changes of the commits that this device merged.
    #[serde(default)]
    pub device_counts: Vec<(MemberId, usize)>,
    /// The highest link number of the leaves of the own person. It
    /// comes from the MLS tree together with `device_counts`.
    #[serde(default)]
    pub link_number: u64,
    /// The self leaf of the own device that made this chat. It is set
    /// on the primary only.
    #[serde(default)]
    pub maker: Option<MemberId>,
    /// The asks for access of this person and to this person, and the
    /// offers to this person.
    #[serde(default)]
    pub asks: Vec<super::asks::Ask>,
    /// The requests of persons that lost all devices, at most one of
    /// each person.
    #[serde(default)]
    pub returns: Vec<super::bring_back::ReturnAsk>,
}

fn direct_kind() -> GroupKind {
    GroupKind::Direct
}

fn yes() -> bool {
    true
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Purpose {
    Text {
        message: String,
    },
    Receipt,
    Welcome,
    /// The answer to a person that comes back, sealed to its new leaf.
    Answer,
    /// A sealed refusal for the answer slot of a rejected request.
    Refusal,
    /// An access record for one member, sealed when it is sent.
    Access {
        to: MemberId,
    },
    /// A deletion record.
    Delete,
    /// A caps record.
    Caps,
    /// A key list record.
    Keys,
    /// An ask, an offer, a refuse, or a cancel of an ask. `ask` names
    /// the ask; an offer names none.
    AccessAsk {
        #[serde(default)]
        ask: Option<Token>,
    },
    /// A grant to an ask. The payload stays empty until the right is
    /// on the server; then it is sealed once and kept, so that a retry
    /// sends the same bytes.
    AccessGrant {
        ask: Token,
        gateway: GatewayId,
        to: MemberId,
        sealed: Blob,
    },
    /// Removes one record on the server; it appends nothing.
    Erase {
        seq: u64,
        token: Token,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outgoing {
    pub chat: String,
    pub payload: Blob,
    pub purpose: Purpose,
    /// Another place than the log of the chat: the reply log of a
    /// device link, or the answer slot of a joiner. A stored `log`
    /// loads as a log.
    #[serde(default, alias = "log")]
    pub to: Option<Target>,
    /// The hash of the record token of an own text.
    #[serde(default)]
    pub record_hash: Option<im_wire::Hash>,
    /// An append or an answer was sent, so the server can have the
    /// record although no reply came.
    #[serde(default)]
    pub attempted: bool,
    /// The person that a welcome adds, so that a refused welcome
    /// removes its leaf again.
    #[serde(default)]
    pub joiner: Option<MemberId>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum App {
    Text {
        version: u16,
        message_id: Token,
        text: String,
        timestamp: u64,
        /// The group chain point that the author saw last.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chain: Option<ChainPoint>,
    },
    Receipt {
        version: u16,
        acknowledged: Token,
    },
    /// Deletes one message for all members.
    Delete {
        version: u16,
        message_id: Token,
        /// The log number of the deleted text, so that a member who
        /// gets it only as a deleted record knows why.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chain: Option<ChainPoint>,
    },
    /// Tokens sealed to one group member.
    Access {
        version: u16,
        to: MemberId,
        sealed: Blob,
    },
    /// The peer deleted a direct chat; nobody reads its log from now on.
    Left {
        version: u16,
    },
    /// The names of the features that the client supports.
    Caps {
        version: u16,
        caps: Vec<String>,
    },
    /// The signed key list that the sender holds for the gateway of
    /// the chat. The receiver compares it with its own list.
    Keys {
        version: u16,
        list: SignedKeyList,
    },
    /// A member with no access asks the person `to` (a root) for a
    /// right on the gateway `pin`, or on the gateway of the chat. The
    /// grant comes sealed to `reply_key`.
    AccessAsk {
        version: u16,
        id: Token,
        to: MemberId,
        #[serde(default)]
        pin: Option<Token>,
        reply_key: Token,
    },
    /// A member with access offers it to the person `to`.
    AccessOffer {
        version: u16,
        to: MemberId,
        #[serde(default)]
        pin: Option<Token>,
    },
    /// The answer to the ask `ask` of the person `to`: an access
    /// right, sealed to the key of the ask.
    AccessGrant {
        version: u16,
        ask: Token,
        to: MemberId,
        sealed: Blob,
    },
    /// The asked person says no.
    AccessRefuse {
        version: u16,
        ask: Token,
        to: MemberId,
    },
    /// The asker ends its open ask.
    AccessCancel {
        version: u16,
        ask: Token,
    },
    /// The new tokens of a direct chat after a device removal, sealed
    /// to one leaf: the write token for each leaf, and the manage token
    /// for a leaf of the person that holds it.
    DirectAccess {
        version: u16,
        to: MemberId,
        sealed: Blob,
    },
}

/// The name that says that a client adds devices to chats.
pub(super) const DEVICES_V1: &str = "devices-v1";
/// The name that says that a client takes part in access grants.
pub(super) const ACCESS_V1: &str = "access-v1";
/// The name that says that a client takes the new tokens of a direct
/// chat in a `DirectAccess` record.
pub(super) const DIRECT_ACCESS_V1: &str = "direct-access-v1";
/// The name that says that a client reads a device link of version 2.
pub(super) const RETURN_V1: &str = "return-v1";
/// The names of the caps record of this build.
const OWN_CAPS: [&str; 4] =
    [DEVICES_V1, ACCESS_V1, DIRECT_ACCESS_V1, RETURN_V1];

/// The names that this client gives in its caps record: `OWN_CAPS`,
/// but a test can have a client of before `return-v1`.
pub(super) fn own_caps() -> impl Iterator<Item = &'static str> {
    let all = device::reads_numbered();
    OWN_CAPS.into_iter().filter(move |name| all || *name != RETURN_V1)
}

/// The stored form of `Chat.caps`: a list of pairs, because a JSON map
/// needs text keys. The old form, a list of persons, loads as
/// `devices-v1` for each person.
mod caps_form {
    use super::{BTreeMap, BTreeSet, MemberId, DEVICES_V1};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Features(Vec<(MemberId, BTreeSet<String>)>),
        Devices(Vec<MemberId>),
    }

    pub fn serialize<S: Serializer>(
        caps: &BTreeMap<MemberId, BTreeSet<String>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        caps.iter().collect::<Vec<_>>().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<MemberId, BTreeSet<String>>, D::Error> {
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Features(list) => list.into_iter().collect(),
            Stored::Devices(list) => list
                .into_iter()
                .map(|member| {
                    (member, BTreeSet::from([DEVICES_V1.to_owned()]))
                })
                .collect(),
        })
    }
}
const MAX_CAPS: usize = 16;
const MAX_CAP_NAME: usize = 32;

/// Checks a caps record: `None` when it breaks the limits, else the
/// names in it.
pub(super) fn caps_support(
    version: u16,
    caps: &[String],
) -> Option<BTreeSet<String>> {
    let fits = version == 1
        && caps.len() <= MAX_CAPS
        && caps.iter().all(|name| name.len() <= MAX_CAP_NAME);
    fits.then(|| caps.iter().cloned().collect())
}

/// The other persons of the chat whose client is not ready for a
/// feature: a writer whose caps do not name it. For `devices-v1` also
/// a leaf with no devices. A reader sends no caps, so only its leaf
/// counts.
pub(super) fn unready_for(
    conn: &Connection,
    chat: &Chat,
    feature: &str,
) -> Result<Vec<MemberId>> {
    let named = |member: &MemberId| {
        chat.caps.get(member).is_some_and(|set| set.contains(feature))
    };
    let Some(gid) = &chat.group else {
        return Ok(Vec::new());
    };
    let mut late: BTreeSet<MemberId> =
        match (&chat.group_state, &chat.peer) {
            (Some(group), _) => group
                .roles
                .keys()
                .filter(|member| **member != chat.own)
                .filter(|member| super::group::tokens(group, member).0)
                .filter(|member| !named(member))
                .cloned()
                .collect(),
            (None, Some(peer)) if !named(peer) => {
                BTreeSet::from([peer.clone()])
            }
            _ => BTreeSet::new(),
        };
    if feature == DEVICES_V1 {
        late.extend(chat_crypto::old_leaf_roots(conn, gid)?);
    }
    Ok(late.into_iter().collect())
}

/// Like `unready_for`, with no look at the person `except`: its clients
/// are gone.
pub(super) fn unready_but(
    conn: &Connection,
    chat: &Chat,
    feature: &str,
    except: &MemberId,
) -> Result<Vec<MemberId>> {
    let mut late = unready_for(conn, chat, feature)?;
    late.retain(|member| member != except);
    Ok(late)
}

/// The other persons of the chat whose client is not ready for
/// devices.
pub(crate) fn unready_members(
    conn: &Connection,
    chat: &Chat,
) -> Result<Vec<MemberId>> {
    unready_for(conn, chat, DEVICES_V1)
}

/// True when each other writer of the chat named the feature in its
/// caps record. For `devices-v1` also each leaf lists `im.device.v1`.
pub(crate) fn chat_has(
    conn: &Connection,
    chat: &Chat,
    feature: &str,
) -> Result<bool> {
    if chat.group.is_none()
        || (chat.group_state.is_none() && chat.peer.is_none())
    {
        return Ok(false);
    }
    Ok(unready_for(conn, chat, feature)?.is_empty())
}

/// True when each other writer of the chat sent caps with devices and
/// each leaf lists `im.device.v1`. A reader sends no caps, so only its
/// leaf counts.
pub(crate) fn devices_ready(
    conn: &Connection,
    chat: &Chat,
) -> Result<bool> {
    chat_has(conn, chat, DEVICES_V1)
}

/// The number of a new device link of the own person in a chat, or
/// `None` for a link of version 1: a writer did not name `return-v1`,
/// and an old client refuses version 2. When a leaf of the person has a
/// number, each member read it, and a new link must not go below it.
pub(super) fn next_link_number(
    conn: &Connection,
    chat: &Chat,
    now: u64,
) -> Result<Option<u64>> {
    if chat.link_number == 0 && !chat_has(conn, chat, RETURN_V1)? {
        return Ok(None);
    }
    device::next_number(chat.link_number, now).map(Some)
}

/// True when the vault holds data but no client state of this format.
/// Such a vault must never become an empty new profile.
pub(super) fn has_foreign_records(conn: &Connection) -> Result<bool> {
    if record_get::<serde_json::Value>(conn, STATE)?.is_some() {
        return Ok(false);
    }
    // the format version is in each new vault; it is no profile data.
    // the chats of a backup come before the setup of a server.
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM im_records
         WHERE k != ?1 AND substr(k, 1, length(?2)) != ?2",
        [crate::vault::SCHEMA_KEY, super::restore::RESTORED],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

impl State {
    /// A first link or a voucher that did not finish leaves a state
    /// that is no profile: setup resumes. A `pending` secret alone
    /// does not make a profile. A registration or an enrollment on any
    /// gateway makes one.
    pub fn unfinished(&self) -> Result<bool> {
        self.first_gateway()?;
        Ok(self
            .gateways
            .iter()
            .all(|g| g.enrollment.is_none() && g.registration.is_none())
            && self.own.is_none()
            && self.chats.is_empty()
            && self.outbox.is_empty()
            && self.returning.is_empty())
    }

    pub fn load(conn: &Connection) -> Result<Self> {
        cached_get_with(conn, STATE, Self::fill_history)?
            .ok_or_else(|| anyhow!("stored client missing"))
    }

    /// Reads the history of each chat into a decoded state. A chat of
    /// an older state has its entries inline already.
    pub fn fill_history(
        conn: &Connection,
        state: &mut State,
    ) -> Result<()> {
        for chat in &mut state.chats {
            if !chat.messages.is_changed() {
                let entries = super::history::load(conn, &chat.id)?;
                chat.messages = super::history::Messages::loaded(entries);
            }
        }
        Ok(())
    }

    /// A join of before the answer slots waits for a welcome in a reply
    /// log, which protocol 4 never fills. It loads (so the profile
    /// opens) and ends here, with its secrets.
    fn close_old_joins(&mut self) {
        let none = no_token();
        for chat in &mut self.chats {
            let old = match &chat.stage {
                Stage::Joining { answer, .. } => answer.read == none,
                _ => false,
            } || chat
                .pending_join
                .as_ref()
                .is_some_and(|pending| pending.read == none);
            if old {
                super::join::close_attempt(chat);
            }
        }
    }

    /// Writes the state with no history, the changed chunks of each
    /// chat, and no chunk of a chat that is gone. The cached value is
    /// this state with each history marked as saved.
    pub fn save(&self, conn: &Connection) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(self)?);
        if bytes.len() > MAX_STATE {
            return Err(ClientProblem(Problem::ProfileFull).into());
        }
        // The state before this save is in the cache: each change goes
        // through `State::load` first.
        if let Some(before) = cached_peek::<State>(conn, STATE) {
            for old in &before.chats {
                if !self.chats.iter().any(|chat| chat.id == old.id) {
                    super::history::forget(conn, &old.id)?;
                }
            }
        }
        let mut saved = self.clone();
        for chat in &mut saved.chats {
            if chat.messages.is_changed() {
                super::history::store(conn, &chat.id, &chat.messages)?;
                chat.messages.mark_saved();
            }
        }
        cached_put(conn, STATE, &saved, &bytes)
    }

    pub fn chat_index(&self, id: &str) -> Result<usize> {
        self.chats
            .iter()
            .position(|chat| chat.id == id)
            .ok_or_else(|| anyhow!("chat missing"))
    }
}

impl Chat {
    /// The leaf key that signs for this device, `own` unless linked.
    pub fn own_leaf(&self) -> &MemberId {
        self.leaf.as_ref().unwrap_or(&self.own)
    }

    /// The number of devices of a member.
    pub fn devices_of(&self, member: &MemberId) -> usize {
        self.device_counts
            .iter()
            .find(|(known, _)| known == member)
            .map_or(1, |(_, count)| *count)
    }

    /// Adds a system line for each device change of a merged commit.
    pub fn note_devices(
        &mut self,
        changes: &[DeviceChange],
        commit: (u64, u64),
        first: usize,
    ) {
        let events = changes
            .iter()
            .map(|change| GroupEvent::Device {
                root: change.root.clone(),
                added: change.added,
            })
            .collect();
        self.add_events(events, commit, first);
    }

    /// Adds the one line for a commit that brought a person back. Its
    /// device changes show no lines.
    pub fn note_return(&mut self, root: &MemberId, commit: (u64, u64)) {
        let event = GroupEvent::Returned { root: root.clone() };
        self.add_events(vec![event], commit, 0);
    }

    /// Takes the leaf count of each person and the highest own link
    /// number from the MLS tree. Call it after each merge and each join.
    pub fn refresh_devices(&mut self, conn: &Connection) -> Result<()> {
        let gid = self.group.as_ref().ok_or_else(invalid)?;
        let mut counts = std::collections::BTreeMap::new();
        self.link_number = 0;
        for link in chat_crypto::leaf_links(conn, gid)?.into_values() {
            if link.root == self.own {
                self.link_number = self.link_number.max(link.number);
            }
            *counts.entry(link.root).or_insert(0usize) += 1;
        }
        self.device_counts =
            counts.into_iter().filter(|(_, n)| *n > 1).collect();
        Ok(())
    }

    /// Adds system lines for the commit at `seq`. `first` is the number
    /// of the first line of this commit.
    pub fn add_events(
        &mut self,
        events: Vec<GroupEvent>,
        (seq, at): (u64, u64),
        first: usize,
    ) {
        for (n, event) in events.into_iter().enumerate() {
            self.messages.push(History {
                id: format!("event-{seq}-{}", first + n),
                outgoing: false,
                text: String::new(),
                timestamp: at,
                delivery: Delivery::PeerReceived,
                sender: None,
                seq: None,
                record_token: None,
                deleted: false,
                event: Some(event),
            });
        }
    }

    /// A local line at the end of the chat, at time `at`.
    pub fn add_local_line(&mut self, event: GroupEvent, at: u64) {
        let id = format!("local-{at}-{}", self.messages.len());
        self.messages.push(History {
            id,
            outgoing: false,
            text: String::new(),
            timestamp: at,
            delivery: Delivery::PeerReceived,
            sender: None,
            seq: None,
            record_token: None,
            deleted: false,
            event: Some(event),
        });
    }

    /// The first line of a chat that came from another own device.
    pub fn add_moved_line(&mut self, at: u64) {
        self.messages.insert(
            0,
            History {
                id: "moved".to_owned(),
                outgoing: false,
                text: String::new(),
                timestamp: at,
                delivery: Delivery::PeerReceived,
                sender: None,
                seq: None,
                record_token: None,
                deleted: false,
                event: Some(GroupEvent::MovedHere),
            },
        );
    }

    /// Adds the line for a record of a newer version at `seq`.
    pub fn add_newer(&mut self, sender: MemberId, seq: u64, at: u64) {
        self.add_events(vec![GroupEvent::Newer { sender }], (seq, at), 0);
    }

    pub fn new(
        own: MemberId,
        stage: Stage,
        gateway: GatewayId,
    ) -> Result<Self> {
        Ok(Self {
            id: hex::encode(random_bytes::<16>()?),
            group: None,
            own,
            leaf: None,
            creator: None,
            peer: None,
            log: None,
            manage: None,
            cursor: 0,
            own_records: Vec::new(),
            stage,
            verified: None,
            candidate: None,
            messages: super::history::Messages::default(),
            draft: String::new(),
            label: None,
            read_count: None,
            read_seq: 0,
            synced: super::own_data::Synced::default(),
            saved: false,
            read_told: 0,
            read_at: 0,
            problem: None,
            kind: GroupKind::Direct,
            gateway,
            paid: false,
            writable: true,
            group_state: None,
            requests: Vec::new(),
            box_cursors: Vec::new(),
            pending_commit: None,
            closing: Vec::new(),
            closed_boxes: Vec::new(),
            refused_joiners: Vec::new(),
            leaving: false,
            departing: false,
            departure_out: None,
            lost: false,
            replaced: false,
            rotation: None,
            names: Vec::new(),
            checked: Vec::new(),
            chain: ChainPoint::default(),
            chain_points: Vec::new(),
            history_differs: false,
            chain_broken: false,
            unexplained: Vec::new(),
            deleted_seqs: Vec::new(),
            own_names: Vec::new(),
            aliases: Vec::new(),
            pending_join: None,
            caps_sent: false,
            caps_names: BTreeSet::new(),
            keys_sent: 0,
            caps: BTreeMap::new(),
            device_counts: Vec::new(),
            link_number: 0,
            maker: None,
            asks: Vec::new(),
            returns: Vec::new(),
        })
    }

    /// Gives each group member and each waiting person a local name of
    /// two random words, unique in this chat.
    pub fn name_members(&mut self) -> Result<()> {
        let mut members: Vec<MemberId> = self
            .group_state
            .as_ref()
            .map(|group| group.roles.keys().cloned().collect())
            .unwrap_or_default();
        members.extend(self.requests.iter().map(|r| r.member.clone()));
        for member in members {
            if self.names.iter().any(|(known, _)| *known == member) {
                continue;
            }
            loop {
                let [first, second] = random_bytes::<2>()?;
                let name = format!(
                    "{}-{}",
                    SYMBOLS[usize::from(first) % 64].1,
                    SYMBOLS[usize::from(second) % 64].1
                );
                if !self.names.iter().any(|(_, used)| *used == name) {
                    self.names.push((member.clone(), name));
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn name_of(&self, member: &MemberId) -> String {
        self.names.iter().find(|(known, _)| known == member).map_or_else(
            || hex::encode(&member.0 .0[..4]),
            |(_, name)| name.clone(),
        )
    }

    /// Takes a caps record of a person; an own device adds nothing.
    pub fn note_caps(
        &mut self,
        from: &MemberId,
        support: Option<BTreeSet<String>>,
    ) {
        if let Some(names) = support.filter(|_| *from != self.own) {
            self.caps.insert(from.clone(), names);
        }
    }

    pub fn ready(&self) -> bool {
        matches!(self.stage, Stage::Ready)
    }

    /// Records this client wrote. A client cannot decrypt its own MLS
    /// messages, so it skips them by number.
    pub fn note_own_record(&mut self, seq: u64) {
        self.own_records.push(seq);
        if self.own_records.len() > MAX_OWN_RECORDS {
            let cursor = self.cursor;
            self.own_records.retain(|record| *record > cursor);
        }
    }

    /// Whether a record of the log is the own pending commit. When the
    /// reply of its append was lost, its number is not known. MLS cannot
    /// read an own private message, so the bytes decide.
    pub fn is_pending_commit(&self, record: &im_wire::Record) -> bool {
        self.pending_commit.as_ref().is_some_and(|pending| {
            pending.seq == Some(record.seq)
                || record.payload.as_ref() == Some(&pending.commit)
        })
    }

    // An undeleted incoming text, not an event, after the read marker.
    fn is_unread(&self, message: &History) -> bool {
        is_incoming(message)
            && !message.deleted
            && message.seq.is_some_and(|seq| seq > self.read_seq)
    }

    pub fn first_unread(&self) -> Option<usize> {
        self.messages.iter().position(|message| self.is_unread(message))
    }

    pub fn unread(&self) -> usize {
        self.messages
            .iter()
            .filter(|message| self.is_unread(message))
            .count()
    }

    /// The largest log seq of an incoming text, or 0.
    pub fn last_incoming_seq(&self) -> u64 {
        incoming_seq(&self.messages)
    }

    /// Moves the read marker forward; it never moves back. True when it
    /// moved.
    pub fn mark_read_up_to(&mut self, seq: u64) -> bool {
        if seq <= self.read_seq {
            return false;
        }
        self.read_seq = seq;
        true
    }

    // The marker of a state of before `read_seq`: the old count of read
    // entries, and none means that all is read.
    fn load_read_marker(&mut self) {
        if self.read_seq != unset_seq() {
            return;
        }
        let count = self.read_count.take().map_or(usize::MAX, |count| {
            usize::try_from(count).unwrap_or(usize::MAX)
        });
        let end = count.min(self.messages.len());
        self.read_seq = incoming_seq(&self.messages[..end]);
    }
}

fn is_incoming(message: &History) -> bool {
    !message.outgoing && message.event.is_none()
}

fn incoming_seq(messages: &[super::history::Entry]) -> u64 {
    messages
        .iter()
        .filter(|message| is_incoming(message))
        .filter_map(|message| message.seq)
        .max()
        .unwrap_or(0)
}

// A stored chat with no `read_seq`: the load computes it.
fn unset_seq() -> u64 {
    u64::MAX
}

pub(super) fn token() -> Result<Token> {
    Ok(Fixed(random_bytes()?))
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static SHIFT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// Moves the client clock of this thread forward.
#[cfg(feature = "test-hooks")]
pub(super) fn advance_clock(seconds: u64) {
    SHIFT.with(|shift| shift.set(shift.get() + seconds as i64));
}

/// Sets the client clock of this thread to `unix` seconds, also into
/// the past (a stored sample of an older release).
#[cfg(feature = "test-hooks")]
pub(super) fn set_clock_at(unix: u64) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    SHIFT.with(|shift| shift.set(unix as i64 - now as i64));
}

pub(super) fn now() -> Result<u64> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    #[cfg(feature = "test-hooks")]
    let now = now.saturating_add_signed(SHIFT.with(std::cell::Cell::get));
    Ok(now)
}

pub(super) fn code(own: &MemberId, peer: &MemberId) -> Result<String> {
    verification_code(&own.0 .0, &peer.0 .0)
}

pub(super) fn seal(
    conn: &Connection,
    chat: &Chat,
    app: &App,
) -> Result<Blob> {
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let signer = load_signer(conn, chat.own_leaf())?;
    let plaintext = Zeroizing::new(serde_json::to_vec(app)?);
    Blob::new(chat_crypto::seal(conn, gid, &signer, &plaintext)?)
}

pub(super) fn invalid() -> anyhow::Error {
    chat_crypto::InvalidPacket.into()
}

pub(super) fn decode(bytes: &[u8]) -> Result<App> {
    serde_json::from_slice(bytes).map_err(|_| invalid())
}

/// The version of each `App` record that this build writes.
const APP_VERSION: u16 = 1;

/// The `kind` tags of `App`.
const APP_KINDS: [&str; 13] = [
    "text",
    "receipt",
    "delete",
    "access",
    "left",
    "caps",
    "keys",
    "access_ask",
    "access_offer",
    "access_grant",
    "access_refuse",
    "access_cancel",
    "direct_access",
];

/// Whether a record comes from a newer client: a JSON object whose
/// string `kind` is unknown, or a known kind with a `version` above
/// `APP_VERSION`. A known kind of the current version that does not
/// decode is bad, not newer.
pub(super) fn is_newer(bytes: &[u8]) -> bool {
    newer_than(bytes, &APP_KINDS)
}

/// `is_newer` for a reader that knows the `kinds`.
fn newer_than(bytes: &[u8], kinds: &[&str]) -> bool {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes)
    else {
        return false;
    };
    let Some(kind) = value.get("kind").and_then(|kind| kind.as_str())
    else {
        return false;
    };
    if !kinds.contains(&kind) {
        return true;
    }
    value
        .get("version")
        .and_then(|version| version.as_u64())
        .is_some_and(|version| version > u64::from(APP_VERSION))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare_chat() -> Chat {
        Chat::new(MemberId(Fixed([1; 32])), Stage::Ready, 0).unwrap()
    }

    /// One sample of each `App` variant. The match has no wildcard, so
    /// a new variant does not build until it has a sample here.
    fn app_samples() -> Vec<App> {
        let token = Fixed([1; 32]);
        let member = MemberId(Fixed([2; 32]));
        let blob = Blob::new(vec![3]).unwrap();
        let samples = vec![
            App::Text {
                version: 1,
                message_id: token.clone(),
                text: "hi".into(),
                timestamp: 1,
                chain: None,
            },
            App::Receipt { version: 1, acknowledged: token.clone() },
            App::Delete {
                version: 1,
                message_id: token.clone(),
                seq: None,
                chain: None,
            },
            App::Access {
                version: 1,
                to: member.clone(),
                sealed: blob.clone(),
            },
            App::Left { version: 1 },
            App::Caps { version: 1, caps: Vec::new() },
            App::Keys {
                version: 1,
                list: SignedKeyList {
                    counter: 1,
                    keys: Vec::new(),
                    certificate: blob.clone(),
                    signature: blob.clone(),
                },
            },
            App::AccessAsk {
                version: 1,
                id: token.clone(),
                to: member.clone(),
                pin: None,
                reply_key: token.clone(),
            },
            App::AccessOffer { version: 1, to: member.clone(), pin: None },
            App::AccessGrant {
                version: 1,
                ask: token.clone(),
                to: member.clone(),
                sealed: blob.clone(),
            },
            App::AccessRefuse {
                version: 1,
                ask: token.clone(),
                to: member.clone(),
            },
            App::AccessCancel { version: 1, ask: token },
            App::DirectAccess { version: 1, to: member, sealed: blob },
        ];
        for (number, app) in samples.iter().enumerate() {
            let place = match app {
                App::Text { .. } => 0,
                App::Receipt { .. } => 1,
                App::Delete { .. } => 2,
                App::Access { .. } => 3,
                App::Left { .. } => 4,
                App::Caps { .. } => 5,
                App::Keys { .. } => 6,
                App::AccessAsk { .. } => 7,
                App::AccessOffer { .. } => 8,
                App::AccessGrant { .. } => 9,
                App::AccessRefuse { .. } => 10,
                App::AccessCancel { .. } => 11,
                App::DirectAccess { .. } => 12,
            };
            assert_eq!(place, number);
        }
        samples
    }

    #[test]
    fn each_app_kind_is_in_the_hand_list() {
        let samples = app_samples();
        assert_eq!(samples.len(), APP_KINDS.len());
        let mut kinds = std::collections::BTreeSet::new();
        for app in &samples {
            let value = serde_json::to_value(app).unwrap();
            let kind = value["kind"].as_str().unwrap().to_owned();
            assert!(APP_KINDS.contains(&kind.as_str()), "{kind}");
            kinds.insert(kind);
            // A current record is never read as newer.
            assert!(!is_newer(&serde_json::to_vec(app).unwrap()));
        }
        assert_eq!(kinds.len(), APP_KINDS.len());
    }

    #[test]
    fn an_old_client_skips_direct_access() {
        let record = serde_json::to_vec(&App::DirectAccess {
            version: 1,
            to: MemberId(Fixed([2; 32])),
            sealed: Blob::new(vec![3]).unwrap(),
        })
        .unwrap();
        // A build before `DirectAccess` knows the first 12 kinds: the
        // record is newer, so its `receive` adds a line and reads on.
        // No record goes to a peer without `direct-access-v1`; only an
        // older own device of the holder can get one.
        assert!(newer_than(&record, &APP_KINDS[..12]));
        assert!(!is_newer(&record));
        assert!(decode(&record).is_ok());
    }

    #[test]
    fn an_old_state_loads_with_the_code_warning_on() {
        let old = serde_json::json!({"chats": [], "outbox": []});
        let state: State = serde_json::from_value(old).unwrap();
        assert!(state.code_warning);
        let off = serde_json::json!({
            "chats": [], "outbox": [], "code_warning": false,
        });
        let state: State = serde_json::from_value(off).unwrap();
        assert!(!state.code_warning);
        let again = serde_json::to_value(&state).unwrap();
        assert_eq!(again["code_warning"], false);
    }

    #[test]
    fn an_app_record_with_an_unknown_field_reads() {
        let json = br#"{"kind":"left","version":1,"later":true}"#;
        assert!(matches!(decode(json), Ok(App::Left { version: 1 })));
        assert!(!is_newer(json));
        assert!(is_newer(br#"{"kind":"left","version":2}"#));
        assert!(is_newer(br#"{"kind":"poll"}"#));
        assert!(!is_newer(br#"{"kind":1}"#));
        assert!(!is_newer(b"[1]"));
        // A known kind of the current version with bad fields is bad.
        assert!(!is_newer(br#"{"kind":"text","version":1}"#));
    }

    #[test]
    fn stored_peer_caps_load_as_devices() {
        let mut value = serde_json::to_value(bare_chat()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("caps");
        let peer = MemberId(Fixed([7; 32]));
        object.insert(
            "peer_caps".to_owned(),
            serde_json::to_value(vec![peer.clone()]).unwrap(),
        );
        let chat: Chat = serde_json::from_value(value).unwrap();
        assert_eq!(
            chat.caps.get(&peer),
            Some(&BTreeSet::from([DEVICES_V1.to_owned()]))
        );
        // The new form stores and loads again.
        let again: Chat =
            serde_json::from_value(serde_json::to_value(&chat).unwrap())
                .unwrap();
        assert_eq!(again.caps, chat.caps);
    }

    #[test]
    fn a_stored_log_target_loads_as_a_log() {
        let log = serde_json::json!({
            "log": tok(1), "read": tok(2), "write": tok(3)
        });
        let old = serde_json::json!({
            "chat": "c", "payload": serde_json::to_value(
                Blob::new(vec![1]).unwrap()).unwrap(),
            "purpose": {"kind": "welcome"}, "log": log,
        });
        let item: Outgoing = serde_json::from_value(old).unwrap();
        assert!(matches!(item.to, Some(Target::Log(_))));
        let slot = serde_json::to_value(Target::Answer {
            join_box: Fixed([4; 32]),
            number: 7,
        })
        .unwrap();
        let again: Target = serde_json::from_value(slot).unwrap();
        assert!(matches!(again, Target::Answer { number: 7, .. }));
    }

    #[test]
    fn an_old_join_loads_and_ends_closed() {
        let mut value = serde_json::to_value(bare_chat()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.insert(
            "stage".to_owned(),
            serde_json::json!({
                "stage": "joining",
                "reply": {"log": tok(1), "read": tok(2), "write": tok(3)},
                "expires_at": 9, "group": true, "expected": null,
            }),
        );
        object.insert(
            "pending_join".to_owned(),
            serde_json::json!({
                "group_id": tok(4), "kind": "link", "join_box": tok(5),
                "write": tok(6), "secret": tok(7),
                "package": serde_json::to_value(
                    Blob::new(vec![1]).unwrap()).unwrap(),
                "request": null, "posted": "Yes",
            }),
        );
        let stored = serde_json::json!({
            "gateways": [], "chats": [value], "outbox": [],
        });
        let state: State = serde_json::from_value(stored).unwrap();
        assert!(matches!(state.chats[0].stage, Stage::Closed));
        assert!(state.chats[0].pending_join.is_none());
        // A current join stays.
        let mut chat = bare_chat();
        chat.stage = Stage::Joining {
            reply: None,
            answer: AnswerRef {
                join_box: Fixed([1; 32]),
                number: 0,
                read: Fixed([2; 32]),
            },
            expires_at: 9,
            group: false,
            expected: None,
        };
        let stored = serde_json::json!({
            "gateways": [], "chats": [chat], "outbox": [],
        });
        let state: State = serde_json::from_value(stored).unwrap();
        assert!(matches!(state.chats[0].stage, Stage::Joining { .. }));
    }

    #[test]
    fn a_feature_is_on_when_each_writer_named_it() {
        let conn = Connection::open_in_memory().unwrap();
        let peer = MemberId(Fixed([7; 32]));
        let mut chat = bare_chat();
        chat.group = Some(vec![9; 32]);
        chat.peer = Some(peer.clone());
        assert!(!chat_has(&conn, &chat, ACCESS_V1).unwrap());
        chat.note_caps(&peer, caps_support(1, &[DEVICES_V1.to_owned()]));
        assert!(!chat_has(&conn, &chat, ACCESS_V1).unwrap());
        chat.note_caps(&peer, caps_support(1, &[ACCESS_V1.to_owned()]));
        assert!(chat_has(&conn, &chat, ACCESS_V1).unwrap());
    }

    #[test]
    fn a_link_gets_a_number_when_each_writer_reads_it() {
        let conn = Connection::open_in_memory().unwrap();
        let peer = MemberId(Fixed([7; 32]));
        let mut chat = bare_chat();
        let number =
            |chat: &Chat| next_link_number(&conn, chat, 100).unwrap();
        chat.group = Some(vec![9; 32]);
        chat.peer = Some(peer.clone());
        assert_eq!(number(&chat), None, "no caps yet");
        let names = [DEVICES_V1, ACCESS_V1, DIRECT_ACCESS_V1];
        let names = names.map(str::to_owned);
        chat.note_caps(&peer, caps_support(1, &names));
        assert_eq!(number(&chat), None, "an old client");
        chat.link_number = 100;
        assert_eq!(number(&chat), Some(101), "a number never goes away");
        chat.link_number = 0;
        chat.note_caps(&peer, caps_support(1, &[RETURN_V1.to_owned()]));
        assert_eq!(number(&chat), Some(100));
    }

    #[test]
    fn an_old_chat_loads_with_no_leaf() {
        let mut value = serde_json::to_value(bare_chat()).unwrap();
        value.as_object_mut().unwrap().remove("leaf");
        let chat: Chat = serde_json::from_value(value).unwrap();
        assert!(chat.leaf.is_none());
        assert_eq!(chat.own_leaf(), &chat.own);
    }

    #[test]
    fn a_linked_chat_signs_with_its_leaf() {
        let mut chat = bare_chat();
        chat.leaf = Some(MemberId(Fixed([2; 32])));
        assert_eq!(chat.own_leaf(), &MemberId(Fixed([2; 32])));
        assert_eq!(chat.own, MemberId(Fixed([1; 32])));
    }

    fn line(seq: Option<u64>, outgoing: bool) -> History {
        History {
            id: format!("m{seq:?}"),
            outgoing,
            text: "hi".into(),
            timestamp: 5,
            delivery: Delivery::PeerReceived,
            sender: None,
            seq,
            record_token: None,
            deleted: false,
            event: None,
        }
    }

    // in 3, out 4, in 7, in 9
    fn read_chat() -> Chat {
        let mut chat = bare_chat();
        chat.messages = crate::client::history::Messages::loaded(vec![
            line(Some(3), false),
            line(Some(4), true),
            line(Some(7), false),
            line(Some(9), false),
        ]);
        chat
    }

    fn loaded(count: Option<u64>) -> Chat {
        let chat = read_chat();
        let mut value = serde_json::to_value(&chat).unwrap();
        let object = value.as_object_mut().unwrap();
        // A state of before `read_seq` holds its history inline.
        let inline = serde_json::to_value(&chat.messages).unwrap();
        object.insert("messages".into(), inline);
        object.remove("read_seq");
        object.insert("read_count".into(), serde_json::json!(count));
        let mut state = State {
            gateways: Vec::new(),
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            own: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
        };
        let mut json = serde_json::to_value(&state).unwrap();
        json["chats"] = serde_json::json!([value]);
        state = serde_json::from_value(json).unwrap();
        state.chats.remove(0)
    }

    #[test]
    fn an_old_read_count_loads_as_a_seq() {
        assert_eq!(loaded(Some(3)).read_seq, 7);
        assert_eq!(loaded(Some(0)).read_seq, 0);
        assert_eq!(loaded(None).read_seq, 9);
    }

    #[test]
    fn unread_counts_by_seq() {
        let mut chat = read_chat();
        chat.read_seq = 7;
        assert_eq!(chat.unread(), 1);
        assert_eq!(chat.first_unread(), Some(3));
    }

    #[test]
    fn deleted_texts_do_not_count_as_unread() {
        let mut chat = read_chat();
        chat.read_seq = 3;
        assert_eq!(chat.unread(), 2);
        chat.messages.entry_mut(2).deleted = true;
        assert_eq!(chat.unread(), 1);
        assert_eq!(chat.first_unread(), Some(3));
        chat.messages.entry_mut(3).deleted = true;
        assert_eq!(chat.unread(), 0);
        assert_eq!(chat.first_unread(), None);
        assert_eq!(chat.read_seq, 3);
        assert_eq!(chat.last_incoming_seq(), 9);
    }

    #[test]
    fn deleting_read_text_keeps_newer_text_unread() {
        let mut chat = read_chat();
        chat.read_seq = 7;
        chat.messages.entry_mut(0).deleted = true;
        chat.messages.entry_mut(2).deleted = true;
        assert_eq!(chat.unread(), 1);
        assert_eq!(chat.first_unread(), Some(3));
        assert_eq!(chat.read_seq, 7);
    }

    #[test]
    fn an_event_line_with_no_seq_is_never_unread() {
        let mut chat = read_chat();
        chat.read_seq = 9;
        let mut left = line(None, false);
        left.event = Some(GroupEvent::PeerLeft);
        chat.messages.push(left);
        assert_eq!(chat.unread(), 0);
        assert_eq!(chat.first_unread(), None);
    }

    #[test]
    fn the_read_marker_does_not_move_back() {
        let mut chat = read_chat();
        assert!(chat.mark_read_up_to(chat.last_incoming_seq()));
        assert_eq!(chat.read_seq, 9);
        assert!(!chat.mark_read_up_to(7));
        assert_eq!(chat.read_seq, 9);
    }

    #[test]
    fn an_old_history_entry_reads() {
        let old = r#"{"id":"m1","outgoing":false,"text":"hi",
            "timestamp":5,"delivery":"PeerReceived"}"#;
        let entry: History = serde_json::from_str(old).unwrap();
        assert!(entry.event.is_none());
        assert_eq!(entry.text, "hi");
    }
    fn tok(byte: u8) -> serde_json::Value {
        serde_json::to_value(Fixed([byte; 32])).unwrap()
    }

    fn own_value() -> serde_json::Value {
        let own = OwnDevices {
            gid: Some(vec![1; 16]),
            leaf: MemberId(Fixed([2; 32])),
            gateway: 0,
            log: None,
            manage: None,
            paid: false,
            cursor: 3,
            devices: None,
            offer: None,
            joining: None,
            pending: None,
            transfer: Vec::new(),
            arrivals: Vec::new(),
            outbox: Vec::new(),
            adopts: Vec::new(),
            waiting_data: Vec::new(),
            data_sent: true,
            gone_data: Vec::new(),
            history_asks: Vec::new(),
            history_out: Vec::new(),
            history_done: Vec::new(),
            history_in: None,
            history_asked: false,
            bindings: Vec::new(),
            leaves_sent: Vec::new(),
            removing: Vec::new(),
            sweep: Vec::new(),
            tokens_told: Vec::new(),
            rotation: None,
            returned: Vec::new(),
            tokens_unsent: false,
            tokens_seq: 0,
            skipped_tokens: None,
            self_refusals: 0,
            removal_lost: None,
        };
        serde_json::to_value(own).unwrap()
    }

    fn old_log() -> serde_json::Value {
        serde_json::json!({"log": tok(5), "read": tok(6), "write": tok(7)})
    }

    fn old_offer(request: bool) -> serde_json::Value {
        let waiting = serde_json::json!({
            "package": serde_json::to_value(Blob::new(vec![1; 9]).unwrap())
                .unwrap(),
            "name": "Phone",
            "reply": old_log(),
            "leaf": tok(8),
            "sas": "123 456",
        });
        serde_json::json!({
            "join_box": tok(1), "write": tok(2), "secret": tok(3),
            "expires_at": 99, "after": 0,
            "reply": old_log(), "reply_manage": tok(9),
            "request": if request { waiting } else { serde_json::Value::Null },
        })
    }

    #[test]
    fn an_own_record_with_no_gateway_loads_on_the_first_gateway() {
        let mut value = own_value();
        value.as_object_mut().unwrap().remove("gateway");
        let own: OwnDevices = serde_json::from_value(value).unwrap();
        assert_eq!(own.gateway, 0);
    }

    #[test]
    fn an_old_offer_is_dropped_at_load() {
        for request in [false, true] {
            let mut value = own_value();
            value["offer"] = old_offer(request);
            let own: OwnDevices = serde_json::from_value(value).unwrap();
            assert!(own.offer.is_none());
            assert_eq!(own.cursor, 3);
            assert!(own.gid.is_some());
        }
    }

    #[test]
    fn a_link_with_a_reply_log_is_dropped_at_load() {
        // The form of D2 before the answer slots: a reply log.
        let mut value = own_value();
        value["gid"] = serde_json::Value::Null;
        value["joining"] = serde_json::json!({
            "reply_log": tok(5), "reply_read": tok(6), "primary": tok(4),
            "sas": "123 456", "secret": tok(3), "reply_private": tok(2),
            "expires_at": 99, "join_box": tok(1),
        });
        let own: OwnDevices = serde_json::from_value(value).unwrap();
        assert!(own.joining.is_none());
        assert!(own.gid.is_none() && own.devices.is_none());
    }

    #[test]
    fn an_old_join_is_dropped_at_load() {
        let mut value = own_value();
        value["gid"] = serde_json::Value::Null;
        value["joining"] = serde_json::json!({
            "reply": old_log(), "primary": tok(4), "sas": "123 456",
            "secret": tok(3), "expires_at": 99, "join_box": tok(1),
        });
        let own: OwnDevices = serde_json::from_value(value).unwrap();
        assert!(own.joining.is_none());
        assert!(own.gid.is_none() && own.devices.is_none());
    }

    #[test]
    fn a_linked_profile_without_a_link_loads_unchanged() {
        let mut value = own_value();
        let object = value.as_object_mut().unwrap();
        object.remove("offer");
        object.remove("joining");
        let own: OwnDevices = serde_json::from_value(value).unwrap();
        assert!(own.offer.is_none() && own.joining.is_none());
        assert_eq!(own.gid, Some(vec![1; 16]));
        // A current offer survives a save and a load.
        let mut value = own_value();
        let offer = LinkOffer {
            join_box: Fixed([1; 32]),
            write: Fixed([2; 32]),
            secret: Fixed([3; 32]),
            expires_at: 99,
            after: 0,
            request: None,
            salt: None,
        };
        value["offer"] = serde_json::to_value(offer).unwrap();
        let own: OwnDevices = serde_json::from_value(value).unwrap();
        assert_eq!(own.offer.unwrap().expires_at, 99);
    }
}
