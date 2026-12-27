//! The primary brings a new device into each chat. The two
//! devices talk by self group events: offer, leaf, link, key package,
//! and welcome. The adds come one by one with pauses.

use super::gateway::{Gateway, GatewayId};
use super::state::*;
use super::sync::valid_package;
use super::{Client, ConnectionInfo, ReturnView};
use crate::{
    chat_crypto::{self, self_group, Plan},
    group::{
        device::{
            link_of, sign_device, sign_link, verify_link, DeviceChange,
            DeviceLink,
        },
        forget_signer,
        link_code::{GatewayGrant, GRANT_VERSION},
        load_signer, new_identity, GroupKind, LogRef, MemberId,
    },
    mailbox::ServiceError,
};
use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_wire::{Blob, Code, Fixed, Operation, Reply, Token};
use openmls::prelude::{BasicCredential, CredentialWithKey};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;
use tls_codec::Serialize as TlsSerialize;
use zeroize::Zeroizing;

/// The self log reads in a row, each followed by a refused own append,
/// after which `Snapshot::self_log_closed` is set.
pub(super) const SELF_CLOSED_AFTER: u8 = 3;
pub(super) const EVENT_VERSION: u16 = 1;
/// The start of the welcome payload: the log number and the chain
/// hash of the add commit follow, then the MLS welcome.
const WELCOME_MAGIC: &[u8; 4] = b"IMW2";
/// The shortest pause after an add.
pub(super) const MIN_PAUSE: u64 = 5;
/// The longest pause after an add, if no test changes it.
pub(super) const MAX_PAUSE: Duration = Duration::from_secs(60);

/// An event between the devices of one person in the self group.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum SelfApp {
    /// The primary offers a chat to a new device.
    Offer { version: u16, to: MemberId, chat: Box<ChatOffer> },
    /// The new device made its leaf key for the chat.
    Leaf { version: u16, gid: Blob, leaf: MemberId },
    /// The primary signed the leaf with the root of the chat.
    Link { version: u16, to: MemberId, gid: Blob, link: DeviceLink },
    /// The key package of the new device for the chat.
    Package { version: u16, gid: Blob, package: Blob },
    /// The welcome of the add, in the form of a reply log record, and
    /// the tokens at the add: the offer can hold rotated ones.
    Welcome {
        version: u16,
        to: MemberId,
        gid: Blob,
        payload: Blob,
        #[serde(default)]
        access: Option<WelcomeAccess>,
        /// The names that each other person gave in its caps record.
        /// The new device cannot read the old records. An old welcome
        /// has none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        caps: Vec<(MemberId, BTreeSet<String>)>,
    },
    /// A device that made a chat gives its root to the primary.
    Root { version: u16, chat: Box<ChatOffer>, secret: Secret },
    /// The primary gives the maker its key package for the chat.
    Adopt { version: u16, to: MemberId, gid: Blob, package: Blob },
    /// The primary joined the chat and holds the root.
    Rooted { version: u16, to: MemberId, gid: Blob },
    /// An own device left the chat as a person.
    Left { version: u16, gid: Blob },
    /// The leaf of the sender in each of its chats, the whole list. A
    /// removal of a device keeps the leaves that an own device names.
    Leaves { version: u16, leaves: Vec<(Blob, MemberId)> },
    /// An own device redeemed a voucher or added a gateway: the other
    /// devices add it and take the secrets that they do not hold.
    Gateway { version: u16, grant: GatewayGrant },
    /// Own data of one chat: names, marks, and the read marker.
    Data { version: u16, data: super::own_data::ChatData },
    /// A device that lacks the older history of its chats asks the
    /// primary for it.
    /// A note to self of an own device (saved messages).
    Note { version: u16, id: String, text: String, at: u64 },
    /// The delete of a note.
    NoteDeleted { version: u16, id: String },
    HistoryAsk {
        version: u16,
        /// The person asked (Get older messages), not the device alone.
        #[serde(default)]
        again: bool,
    },
    /// The primary gives a device the transfer log of the history: its
    /// read and manage tokens, the key of the parts, and the chats with
    /// the count of their entries.
    History {
        version: u16,
        to: MemberId,
        log: im_wire::LogId,
        read: Token,
        manage: Token,
        key: Secret,
        chats: Vec<(Blob, u32)>,
    },
    /// The current write and manage tokens of the self log, for each
    /// other own device. A newer record replaces an older one.
    Tokens { version: u16, write: Token, manage: Token },
    /// A commit took this device from the chat while it stays an own
    /// device: the primary can add it again.
    Lost { version: u16, gid: Blob },
    /// The primary gives the key of the archives, never the recovery
    /// key or the key of the roots.
    BackupKey { version: u16, archive: Secret, id: Blob },
    /// A device with no archive key asks the primary for it.
    BackupAsk { version: u16 },
    /// The primary gives the sealed copy of the roots for the archives.
    /// No device can open it without the words.
    KeyCopy { version: u16, copy: super::key_copy::SealedCopy },
    /// An own device wrote an archive with this key at this time.
    BackupMade { version: u16, id: Blob, at: u64 },
}

/// The raw private key of a root signer. It is erased on drop, it has
/// no `Debug`, and it is on the wire in the form of a `Blob`.
pub(super) struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub(super) fn new(bytes: Zeroizing<Vec<u8>>) -> Self {
        Self(bytes)
    }

    /// The secret as a key of 32 bytes.
    pub(super) fn key(&self) -> Result<Zeroizing<[u8; 32]>> {
        let key: [u8; 32] =
            self.0.as_slice().try_into().map_err(|_| invalid())?;
        Ok(Zeroizing::new(key))
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Self(Zeroizing::new(self.0.to_vec()))
    }
}

impl Serialize for Secret {
    fn serialize<S: serde::Serializer>(
        &self,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        let text = Zeroizing::new(URL_SAFE_NO_PAD.encode(&*self.0));
        s.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Self, D::Error> {
        let text = Zeroizing::new(String::deserialize(d)?);
        if text.len() > 1024 {
            return Err(serde::de::Error::custom("secret too long"));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(text.as_bytes())
            .map_err(|_| serde::de::Error::custom("invalid secret"))?;
        Ok(Self(Zeroizing::new(bytes)))
    }
}

/// The log tokens of the primary when it sends the welcome.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct WelcomeAccess {
    pub write: Token,
    pub manage: Option<Token>,
}

/// What a new device needs to use a chat.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct ChatOffer {
    pub gid: Blob,
    pub kind: GroupKind,
    pub log: LogRef,
    pub manage: Option<Token>,
    pub root: MemberId,
    pub peer: Option<MemberId>,
    pub creator: Option<MemberId>,
    pub label: Option<String>,
    pub own_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_name_revision: Option<u64>,
    /// The gateway of the chat log. None is the gateway of the self
    /// group (the first gateway for an older profile), and an old device
    /// reads such an offer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gateway: Option<ConnectionInfo>,
    /// The own data of the chat (stage 3b); an old offer has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<(MemberId, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<Compared>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checked: Vec<(MemberId, u64)>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub read_seq: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Why a new device does not join a chat yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferState {
    /// The device joins after the steps and the pause.
    Soon,
    /// The person, by this name, did not open the new version yet.
    OldPeer(String),
    /// This person only reads the group.
    ReadOnly,
    /// This client came back into the group, and no other member proved
    /// yet that it is the real one.
    Unproved,
}

/// Computed progress of a chat transfer; never a stored or wire field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferProgress {
    Offered,
    Linked,
    Committing,
    Waiting,
}

/// A chat that a new device did not join yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferView {
    pub device: MemberId,
    pub progress: TransferProgress,
    pub chat: String,
    pub state: TransferState,
}

impl SelfApp {
    fn version(&self) -> u16 {
        match self {
            Self::Offer { version, .. }
            | Self::Leaf { version, .. }
            | Self::Link { version, .. }
            | Self::Package { version, .. }
            | Self::Welcome { version, .. }
            | Self::Root { version, .. }
            | Self::Adopt { version, .. }
            | Self::Rooted { version, .. }
            | Self::Left { version, .. }
            | Self::Leaves { version, .. }
            | Self::Gateway { version, .. }
            | Self::Data { version, .. }
            | Self::HistoryAsk { version, .. }
            | Self::Note { version, .. }
            | Self::NoteDeleted { version, .. }
            | Self::History { version, .. }
            | Self::Tokens { version, .. }
            | Self::BackupKey { version, .. }
            | Self::KeyCopy { version, .. }
            | Self::BackupAsk { version }
            | Self::BackupMade { version, .. }
            | Self::Lost { version, .. } => *version,
        }
    }
}

/// Whether this device takes an event from the own leaf `from`. The
/// primary sends offers, links, and welcomes to one device; the other
/// devices send leaves and key packages to the primary.
fn accepts(
    app: &SelfApp,
    from: &MemberId,
    own: &MemberId,
    primary: &MemberId,
) -> bool {
    if app.version() != EVENT_VERSION {
        return false;
    }
    match app {
        SelfApp::Offer { to, .. } | SelfApp::Link { to, .. } => {
            from == primary && to == own && own != primary
        }
        // The primary also takes the welcome of a maker that added it.
        SelfApp::Welcome { to, .. } => {
            to == own && ((from == primary) != (own == primary))
        }
        // Each device keeps the leaf of a new device as a binding, and
        // only the primary goes on with the transfer.
        SelfApp::Leaf { .. } => from != own,
        SelfApp::Package { .. } => own == primary && from != primary,
        SelfApp::Root { .. } => own == primary && from != primary,
        SelfApp::Adopt { to, .. } | SelfApp::Rooted { to, .. } => {
            from == primary && to == own && own != primary
        }
        SelfApp::Left { .. }
        | SelfApp::Leaves { .. }
        | SelfApp::Gateway { .. }
        | SelfApp::Data { .. }
        | SelfApp::Note { .. }
        | SelfApp::NoteDeleted { .. }
        | SelfApp::BackupMade { .. } => from != own,
        SelfApp::BackupKey { .. } | SelfApp::KeyCopy { .. } => {
            from == primary && own != primary
        }
        // The primary sends it; a device that removed another may too.
        SelfApp::Tokens { .. } => from != own,
        SelfApp::HistoryAsk { .. } | SelfApp::BackupAsk { .. } => {
            own == primary && from != own
        }
        SelfApp::History { to, .. } => {
            from == primary && to == own && own != primary
        }
        // Only the primary can add a device to a chat again.
        SelfApp::Lost { .. } => own == primary && from != own,
    }
}

/// A chat that a new device can join: a ready direct chat or group,
/// on any gateway (the offer names a gateway that is not the first).
/// A lost chat can add no device.
pub(super) fn transferable(chat: &Chat) -> bool {
    !chat.lost && joinable(chat)
}

/// The same with a lost chat. A departing chat is hidden and goes to no
/// device.
pub(super) fn joinable(chat: &Chat) -> bool {
    if chat.departing {
        return false;
    }
    let joinable = match chat.kind {
        GroupKind::Direct => chat.peer.is_some(),
        GroupKind::Group => chat.group_state.is_some(),
    };
    joinable && chat.ready() && chat.group.is_some() && chat.log.is_some()
}

/// A reader of a group cannot append the add, and its other devices
/// do not join until the role gives `send`.
pub(super) fn reads_only(chat: &Chat) -> bool {
    let Some(group) = &chat.group_state else { return false };
    chat.kind == GroupKind::Group
        && !(chat.writable && super::group::tokens(group, &chat.own).0)
}

pub(super) fn chat_of(state: &State, gid: &[u8]) -> Option<usize> {
    state.chats.iter().position(|chat| chat.group.as_deref() == Some(gid))
}

/// The label of a chat, as the snapshot shows it.
fn shown_label(chat: &Chat) -> String {
    let title = chat.group_state.as_ref().map(|g| g.title.clone());
    chat.label.clone().or(title).unwrap_or_else(|| {
        chat.peer.as_ref().map_or_else(
            || "new chat".to_owned(),
            |peer| format!("peer {}", hex::encode(&peer.0 .0[..4])),
        )
    })
}

/// The person that a chat waits for: the label of a direct chat, else
/// the name of one member, and "and N more" for several.
fn waited_for(chat: &Chat, late: &[MemberId]) -> String {
    let late: Vec<&MemberId> =
        late.iter().filter(|member| **member != chat.own).collect();
    if chat.kind != GroupKind::Group || late.is_empty() {
        return shown_label(chat);
    }
    let first = super::names::shown(chat, late[0]);
    match late.len() - 1 {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

fn credential(leaf: &MemberId) -> CredentialWithKey {
    let public = leaf.0 .0.to_vec();
    CredentialWithKey {
        credential: BasicCredential::new(public.clone()).into(),
        signature_key: public.into(),
    }
}

/// Keeps a database error, and skips each other error, so that a bad
/// event cannot stop the events after it.
fn skip_bad(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if error.is::<rusqlite::Error>() => Err(error),
        _ => Ok(()),
    }
}

/// The pause after an add: random in `min` ..= `max`.
fn pause(min: u64, max: Duration) -> Result<u64> {
    let max = max.as_secs();
    if max <= min {
        return Ok(max);
    }
    let random = u64::from_be_bytes(crate::vault::random_bytes()?);
    Ok(min + random % (max - min + 1))
}

/// The self leaves of the other devices, on the primary only.
fn other_devices(own: &OwnDevices) -> Vec<MemberId> {
    let list = own.devices.as_ref().filter(|d| d.primary == own.leaf);
    list.map_or_else(Vec::new, |list| {
        list.devices
            .iter()
            .map(|d| d.leaf.clone())
            .filter(|leaf| *leaf != own.leaf)
            .collect()
    })
}

/// The primary starts a transfer of each chat for each new device.
pub(super) fn start(state: &mut State, devices: &[MemberId]) {
    let chats: Vec<(Vec<u8>, Option<MemberId>)> = state
        .chats
        .iter()
        .filter(|chat| transferable(chat))
        .filter_map(|chat| Some((chat.group.clone()?, chat.maker.clone())))
        .collect();
    let Some(own) = state.own.as_mut() else { return };
    for device in devices {
        for (gid, maker) in &chats {
            if maker.as_ref() == Some(device) {
                continue;
            }
            let known = own
                .transfer
                .iter()
                .any(|t| t.gid == *gid && t.device == *device);
            if !known {
                own.transfer.push(Transfer {
                    gid: gid.clone(),
                    device: device.clone(),
                    step: Step::Waiting(WaitReason::OldPeer),
                    not_before: 0,
                    package: None,
                    late: Vec::new(),
                });
            }
        }
    }
}

/// Whether this device takes the event as a `lost` record: a test
/// counts these records.
pub(super) fn takes_lost(
    state: &State,
    bytes: &[u8],
    from: &MemberId,
) -> bool {
    let Ok(app @ SelfApp::Lost { .. }) =
        serde_json::from_slice::<SelfApp>(bytes)
    else {
        return false;
    };
    let Some(own) = &state.own else { return false };
    let Some(devices) = &own.devices else { return false };
    accepts(&app, from, &own.leaf, &devices.primary)
}

/// Handles one self group event from the own leaf `from`.
pub(super) fn receive(
    conn: &Connection,
    state: &mut State,
    bytes: &[u8],
    from: &MemberId,
    seq: u64,
) -> Result<()> {
    let Ok(app) = serde_json::from_slice::<SelfApp>(bytes) else {
        return Ok(());
    };
    let Some(own) = &state.own else { return Ok(()) };
    let Some(primary) = own.devices.as_ref().map(|d| d.primary.clone())
    else {
        return Ok(());
    };
    if !accepts(&app, from, &own.leaf, &primary) {
        return Ok(());
    }
    let is_primary = own.leaf == primary;
    skip_bad(match app {
        SelfApp::Offer { chat, .. } => offered(conn, state, *chat),
        SelfApp::Leaf { gid, leaf, .. } => {
            bound(state, from, gid.data(), &leaf);
            if is_primary {
                leaf_made(conn, state, gid.data(), from, &leaf)
            } else {
                Ok(())
            }
        }
        SelfApp::Link { gid, link, .. } => {
            linked(conn, state, gid.data(), &link)
        }
        SelfApp::Package { gid, package, .. } => {
            packaged(state, gid.data(), from, package)
        }
        SelfApp::Welcome { gid, payload, access, caps, .. } => {
            let maker = is_primary.then_some(from);
            welcomed(
                conn,
                state,
                (gid.data(), maker),
                payload.data(),
                (access, &caps),
            )
        }
        SelfApp::Root { chat, secret, .. } => {
            rooted_offer(conn, state, from, *chat, secret)
        }
        SelfApp::Adopt { gid, package, .. } => {
            adopted(state, gid.data(), package)
        }
        SelfApp::Rooted { gid, .. } => confirmed(state, gid.data()),
        SelfApp::Left { gid, .. } => left(conn, state, gid.data()),
        SelfApp::Leaves { leaves, .. } => {
            told_leaves(state, from, leaves);
            Ok(())
        }
        SelfApp::Tokens { write, manage, .. } => {
            // the tokens of an own rotation that did not go yet are the
            // newest, and so are the own tokens of a later seq
            if !own.tokens_unsent && seq >= own.tokens_seq {
                took_tokens(state, write, manage);
            } else if own.tokens_unsent {
                skipped_tokens(state, seq, write, manage);
            }
            Ok(())
        }
        SelfApp::Gateway { grant, .. } => {
            take_grant(state, &grant).map(|_| ())
        }
        SelfApp::Data { data, .. } => {
            super::own_data::apply(state, seq, &data);
            Ok(())
        }
        SelfApp::Note { id, text, at, .. } => {
            super::saved::noted(state, id, text, at);
            Ok(())
        }
        SelfApp::NoteDeleted { id, .. } => {
            super::saved::note_deleted(state, &id);
            Ok(())
        }
        SelfApp::HistoryAsk { again, .. } => {
            super::history_move::asked(state, from, again);
            Ok(())
        }
        SelfApp::History { log, read, manage, key, chats, .. } => {
            let chats = chats.into_iter().map(|(gid, _)| gid).collect();
            super::history_move::offered(
                state,
                from,
                (log, read, manage),
                key,
                chats,
            );
            Ok(())
        }
        SelfApp::BackupKey { archive, id, .. } => {
            let id = id.data();
            super::backup_state::took_key(conn, state, &archive, id)
        }
        SelfApp::KeyCopy { copy, .. } => {
            super::backup_state::took_copy(conn, copy)
        }
        SelfApp::BackupAsk { .. } => {
            super::backup_state::key_asked(conn, from)
        }
        SelfApp::BackupMade { id, at, .. } => {
            super::backup_state::made(conn, state, id.data(), at)
        }
        SelfApp::Lost { gid, .. } => {
            brought_back(conn, state, from, gid.data())
        }
    })
}

/// The longest endpoint that a grant or an offer can name.
const MAX_ENDPOINT: usize = 1024;
/// The longest shown name of a gateway.
const MAX_GATEWAY_NAME: usize = 100;

/// The gateway with this pin; a new one when this device has none.
/// An endpoint that cannot be right gives an error.
fn endpoint_ok(endpoint: &str) -> bool {
    !endpoint.is_empty() && endpoint.len() <= MAX_ENDPOINT
}

/// Whether `take_grant` can take this grant.
pub(super) fn grant_ok(grant: &GatewayGrant) -> bool {
    endpoint_ok(&grant.endpoint)
}

fn find_or_add(
    state: &mut State,
    connection: &ConnectionInfo,
) -> Result<GatewayId> {
    if !endpoint_ok(&connection.endpoint) {
        return Err(invalid());
    }
    state.add_gateway(connection.clone())
}

/// Takes a grant of an own device: the gateway, and each secret that
/// this device does not hold. A held registration or enrollment never
/// changes.
pub(super) fn take_grant(
    state: &mut State,
    grant: &GatewayGrant,
) -> Result<GatewayId> {
    ensure!(grant.version == GRANT_VERSION, "invalid gateway grant");
    let known = state.gateway_by_pin(&grant.pin).is_some();
    let id = find_or_add(
        state,
        &ConnectionInfo {
            endpoint: grant.endpoint.clone(),
            pin: grant.pin.clone(),
        },
    )?;
    let gateway = state.gateway_mut(id)?;
    let name = grant.name.trim();
    if !known
        && !name.is_empty()
        && name.len() <= MAX_GATEWAY_NAME
        && !name.chars().any(char::is_control)
    {
        gateway.name = name.to_owned();
    }
    if gateway.registration.is_none() {
        gateway.registration = grant.registration.clone();
    }
    if gateway.enrollment.is_none() {
        gateway.enrollment = grant.enrollment.clone();
    }
    Ok(id)
}

/// What the other devices need to use a gateway of this profile.
pub(super) fn grant_of(gateway: &Gateway) -> GatewayGrant {
    GatewayGrant {
        version: GRANT_VERSION,
        endpoint: gateway.connection.endpoint.clone(),
        pin: gateway.connection.pin.clone(),
        name: gateway.name.clone(),
        registration: gateway.registration.clone(),
        enrollment: gateway.enrollment.clone(),
    }
}

/// Queues the `gateway` event for the other own devices after this
/// device redeemed a voucher on a gateway.
pub(super) fn queue_gateway(
    state: &mut State,
    gateway: GatewayId,
) -> Result<()> {
    let grant = grant_of(state.gateway(gateway)?);
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    if own.devices.as_ref().is_none_or(|list| list.leaves().len() < 2) {
        return Ok(());
    }
    own.outbox.push(SelfApp::Gateway { version: EVENT_VERSION, grant });
    Ok(())
}

/// The primary takes the root of a chat that a device made. It joins
/// the chat by an add of that device. A root that is not the root of
/// the chat, or of a chat that the primary has, is skipped.
fn rooted_offer(
    conn: &Connection,
    state: &mut State,
    from: &MemberId,
    offer: ChatOffer,
    secret: Secret,
) -> Result<()> {
    let gid = offer.gid.data().to_vec();
    let peerless = offer.kind == GroupKind::Direct && offer.peer.is_none();
    let own = state.own.as_ref().ok_or_else(invalid)?;
    let known = own.arrivals.iter().any(|a| a.offer.gid.data() == gid);
    if peerless
        || known
        || state.chats.len() >= MAX_CHATS
        || chat_of(state, &gid).is_some()
    {
        return Ok(());
    }
    let root = chat_crypto::root_signer(&secret.0, &offer.root)?;
    let (signer, _, leaf) = new_identity(conn)?;
    // this device does not know the caps of the chat yet
    let link = sign_link(&root, &gid, &leaf)?;
    let extensions = crate::group::extension::member_extensions_at(
        offer.own_name.as_deref(),
        Some(&link),
        offer.own_name_revision,
    )?;
    let package = chat_crypto::key_package(
        conn,
        &signer,
        credential(&leaf),
        extensions,
    )?
    .tls_serialize_detached()?;
    let package = Blob::new(package)?;
    chat_crypto::keep_signer(conn, &root)?;
    let own = state.own.as_mut().ok_or_else(invalid)?;
    own.outbox.push(SelfApp::Adopt {
        version: EVENT_VERSION,
        to: from.clone(),
        gid: offer.gid.clone(),
        package,
    });
    own.arrivals.push(Arrival {
        offer,
        leaf,
        step: Step::Linked,
        maker: Some(from.clone()),
    });
    Ok(())
}

/// The maker takes the key package of the primary for the chat.
fn adopted(state: &mut State, gid: &[u8], package: Blob) -> Result<()> {
    valid_package(package.data())?;
    let own = state.own.as_mut().ok_or_else(invalid)?;
    if let Some(adopt) = own.adopts.iter_mut().find(|a| {
        a.gid == gid
            && a.step == AdoptStep::RootSent
            && a.package.is_none()
    }) {
        adopt.package = Some(package);
    }
    Ok(())
}

/// The maker learns that the primary joined and holds the root.
fn confirmed(state: &mut State, gid: &[u8]) -> Result<()> {
    let own = state.own.as_mut().ok_or_else(invalid)?;
    if let Some(adopt) = own
        .adopts
        .iter_mut()
        .find(|a| a.gid == gid && a.step == AdoptStep::Welcomed)
    {
        adopt.step = AdoptStep::Confirmed;
        adopt.package = None;
    }
    Ok(())
}

/// An own device left the chat as a person. A direct chat goes with
/// no record; a group chat is hidden, and this device leaves it too.
/// A chat that this device did not join yet ends: its arrival, its
/// adopt, and its transfer go, and an adopted root key is erased.
fn left(conn: &Connection, state: &mut State, gid: &[u8]) -> Result<()> {
    // The adopt of a departing group stays until the chat is deleted:
    // `delete_chat` needs it to erase the root of a maker.
    let mut keep_adopt = false;
    let comes_back = super::comeback::can_come_back(state, gid);
    super::kept::forget(conn, state, gid)?;
    if let Some(index) = chat_of(state, gid) {
        let chat = &mut state.chats[index];
        let id = chat.id.clone();
        // a lost or replaced device has no leaf that could leave; one
        // that comes back gets a new leaf, and leaves with it
        let over = chat.lost && !comes_back;
        if chat.kind == GroupKind::Direct || over {
            super::group::delete_chat(conn, state, &id)?;
        } else {
            chat.departing = true;
            // A commit that is not sent is dropped in MLS too; a sent
            // one stays, so `read_log` merges it.
            if chat
                .pending_commit
                .as_ref()
                .is_some_and(|p| p.seq.is_none())
            {
                let gid = chat.group.clone().ok_or_else(invalid)?;
                chat_crypto::clear_pending(conn, &gid)?;
                chat.pending_commit = None;
            }
            keep_adopt = true;
            state.outbox.retain(|item| item.chat != id);
        }
    }
    let own = state.own.as_mut().ok_or_else(invalid)?;
    for arrival in &own.arrivals {
        if arrival.offer.gid.data() == gid {
            forget_signer(conn, &arrival.leaf)?;
            if arrival.maker.is_some() {
                forget_signer(conn, &arrival.offer.root)?;
            }
        }
    }
    own.arrivals.retain(|a| a.offer.gid.data() != gid);
    own.adopts.retain(|a| keep_adopt || a.gid != gid);
    own.transfer.retain(|t| t.gid != gid);
    super::own_data::drop_waiting(state, gid);
    Ok(())
}

/// Queues the `left` event for the other own devices of a chat that
/// this device deletes.
pub(super) fn queue_left(state: &mut State, gid: &[u8]) -> Result<()> {
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    if own.devices.as_ref().is_none_or(|list| list.leaves().len() < 2) {
        return Ok(());
    }
    own.outbox.push(SelfApp::Left {
        version: EVENT_VERSION,
        gid: Blob::new(gid.to_vec())?,
    });
    Ok(())
}

/// Whether a commit that takes the own leaf from a chat makes it lost:
/// this device stays an own device, and the chat is not departing (a
/// leave can take the own leaves in parts).
pub(super) fn detects_loss(state: &State, index: usize) -> bool {
    state.listed() && !state.chats[index].departing
}

/// A commit took this device from a chat, and it stays an own device.
/// The chat keeps its history and sends nothing, and the primary hears
/// it one time by the self outbox, which a stop keeps.
pub(super) fn lost(state: &mut State, index: usize) -> Result<()> {
    let chat = &mut state.chats[index];
    if chat.lost {
        return Ok(());
    }
    let gid = chat.group.clone().ok_or_else(invalid)?;
    chat.lost = true;
    chat.pending_commit = None;
    super::kept::note_unproved(state, index)?;
    drop_sealed(state, index);
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    // no device adds the primary again
    if own.devices.as_ref().is_some_and(|list| list.primary == own.leaf) {
        drop_queued(state, index);
        return Ok(());
    }
    own.outbox.push(SelfApp::Lost {
        version: EVENT_VERSION,
        gid: Blob::new(gid)?,
    });
    Ok(())
}

/// A return of the own person took this device from a chat: another
/// device goes on, and this one stops for good. The record is skipped,
/// so MLS stays in its epoch. A pending own commit goes: its record can
/// come later in the log, and its merge would move this device to an
/// epoch that no other leaf has. No own return, new token, or waiting
/// record may reach the others. A departing chat is at its end.
pub(super) fn replaced(
    conn: &Connection,
    state: &mut State,
    index: usize,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    chat_crypto::clear_pending(conn, &gid)?;
    chat.pending_commit = None;
    chat.rotation = None;
    chat.replaced = true;
    chat.lost = true;
    if chat.departing {
        chat.stage = Stage::Closed;
    }
    drop_sealed(state, index);
    drop_queued(state, index);
    state.replaced_at.get_or_insert(now()?);
    super::kept::forget(conn, state, &gid)?;
    super::comeback::give_up(conn, state, &gid)
}

/// The problem of a lost chat: the primary does not come back, and a
/// replaced device neither.
pub(super) fn lost_problem(state: &State, chat: &Chat) -> super::Problem {
    if chat.replaced {
        return super::Problem::Replaced;
    }
    let own = state.own.as_ref();
    let primary = own.is_some_and(|own| {
        own.devices.as_ref().is_some_and(|list| list.primary == own.leaf)
    });
    if primary {
        super::Problem::LostPrimary
    } else {
        super::Problem::Lost
    }
}

/// Drops the waiting records of a chat that are sealed to an epoch
/// that this device left. A text among them shows as failed; a
/// deletion stays, because it is not sealed.
pub(super) fn drop_sealed(state: &mut State, index: usize) {
    let chat = &mut state.chats[index];
    state.outbox.retain(|item| {
        if item.chat != chat.id {
            return true;
        }
        match &item.purpose {
            Purpose::Erase { .. } => true,
            Purpose::Text { message } => {
                let at = chat.messages.iter().position(|entry| {
                    entry.id == *message
                        && entry.delivery == super::Delivery::Queued
                });
                if let Some(at) = at {
                    chat.messages.entry_mut(at).delivery =
                        super::Delivery::Failed;
                }
                false
            }
            _ => false,
        }
    });
}

/// Drops each waiting record of a chat that is lost for good, the
/// deletions too: no return comes, and they fill the outbox.
fn drop_queued(state: &mut State, index: usize) {
    let id = &state.chats[index].id;
    state.outbox.retain(|item| item.chat != *id);
}

/// The most returns that the primary keeps for the notices.
pub(super) const MAX_RETURNED: usize = 20;

/// The primary adds an own device again to a chat that a removal took
/// it from, by a new transfer. A device that is not listed, or a chat
/// where this device holds no root, gets nothing.
fn brought_back(
    conn: &Connection,
    state: &mut State,
    from: &MemberId,
    gid: &[u8],
) -> Result<()> {
    let own = state.own.as_ref().ok_or_else(invalid)?;
    let listed = own
        .devices
        .as_ref()
        .is_some_and(|list| list.leaves().contains(from));
    let Some(index) = chat_of(state, gid) else { return Ok(()) };
    let chat = &state.chats[index];
    if !listed
        || !transferable(chat)
        || load_signer(conn, &chat.own).is_err()
    {
        return Ok(());
    }
    let at = now()?;
    let own = state.own.as_mut().ok_or_else(invalid)?;
    // a repeat of the loss, while the transfer is open, is no new return
    let open = own.transfer.iter().any(|t| {
        t.gid == gid && t.device == *from && t.step != Step::Done
    });
    own.transfer.retain(|t| !(t.gid == gid && t.device == *from));
    // the old leaf of the device is not in the chat now
    own.bindings.retain(|b| !(b.gid == gid && b.device == *from));
    own.transfer.push(Transfer {
        gid: gid.to_vec(),
        device: from.clone(),
        step: Step::Waiting(WaitReason::OldPeer),
        not_before: 0,
        package: None,
        late: Vec::new(),
    });
    if !open {
        own.returned.push(Returned {
            device: from.clone(),
            gid: gid.to_vec(),
            at,
        });
    }
    let extra = own.returned.len().saturating_sub(MAX_RETURNED);
    own.returned.drain(..extra);
    Ok(())
}

/// Whether an offer of the chat `gid` can go here: a new chat, or a
/// lost chat of the same root that comes back.
fn takes_offer(state: &State, gid: &[u8], root: &MemberId) -> bool {
    chat_of(state, gid).is_none_or(|index| {
        let chat = &state.chats[index];
        chat.lost && chat.own == *root
    })
}

/// A new device makes its leaf for an offered chat.
fn offered(
    conn: &Connection,
    state: &mut State,
    offer: ChatOffer,
) -> Result<()> {
    let gid = offer.gid.data().to_vec();
    let peerless = offer.kind == GroupKind::Direct && offer.peer.is_none();
    if peerless || !takes_offer(state, &gid, &offer.root) {
        return Ok(());
    }
    let own = state.own.as_mut().ok_or_else(invalid)?;
    if own.arrivals.iter().any(|a| a.offer.gid.data() == gid) {
        return Ok(());
    }
    let (_, _, leaf) = new_identity(conn)?;
    own.outbox.push(SelfApp::Leaf {
        version: EVENT_VERSION,
        gid: offer.gid.clone(),
        leaf: leaf.clone(),
    });
    own.arrivals.push(Arrival {
        offer,
        leaf,
        step: Step::Offered,
        maker: None,
    });
    Ok(())
}

/// Keeps the leaf that the own device `from` made in a chat, when no
/// binding of it is there yet.
fn bound(state: &mut State, from: &MemberId, gid: &[u8], leaf: &MemberId) {
    let Some(own) = state.own.as_mut() else { return };
    let binding = Binding {
        device: from.clone(),
        gid: gid.to_vec(),
        leaf: leaf.clone(),
    };
    if !own.bindings.contains(&binding) {
        own.bindings.push(binding);
    }
}

/// The primary signs the new leaf with the root of the chat.
fn leaf_made(
    conn: &Connection,
    state: &mut State,
    gid: &[u8],
    from: &MemberId,
    leaf: &MemberId,
) -> Result<()> {
    let Some(index) = chat_of(state, gid) else { return Ok(()) };
    let chat = &state.chats[index];
    // The primary holds the root, also of a chat that it adopted.
    let signer = load_signer(conn, &chat.own)?;
    let number = next_link_number(conn, chat, now()?)?;
    let own = state.own.as_mut().ok_or_else(invalid)?;
    let Some(transfer) = own.transfer.iter_mut().find(|t| {
        t.gid == gid && t.device == *from && t.step == Step::Offered
    }) else {
        return Ok(());
    };
    let link = sign_device(&signer, gid, leaf, number)?;
    transfer.step = Step::Linked;
    own.outbox.push(SelfApp::Link {
        version: EVENT_VERSION,
        to: from.clone(),
        gid: Blob::new(gid.to_vec())?,
        link,
    });
    Ok(())
}

/// A new device makes its key package with the link and the own name.
fn linked(
    conn: &Connection,
    state: &mut State,
    gid: &[u8],
    link: &DeviceLink,
) -> Result<()> {
    let own = state.own.as_mut().ok_or_else(invalid)?;
    let Some(arrival) = own
        .arrivals
        .iter_mut()
        .find(|a| a.offer.gid.data() == gid && a.step == Step::Offered)
    else {
        return Ok(());
    };
    if link.root != arrival.offer.root
        || !verify_link(link, gid, &arrival.leaf)
    {
        return Ok(());
    }
    let signer = load_signer(conn, &arrival.leaf)?;
    let extensions = crate::group::extension::member_extensions_at(
        arrival.offer.own_name.as_deref(),
        Some(link),
        arrival.offer.own_name_revision,
    )?;
    let package = chat_crypto::key_package(
        conn,
        &signer,
        credential(&arrival.leaf),
        extensions,
    )?
    .tls_serialize_detached()?;
    arrival.step = Step::Linked;
    own.outbox.push(SelfApp::Package {
        version: EVENT_VERSION,
        gid: Blob::new(gid.to_vec())?,
        package: Blob::new(package)?,
    });
    Ok(())
}

/// The primary keeps the key package for the add.
fn packaged(
    state: &mut State,
    gid: &[u8],
    from: &MemberId,
    package: Blob,
) -> Result<()> {
    valid_package(package.data())?;
    let own = state.own.as_mut().ok_or_else(invalid)?;
    if let Some(transfer) = own.transfer.iter_mut().find(|t| {
        t.gid == gid
            && t.device == *from
            && t.step == Step::Linked
            && t.package.is_none()
    }) {
        transfer.package = Some(package);
    }
    Ok(())
}

/// A new device joins the chat from the welcome of the add.
pub(super) fn welcomed(
    conn: &Connection,
    state: &mut State,
    (gid, maker): (&[u8], Option<&MemberId>),
    payload: &[u8],
    (access, told): (
        Option<WelcomeAccess>,
        &[(MemberId, BTreeSet<String>)],
    ),
) -> Result<()> {
    let own = state.own.as_ref().ok_or_else(invalid)?;
    // The welcome of a maker fits only the arrival that it made.
    let Some(position) = own.arrivals.iter().position(|a| {
        a.offer.gid.data() == gid
            && a.step == Step::Linked
            && a.maker.as_ref() == maker
    }) else {
        return Ok(());
    };
    let back = chat_of(state, gid);
    let full = back.is_none() && state.chats.len() >= MAX_CHATS;
    if full || !takes_offer(state, gid, &own.arrivals[position].offer.root)
    {
        return Ok(());
    }
    let mut arrival = own.arrivals[position].clone();
    // An offer without a gateway is a chat on the gateway of the self
    // group, which both devices share.
    let gateway = match &arrival.offer.gateway {
        Some(connection) => find_or_add(state, connection)?,
        None => state.self_group_gateway()?.id,
    };
    // A tree on the server is read first; the welcome waits for it.
    if super::tree_object::hold_arrival(
        conn,
        (gid, maker),
        gateway,
        payload,
        (access.clone(), told),
    )? {
        return Ok(());
    }
    // The tokens at the add replace the tokens of the offer.
    if let Some(access) = access {
        arrival.offer.log.write = access.write;
        arrival.offer.manage = access.manage;
    }
    // The group of a lost chat has the same ID: it goes first, and it
    // comes back if the join fails.
    if back.is_some() {
        conn.execute_batch("SAVEPOINT lost_chat")?;
        chat_crypto::forget(conn, gid)?;
    }
    let joined = match arrival.offer.kind {
        GroupKind::Direct => {
            join_direct(conn, arrival, gid, payload, gateway)
        }
        GroupKind::Group => {
            join_group_chat(conn, state, arrival, gid, payload, gateway)
                .map(|(chat, _)| chat)
        }
    };
    if let Some(index) = back {
        if joined.is_err() {
            conn.execute_batch("ROLLBACK TO lost_chat")?;
            // the chat stays lost, and no other return comes
            drop_queued(state, index);
        }
        conn.execute_batch("RELEASE lost_chat")?;
    }
    let mut chat = joined?;
    if maker.is_some() || !told.is_empty() {
        known_caps(&mut chat, told);
    }
    if let Some(index) = back {
        came_back(conn, &mut state.chats[index], chat)?;
        // nothing of the old epoch goes out
        drop_sealed(state, index);
    } else {
        // a chat that the primary moved here has older messages on the
        // other devices; a chat that an own device made after the link
        // (a maker) has none.
        if maker.is_none() {
            chat.add_moved_line(now()?);
        }
        state.chats.push(chat);
    }
    if let Some(own) = state.own.as_mut() {
        own.arrivals.remove(position);
        if let Some(maker) = maker {
            own.outbox.push(SelfApp::Rooted {
                version: EVENT_VERSION,
                to: maker.clone(),
                gid: Blob::new(gid.to_vec())?,
            });
        }
    }
    Ok(())
}

/// A lost chat takes the group of its new leaf from `new`, the chat
/// that the join made. It keeps its ID, history, own data, place, and
/// verification of the same peer; the old leaf key goes.
pub(super) fn came_back(
    conn: &Connection,
    chat: &mut Chat,
    new: Chat,
) -> Result<()> {
    let old_leaf = chat.leaf.clone().filter(|leaf| {
        // a second answer to one request gives the same leaf
        *leaf != chat.own && Some(leaf) != new.leaf.as_ref()
    });
    chat.leaf = new.leaf;
    chat.creator = new.creator;
    // a check of another key is no check of this one
    if chat.peer != new.peer {
        chat.verified = None;
    }
    chat.peer = new.peer;
    chat.log = new.log;
    chat.manage = new.manage;
    chat.cursor = new.cursor;
    chat.stage = new.stage;
    chat.writable = new.writable;
    chat.group_state = new.group_state;
    chat.candidate = None;
    chat.pending_commit = None;
    chat.requests = new.requests;
    chat.box_cursors = new.box_cursors;
    chat.closing = new.closing;
    chat.refused_joiners = new.refused_joiners;
    chat.leaving = false;
    chat.departure_out = None;
    chat.rotation = None;
    chat.chain = new.chain;
    chat.chain_points = new.chain_points;
    chat.chain_broken = new.chain_broken;
    // the old epochs keep what they showed
    chat.history_differs |= new.history_differs;
    chat.unexplained = new.unexplained;
    chat.own_names = new.own_names;
    chat.device_counts = new.device_counts;
    chat.link_number = new.link_number;
    chat.pending_join = None;
    if !new.caps.is_empty() {
        chat.caps = new.caps;
    }
    chat.name_members()?;
    chat.lost = false;
    chat.replaced = false;
    if let Some(leaf) = old_leaf {
        forget_signer(conn, &leaf)?;
    }
    Ok(())
}

/// The maker added the primary only when each person of the chat had
/// sent caps, and the primary cannot read those old records.
pub(super) fn known_caps(
    chat: &mut Chat,
    told: &[(MemberId, BTreeSet<String>)],
) {
    let group = chat.group_state.as_ref();
    let people = group.map_or_else(
        || chat.peer.iter().cloned().collect(),
        |group| group.roles.keys().cloned().collect::<Vec<_>>(),
    );
    chat.caps = people
        .into_iter()
        .filter(|p| *p != chat.own)
        .map(|p| {
            // A person with no entry named `devices-v1`: the sender
            // was ready for devices.
            let names =
                told.iter().find(|(member, _)| *member == p).map_or_else(
                    || BTreeSet::from([DEVICES_V1.to_owned()]),
                    |(_, names)| names.clone(),
                );
            (p, names)
        })
        .collect();
}

/// The direct chat of a new device; it starts at the add.
pub(super) fn join_direct(
    conn: &Connection,
    arrival: Arrival,
    gid: &[u8],
    payload: &[u8],
    gateway: GatewayId,
) -> Result<Chat> {
    let offer = arrival.offer;
    let peer = offer.peer.clone().ok_or_else(invalid)?;
    let rest = payload.strip_prefix(WELCOME_MAGIC).ok_or_else(invalid)?;
    if rest.len() < 40 {
        return Err(invalid());
    }
    let (seq, rest) = rest.split_at(8);
    let (_, welcome) = rest.split_at(32);
    let seq = u64::from_be_bytes(seq.try_into()?);
    let joined = chat_crypto::join_device(
        conn,
        welcome,
        &arrival.leaf.0,
        &offer.root.0,
        &peer.0,
    )?;
    if joined != gid {
        chat_crypto::forget(conn, &joined)?;
        return Err(invalid());
    }
    let mut chat = Chat::new(offer.root.clone(), Stage::Ready, gateway)?;
    chat.group = Some(joined);
    chat.maker = arrival.maker;
    chat.leaf = Some(arrival.leaf);
    chat.peer = Some(peer);
    chat.creator = offer.creator.clone();
    chat.log = Some(offer.log.clone());
    chat.manage = offer.manage.clone();
    chat.label.clone_from(&offer.label);
    chat.kind = offer.kind;
    chat.cursor = seq;
    chat.refresh_devices(conn)?;
    super::own_data::apply_offer(&mut chat, &offer);
    Ok(chat)
}

/// The group of a new device: its cursor and chain start at the add,
/// and the tokens come with the offer. Gives the maker of the welcome
/// too.
pub(super) fn join_group_chat(
    conn: &Connection,
    state: &State,
    arrival: Arrival,
    gid: &[u8],
    payload: &[u8],
    gateway: GatewayId,
) -> Result<(Chat, MemberId)> {
    let offer = arrival.offer;
    // a lost chat of this group ID is not active: it comes back
    let active: Vec<Vec<u8>> = state
        .chats
        .iter()
        .filter(|chat| !matches!(chat.stage, Stage::Closed))
        .filter_map(|chat| chat.group.clone())
        .filter(|group| group != gid)
        .collect();
    let expected: Token = Fixed(gid.try_into()?);
    let mut chat = Chat::new(offer.root.clone(), Stage::Ready, gateway)?;
    chat.maker = arrival.maker.clone();
    chat.leaf = Some(arrival.leaf.clone());
    let maker = super::group::join_from_welcome(
        conn,
        &mut chat,
        payload,
        Some(&expected),
        &active,
        (&arrival.leaf, &offer.root),
    )?
    .ok_or_else(invalid)?;
    if chat.group.as_deref() != Some(gid) {
        return Err(invalid());
    }
    let group = chat.group_state.clone().ok_or_else(invalid)?;
    let (write, manage) = super::group::tokens(&group, &offer.root);
    let log = offer.log.clone();
    chat.writable = write && log.write != Fixed([0; 32]);
    chat.log = Some(log);
    chat.manage = offer.manage.clone().filter(|_| manage);
    chat.label.clone_from(&offer.label);
    super::own_data::apply_offer(&mut chat, &offer);
    Ok((chat, maker))
}

/// The welcome record of an own add that merged at `seq`: the new leaf
/// starts its cursor and chain there. A broken chain gives a zero point,
/// as for a new person.
pub(super) fn welcome_record(
    chat: &Chat,
    seq: u64,
    welcome: &Blob,
) -> Vec<u8> {
    let chain =
        if chat.chain_broken { [0; 32] } else { chat.chain.hash.0 };
    let mut record = WELCOME_MAGIC.to_vec();
    record.extend_from_slice(&seq.to_be_bytes());
    record.extend_from_slice(&chain);
    record.extend_from_slice(welcome.data());
    record
}

/// After the add of a device merged on the primary: a system line,
/// the end of the transfer, and the welcome to the device.
pub(super) fn added(
    conn: &Connection,
    state: &mut State,
    index: usize,
    pending: &PendingCommit,
    (seq, at): (u64, u64),
) -> Result<()> {
    let (Some(device), Some(welcome)) =
        (pending.device.clone(), &pending.welcome)
    else {
        return Ok(());
    };
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let change = DeviceChange {
        root: chat.own.clone(),
        added: true,
        own_proposal: false,
    };
    chat.note_devices(&[change], (seq, at), 0);
    let payload = welcome_record(chat, seq, welcome);
    // A rotation after the offer changed the tokens; these are current.
    let holds = chat
        .group_state
        .as_ref()
        .is_none_or(|group| group.holds_manage(&chat.own));
    let access = chat.log.as_ref().map(|log| WelcomeAccess {
        write: log.write.clone(),
        manage: chat.manage.clone().filter(|_| holds),
    });
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    if let Some(transfer) = own
        .transfer
        .iter_mut()
        .find(|t| t.gid == gid && t.device == device)
    {
        transfer.step = Step::Done;
        transfer.package = None;
    }
    for adopt in own.adopts.iter_mut() {
        if adopt.gid == gid && adopt.step == AdoptStep::Committing {
            adopt.step = AdoptStep::Welcomed;
            adopt.package = None;
        }
    }
    // a device that a removal took from the list gets no welcome
    let listed = own
        .devices
        .as_ref()
        .is_some_and(|list| list.leaves().contains(&device));
    if !listed {
        return Ok(());
    }
    let app = SelfApp::Welcome {
        version: EVENT_VERSION,
        to: device,
        gid: Blob::new(gid)?,
        payload: Blob::new(payload)?,
        access,
        caps: chat
            .caps
            .iter()
            .map(|(member, names)| (member.clone(), names.clone()))
            .collect(),
    };
    // A welcome whose tree goes apart waits for the upload.
    let (chat_id, gateway) = (chat.id.clone(), chat.gateway);
    if let Some(app) = super::tree_object::hold_own_welcome(
        conn,
        &chat_id,
        gateway,
        pending.commit.data(),
        app,
    )? {
        if let Some(own) = state.own.as_mut() {
            own.outbox.push(app);
        }
    }
    Ok(())
}

/// The chats that new devices did not join yet, on the primary.
pub(super) fn views(state: &State) -> Vec<TransferView> {
    let Some(own) = &state.own else { return Vec::new() };
    own.transfer
        .iter()
        .filter(|t| t.step != Step::Done)
        .filter_map(|t| {
            let index = chat_of(state, &t.gid)?;
            let chat = &state.chats[index];
            let state = match t.step {
                // also before the next `advance` stores the reason
                Step::Waiting(_)
                    if super::comeback::unproved(state, index) =>
                {
                    TransferState::Unproved
                }
                Step::Waiting(WaitReason::Unproved) => TransferState::Soon,
                Step::Waiting(WaitReason::OldPeer) => {
                    TransferState::OldPeer(waited_for(chat, &t.late))
                }
                Step::Waiting(WaitReason::Reader) => {
                    TransferState::ReadOnly
                }
                _ => TransferState::Soon,
            };
            let progress = match t.step {
                Step::Offered => TransferProgress::Offered,
                Step::Linked => TransferProgress::Linked,
                Step::Committing => TransferProgress::Committing,
                Step::Waiting(_) | Step::Done => TransferProgress::Waiting,
            };
            Some(TransferView {
                chat: chat.id.clone(),
                device: t.device.clone(),
                progress,
                state,
            })
        })
        .collect()
}

/// The returns of own devices that the list still has, with the names
/// of the device and of the chat. A removed device shows none.
pub(super) fn return_views(state: &State) -> Vec<ReturnView> {
    let Some(own) = &state.own else { return Vec::new() };
    let Some(list) = &own.devices else { return Vec::new() };
    own.returned
        .iter()
        .filter_map(|r| {
            let entry =
                list.devices.iter().find(|d| d.leaf == r.device)?;
            let chat = &state.chats[chat_of(state, &r.gid)?];
            Some(ReturnView {
                device: entry.name.clone(),
                chat: shown_label(chat),
                at: r.at,
            })
        })
        .collect()
}

/// What a new device needs to use one chat.
pub(super) fn chat_offer(
    conn: &Connection,
    state: &State,
    chat: &Chat,
) -> Result<ChatOffer> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let own_name_revision =
        chat_crypto::own_name_revision(conn, &gid, &chat.own)?;
    let gateway = if state.self_group_gateway()?.id == chat.gateway {
        None
    } else {
        Some(state.gateway(chat.gateway)?.connection.clone())
    };
    Ok(ChatOffer {
        gid: Blob::new(gid)?,
        kind: chat.kind,
        log: chat.log.clone().ok_or_else(invalid)?,
        manage: chat.manage.clone(),
        root: chat.own.clone(),
        peer: chat.peer.clone(),
        creator: chat.creator.clone(),
        label: chat.label.clone(),
        own_name: super::names::own_name(chat, &chat.own)
            .map(str::to_owned),
        own_name_revision,
        gateway,
        aliases: chat.aliases.clone(),
        verified: chat.verified.clone(),
        checked: chat.checked.clone(),
        read_seq: chat.read_seq,
    })
}

/// The offer of one chat for a new device.
fn offer_of(
    conn: &Connection,
    state: &State,
    chat: &Chat,
    to: &MemberId,
) -> Result<SelfApp> {
    Ok(SelfApp::Offer {
        version: EVENT_VERSION,
        to: to.clone(),
        chat: Box::new(chat_offer(conn, state, chat)?),
    })
}

/// Commits the add of one device, as the pending commit of the chat.
/// False when the package does not fit the chat.
pub(super) fn commit_add(
    conn: &Connection,
    chat: &mut Chat,
    device: &MemberId,
    package: &Blob,
) -> Result<bool> {
    if chat.kind == GroupKind::Group {
        return commit_group_add(conn, chat, device, package);
    }
    let (Some(gid), Some(peer)) = (chat.group.clone(), chat.peer.clone())
    else {
        return Ok(false);
    };
    let Ok(package) = valid_package(package.data()) else {
        return Ok(false);
    };
    let signer = load_signer(conn, chat.own_leaf())?;
    let made = chat_crypto::change_devices(
        conn,
        &gid,
        &signer,
        &chat.own.0,
        &peer.0,
        &[package],
        &[],
    );
    let (commit, welcome) = match made {
        Ok((commit, Some(welcome))) => (commit, welcome),
        Ok((_, None)) => {
            chat_crypto::clear_pending(conn, &gid)?;
            return Ok(false);
        }
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(_) => return Ok(false),
    };
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: None,
        welcome: Some(Blob::new(welcome)?),
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: Some(device.clone()),
        rekey: None,
        returned: None,
        title: None,
    });
    Ok(true)
}

/// Commits the add of one device to a group by the group rules. The
/// access records go to each leaf of the own root.
fn commit_group_add(
    conn: &Connection,
    chat: &mut Chat,
    device: &MemberId,
    package: &Blob,
) -> Result<bool> {
    let Ok(package) = valid_package(package.data()) else {
        return Ok(false);
    };
    let plan = Plan {
        adds: vec![package],
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: None,
    };
    let made = super::group::start_commit(
        conn,
        chat,
        plan,
        Vec::new(),
        Vec::new(),
        false,
    );
    match made {
        Ok(()) => {}
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(error) => {
            // A full group shows why the device is not in it.
            if matches!(
                error.downcast_ref::<super::group::GroupProblem>(),
                Some(super::group::GroupProblem::Full)
            ) {
                chat.problem = Some(super::Problem::GroupFull);
            }
            return Ok(false);
        }
    }
    let pending = chat.pending_commit.as_mut().ok_or_else(invalid)?;
    pending.device = Some(device.clone());
    Ok(true)
}

/// Whether the link in a package has version 2 and the chat has no own
/// link of version 2 yet. The caps can change after the root signed the
/// link, so the add must ask for `return-v1` again.
fn needs_return_cap(chat: &Chat, package: Option<&Blob>) -> bool {
    let (Some(gid), Some(package)) = (&chat.group, package) else {
        return false;
    };
    chat.link_number == 0
        && valid_package(package.data()).is_ok_and(|package| {
            link_of(package.leaf_node(), gid)
                .is_ok_and(|link| link.number > 0)
        })
}

/// Whether each client of the chat reads the add of a device.
fn add_ready(
    conn: &Connection,
    chat: &Chat,
    package: Option<&Blob>,
) -> Result<bool> {
    Ok(devices_ready(conn, chat)?
        && (!needs_return_cap(chat, package)
            || chat_has(conn, chat, RETURN_V1)?))
}

/// The persons that the add of a device waits for.
fn late_for(
    conn: &Connection,
    chat: &Chat,
    package: Option<&Blob>,
) -> Result<Vec<MemberId>> {
    let mut late = unready_members(conn, chat)?;
    if needs_return_cap(chat, package) {
        late.extend(unready_for(conn, chat, RETURN_V1)?);
        late.sort();
        late.dedup();
    }
    Ok(late)
}

/// Whether the chat goes to no own device now: its group has no proof,
/// or this device has no leaf that could add one.
fn is_held(state: &State, index: usize) -> bool {
    state.chats[index].lost || super::comeback::unproved(state, index)
}

/// Whether a transfer waits for a proof that came: the next pass goes
/// on with it, and no news in a log starts that pass.
pub(super) fn proof_came(state: &State) -> bool {
    let Some(own) = &state.own else { return false };
    own.transfer.iter().any(|t| {
        t.step == Step::Waiting(WaitReason::Unproved)
            && chat_of(state, &t.gid)
                .is_some_and(|index| !is_held(state, index))
    })
}

/// Moves each transfer of the primary one step, if it can go on now.
/// A chat that is lost or not proved goes to no device.
/// At most one add commit waits at a time, and each add starts a
/// pause for the others.
fn advance(
    conn: &Connection,
    state: &mut State,
    min_pause: u64,
    max_pause: Duration,
) -> Result<()> {
    let Some(own) = state.own.clone() else { return Ok(()) };
    if own.devices.as_ref().is_none_or(|d| d.primary != own.leaf) {
        return Ok(());
    }
    let now = now()?;
    let mut transfers = own.transfer;
    // A deleted or closed chat ends its transfers, and so does a
    // removed device.
    let listed = own.devices.as_ref().map(|d| d.leaves());
    transfers.retain(|t| {
        listed.as_ref().is_some_and(|l| l.contains(&t.device))
            && chat_of(state, &t.gid).is_some_and(|i| {
                !matches!(state.chats[i].stage, Stage::Closed)
            })
    });
    let mut outbox = Vec::new();
    let mut busy = transfers.iter().any(|t| t.step == Step::Committing);
    let mut paused = None;
    for transfer in &mut transfers {
        let index = chat_of(state, &transfer.gid).ok_or_else(invalid)?;
        let chat = &state.chats[index];
        let package = transfer.package.as_ref();
        match transfer.step {
            // the package is on its way, and `packaged` takes it only in
            // this step; a second offer would find the arrival there
            Step::Linked if package.is_none() => {}
            // a `Linked` one would be polled for as long as nobody answers
            Step::Waiting(_) | Step::Linked if is_held(state, index) => {
                transfer.step = Step::Waiting(WaitReason::Unproved);
            }
            Step::Waiting(_) if reads_only(chat) => {
                transfer.step = Step::Waiting(WaitReason::Reader);
            }
            Step::Waiting(WaitReason::Reader | WaitReason::Unproved)
                if !add_ready(conn, chat, package)? =>
            {
                transfer.step = Step::Waiting(WaitReason::OldPeer);
                transfer.late = late_for(conn, chat, package)?;
            }
            Step::Waiting(_) if add_ready(conn, chat, package)? => {
                if transfer.package.is_some() {
                    transfer.step = Step::Linked;
                } else {
                    transfer.step = Step::Offered;
                    outbox.push(offer_of(
                        conn,
                        state,
                        chat,
                        &transfer.device,
                    )?);
                }
            }
            Step::Waiting(WaitReason::OldPeer) => {
                transfer.late = late_for(conn, chat, package)?;
            }
            // Another commit took the epoch, so the add goes again.
            Step::Committing
                if chat
                    .pending_commit
                    .as_ref()
                    .and_then(|pending| pending.device.as_ref())
                    != Some(&transfer.device) =>
            {
                transfer.step = Step::Linked;
            }
            Step::Linked
                if !busy
                    && transfer.not_before <= now
                    && chat.pending_commit.is_none()
                    && chat.candidate.is_none()
                    && chat.rotation.is_none()
                    && !chat.departing
                    && chat.ready() =>
            {
                let Some(package) = transfer.package.clone() else {
                    continue;
                };
                if reads_only(chat) {
                    transfer.step = Step::Waiting(WaitReason::Reader);
                } else if !add_ready(conn, chat, Some(&package))? {
                    transfer.step = Step::Waiting(WaitReason::OldPeer);
                    transfer.late = late_for(conn, chat, Some(&package))?;
                } else if commit_add(
                    conn,
                    &mut state.chats[index],
                    &transfer.device,
                    &package,
                )? {
                    transfer.step = Step::Committing;
                    busy = true;
                    paused = Some(now + pause(min_pause, max_pause)?);
                } else {
                    // This device cannot join this chat.
                    transfer.step = Step::Done;
                    transfer.package = None;
                }
            }
            _ => {}
        }
    }
    if let Some(next) = paused {
        for transfer in &mut transfers {
            if matches!(
                transfer.step,
                Step::Offered | Step::Linked | Step::Waiting(_)
            ) {
                transfer.not_before = transfer.not_before.max(next);
            }
        }
    }
    let own = state.own.as_mut().ok_or_else(invalid)?;
    own.transfer = transfers;
    own.outbox.extend(outbox);
    Ok(())
}

/// The result of a seal of the next self group event.
enum Sealed {
    /// A self group commit waits, so the event waits too.
    Wait,
    /// The event cannot be sealed; it is dropped.
    Bad,
    Ready(Vec<u8>),
}

impl Client {
    /// The transfer part of sync on the primary.
    pub(super) fn advance_transfers(&mut self) -> Result<()> {
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(()) };
        let others = other_devices(own);
        let open = own.transfer.iter().any(|t| t.step != Step::Done);
        if !open && others.is_empty() {
            return Ok(());
        }
        let (min, max) = (self.link_pause_min, self.link_pause);
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            start(&mut state, &others);
            advance(conn, &mut state, min, max)?;
            state.save(conn)
        })
    }

    /// Sends the waiting self group events in order. A network failure,
    /// a refused write token, or a final refusal of an own tokens record
    /// stops the flush and leaves the rest for the next call.
    pub(super) fn flush_self(&mut self) -> Result<()> {
        #[cfg(feature = "test-hooks")]
        if self.self_offline {
            return Err(anyhow!("the self log cannot be reached"));
        }
        loop {
            let state = self.state()?;
            let Some(own) = state.own.clone() else { return Ok(()) };
            let (Some(gid), Some(log), Some(next)) =
                (own.gid, own.log, own.outbox.first().cloned())
            else {
                return Ok(());
            };
            let sealed = self.vault.transaction(|conn| {
                if chat_crypto::pending_commit(conn, &gid)? {
                    return Ok(Sealed::Wait);
                }
                let signer = load_signer(conn, &own.leaf)?;
                let plaintext = Zeroizing::new(serde_json::to_vec(&next)?);
                let sealed =
                    self_group::seal_self(conn, &gid, &signer, &plaintext);
                match sealed {
                    Ok(bytes) => Ok(Sealed::Ready(bytes)),
                    Err(error) if error.is::<rusqlite::Error>() => {
                        Err(error)
                    }
                    Err(_) => Ok(Sealed::Bad),
                }
            })?;
            let record = match sealed {
                Sealed::Wait => return Ok(()),
                Sealed::Bad => {
                    self.drop_self_event(None)?;
                    continue;
                }
                // An event too large for a record would stop each event
                // after it, so it goes.
                Sealed::Ready(bytes) => match Blob::new(bytes) {
                    Ok(record) => record,
                    Err(_) => {
                        self.drop_self_event(None)?;
                        continue;
                    }
                },
            };
            let gateway = state.self_group_gateway()?.id;
            let mailbox = self.mailboxes.get(&state, gateway)?;
            let append = Operation::Append {
                log: log.log,
                write: log.write,
                record,
                record_hash: None,
            };
            #[cfg(feature = "test-hooks")]
            let appended = match self
                .refuse_self_append
                .take()
                .or(self.refuse_self_appends)
            {
                Some(code) => Err(ServiceError(code).into()),
                None => mailbox.request(append),
            };
            #[cfg(not(feature = "test-hooks"))]
            let appended = mailbox.request(append);
            match appended {
                Ok(Reply::Appended { seq }) => {
                    #[cfg(feature = "test-hooks")]
                    if self.lose_tokens_reply
                        && matches!(next, SelfApp::Tokens { .. })
                    {
                        self.lose_tokens_reply = false;
                        self.self_offline = true;
                        return Err(anyhow!("the reply is lost"));
                    }
                    self.drop_self_event(Some(seq))?;
                }
                Ok(_) => {
                    return Err(anyhow!("unexpected service response"))
                }
                Err(error) => {
                    // Only a final refusal drops the event, and never an
                    // own tokens record.
                    let code = error
                        .downcast_ref::<ServiceError>()
                        .map(|ServiceError(code)| code);
                    // another device rotated the tokens: the event waits
                    // for the new ones, which come with the self log
                    if code == Some(&Code::Unauthorized) {
                        if self.take_skipped_tokens()? {
                            continue;
                        }
                        return self.self_refused();
                    }
                    let retry = code.is_none_or(|code| {
                        matches!(code, Code::Unavailable | Code::Quota)
                    });
                    if retry {
                        return Err(error);
                    }
                    // without the own tokens record, the other devices
                    // lose the self log: it stays first and is sealed
                    // again at the next pass
                    if matches!(next, SelfApp::Tokens { .. }) {
                        return self.self_refused();
                    }
                    self.drop_self_event(None)?;
                }
            }
        }
    }

    /// Counts a flush that ends with the self outbox closed: the
    /// first event waits for a log that refuses this device. Only one
    /// flush after each read of the self log counts.
    fn self_refused(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.self_read) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.self_refusals =
                    (own.self_refusals + 1).min(SELF_CLOSED_AFTER);
            }
            state.save(conn)
        })
    }

    /// After a refused own `tokens` record, takes the kept tokens of
    /// another device; true when it took them.
    fn take_skipped_tokens(&mut self) -> Result<bool> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if !took_skipped_tokens(&mut state) {
                return Ok(false);
            }
            state.save(conn)?;
            Ok(true)
        })
    }

    /// Removes the first waiting event: appended at `seq`, or dropped
    /// for good (`None`).
    fn drop_self_event(&mut self, seq: Option<u64>) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            sent_self_event(&mut state, seq)?;
            state.save(conn)
        })
    }
}

/// Removes the first waiting self event from the state: appended at
/// `seq`, or dropped for good (`None`).
fn sent_self_event(state: &mut State, seq: Option<u64>) -> Result<()> {
    let Some(own) = state.own.as_mut() else {
        return Ok(());
    };
    if own.outbox.is_empty() {
        return Ok(());
    }
    // a good append shows that the self log is open
    if seq.is_some() {
        own.self_refusals = 0;
    }
    match own.outbox.remove(0) {
        SelfApp::Data { data, .. } => match seq {
            Some(seq) => super::own_data::sent(state, &data, seq),
            None => super::own_data::dropped(state, &data),
        },
        SelfApp::Note { id, .. } if seq.is_some() => {
            super::saved::note_sent(state, &id);
        }
        // the other devices can read the tokens of this device now; a
        // dropped record keeps them on this device only
        SelfApp::Tokens { .. } => {
            if let Some(seq) = seq {
                own.tokens_unsent = false;
                own.tokens_seq = seq;
                // a skipped record came before the own one
                own.skipped_tokens = None;
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(feature = "test-hooks")]
impl Client {
    /// Sends an offer and a welcome of each own chat to each other
    /// device, with no check of the primary, as a modified client
    /// would.
    pub fn forge_self_events(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_ref().ok_or_else(invalid)?;
            let devices = own.devices.as_ref().ok_or_else(invalid)?;
            let mut forged = Vec::new();
            for device in devices.leaves() {
                if device == own.leaf {
                    continue;
                }
                for chat in state.chats.iter().filter(|c| transferable(c))
                {
                    forged.push(offer_of(conn, &state, chat, &device)?);
                    let mut payload = WELCOME_MAGIC.to_vec();
                    payload.extend_from_slice(&[0; 40]);
                    forged.push(SelfApp::Welcome {
                        version: EVENT_VERSION,
                        to: device.clone(),
                        gid: Blob::new(
                            chat.group.clone().ok_or_else(invalid)?,
                        )?,
                        payload: Blob::new(payload)?,
                        access: None,
                        caps: Vec::new(),
                    });
                }
            }
            let own = state.own.as_mut().ok_or_else(invalid)?;
            own.outbox.extend(forged);
            state.save(conn)
        })?;
        self.flush_self()
    }

    /// Sends a root event of each own chat, as a primary would not.
    pub fn forge_root_events(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let mut forged = Vec::new();
            for chat in state.chats.iter().filter(|c| transferable(c)) {
                forged.push(super::adopt::root_event(conn, &state, chat)?);
            }
            let own = state.own.as_mut().ok_or_else(invalid)?;
            own.outbox.extend(forged);
            state.save(conn)
        })?;
        self.flush_self()
    }

    /// The number of transfers of chats to other devices.
    pub fn transfer_count(&self) -> Result<usize> {
        Ok(self.state()?.own.clone().map_or(0, |own| own.transfer.len()))
    }

    /// The number of chats that this device brings to the primary.
    pub fn adopts(&self) -> Result<usize> {
        Ok(self.state()?.own.clone().map_or(0, |own| own.adopts.len()))
    }

    /// The number of offered chats that this device did not join yet.
    pub fn arrivals(&self) -> Result<usize> {
        Ok(self.state()?.own.clone().map_or(0, |own| own.arrivals.len()))
    }
}

/// Keeps the leaves that the own device `from` named, in place of the
/// ones it named before.
fn told_leaves(
    state: &mut State,
    from: &MemberId,
    leaves: Vec<(Blob, MemberId)>,
) {
    let Some(own) = state.own.as_mut() else { return };
    own.bindings.retain(|binding| binding.device != *from);
    own.bindings.extend(leaves.into_iter().map(|(gid, leaf)| Binding {
        device: from.clone(),
        gid: gid.data().to_vec(),
        leaf,
    }));
}

/// Takes the write and manage tokens of the self log from another own
/// device. A `Tokens` record that waits in the outbox is stale now: it
/// must not send older tokens over these.
pub(super) fn took_tokens(state: &mut State, write: Token, manage: Token) {
    let Some(own) = state.own.as_mut() else { return };
    if let Some(log) = own.log.as_mut() {
        log.write = write;
    }
    own.manage = Some(manage);
    own.outbox.retain(|app| !matches!(app, SelfApp::Tokens { .. }));
    // the refusals were for the old tokens
    own.self_refusals = 0;
}

/// Keeps a `tokens` record of another device that came while the own
/// tokens were not sent: the newest one by seq.
fn skipped_tokens(
    state: &mut State,
    seq: u64,
    write: Token,
    manage: Token,
) {
    let Some(own) = state.own.as_mut() else { return };
    if own.skipped_tokens.as_ref().is_none_or(|(kept, ..)| *kept < seq) {
        own.skipped_tokens = Some((seq, write, manage));
    }
}

/// The service refused the own waiting `tokens` record: the record
/// went in before, but its reply was lost, and another device rotated
/// the tokens after it. Takes the newest tokens record of another
/// device that was kept. False when no record is kept: the event then
/// waits for the tokens.
fn took_skipped_tokens(state: &mut State) -> bool {
    let Some(own) = state.own.as_mut() else { return false };
    if !own.tokens_unsent
        || !matches!(own.outbox.first(), Some(SelfApp::Tokens { .. }))
    {
        return false;
    }
    let Some((seq, write, manage)) = own.skipped_tokens.take() else {
        return false;
    };
    own.tokens_unsent = false;
    own.tokens_seq = seq;
    took_tokens(state, write, manage);
    true
}

/// Tells the other own devices the leaf of this device in each chat,
/// when the list changed since the last time.
pub(super) fn tell_leaves(state: &mut State) -> Result<()> {
    let mut list: Vec<(Vec<u8>, MemberId)> = state
        .chats
        .iter()
        .filter_map(|chat| {
            let gid = chat.group.clone()?;
            Some((gid, chat.own_leaf().clone()))
        })
        .collect();
    list.sort();
    let Some(own) = state.own.as_mut() else { return Ok(()) };
    if own.gid.is_none() || own.leaves_sent == list {
        return Ok(());
    }
    let leaves = list
        .iter()
        .map(|(gid, leaf)| Ok((Blob::new(gid.clone())?, leaf.clone())))
        .collect::<Result<Vec<_>>>()?;
    own.outbox.push(SelfApp::Leaves { version: EVENT_VERSION, leaves });
    own.leaves_sent = list;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use im_wire::Fixed;

    fn id(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    fn offer(to: MemberId) -> SelfApp {
        SelfApp::Link {
            version: EVENT_VERSION,
            to,
            gid: Blob::new(vec![1; 32]).unwrap(),
            link: DeviceLink {
                root: id(9),
                signature: Blob::new(vec![2; 64]).unwrap(),
                numbered: None,
            },
        }
    }

    fn leaf(version: u16) -> SelfApp {
        SelfApp::Leaf {
            version,
            gid: Blob::new(vec![1; 32]).unwrap(),
            leaf: id(8),
        }
    }

    #[test]
    fn a_device_takes_primary_events_only_from_the_primary() {
        let (primary, own, other) = (id(1), id(2), id(3));
        assert!(accepts(&offer(own.clone()), &primary, &own, &primary));
        assert!(!accepts(&offer(own.clone()), &other, &own, &primary));
        // An event for another device is skipped.
        assert!(!accepts(&offer(other.clone()), &primary, &own, &primary));
    }

    #[test]
    fn only_the_primary_takes_device_events() {
        let (primary, device) = (id(1), id(2));
        assert!(accepts(&leaf(1), &device, &primary, &primary));
        // each device keeps the leaf of another device
        let other = id(3);
        assert!(accepts(&leaf(1), &device, &other, &primary));
        assert!(!accepts(&leaf(1), &device, &device, &primary));
        assert!(!accepts(&leaf(1), &primary, &primary, &primary));
        assert!(!accepts(&leaf(2), &device, &primary, &primary));
    }

    fn gid() -> Blob {
        Blob::new(vec![1; 32]).unwrap()
    }

    fn root_event() -> SelfApp {
        SelfApp::Root {
            version: EVENT_VERSION,
            chat: Box::new(ChatOffer {
                gid: gid(),
                kind: GroupKind::Direct,
                log: LogRef {
                    log: Fixed([1; 32]),
                    read: Fixed([2; 32]),
                    write: Fixed([3; 32]),
                },
                manage: None,
                root: id(9),
                peer: None,
                creator: None,
                label: None,
                own_name: None,
                own_name_revision: None,
                gateway: None,
                aliases: Vec::new(),
                verified: None,
                checked: Vec::new(),
                read_seq: 0,
            }),
            secret: Secret::new(Zeroizing::new(vec![7; 32])),
        }
    }

    fn adopt(to: MemberId) -> SelfApp {
        SelfApp::Adopt {
            version: EVENT_VERSION,
            to,
            gid: gid(),
            package: Blob::new(vec![3; 8]).unwrap(),
        }
    }

    fn rooted(to: MemberId) -> SelfApp {
        SelfApp::Rooted { version: EVENT_VERSION, to, gid: gid() }
    }

    fn data() -> SelfApp {
        let mut data = super::super::own_data::ChatData::new(gid());
        data.label = Some(None);
        data.read = Some(4);
        SelfApp::Data { version: EVENT_VERSION, data }
    }

    fn left() -> SelfApp {
        SelfApp::Left { version: EVENT_VERSION, gid: gid() }
    }

    #[test]
    fn only_the_primary_takes_a_root() {
        let (primary, device) = (id(1), id(2));
        let root = root_event();
        assert!(accepts(&root, &device, &primary, &primary));
        assert!(!accepts(&root, &primary, &primary, &primary));
        assert!(!accepts(&root, &device, &device, &primary));
    }

    #[test]
    fn only_the_maker_takes_an_adopt_and_a_confirm() {
        let (primary, own, other) = (id(1), id(2), id(3));
        for app in [adopt(own.clone()), rooted(own.clone())] {
            assert!(accepts(&app, &primary, &own, &primary));
            assert!(!accepts(&app, &other, &own, &primary));
            assert!(!accepts(&app, &primary, &primary, &primary));
        }
        for app in [adopt(other.clone()), rooted(other.clone())] {
            assert!(!accepts(&app, &primary, &own, &primary));
        }
    }

    #[test]
    fn a_left_from_the_own_leaf_is_skipped() {
        let (primary, own, other) = (id(1), id(2), id(3));
        assert!(accepts(&left(), &other, &own, &primary));
        assert!(accepts(&left(), &primary, &own, &primary));
        assert!(!accepts(&left(), &own, &own, &primary));
    }

    #[test]
    fn the_new_events_round_trip() {
        let events = [
            (root_event(), "root"),
            (adopt(id(2)), "adopt"),
            (rooted(id(2)), "rooted"),
            (left(), "left"),
            (data(), "data"),
        ];
        for (app, kind) in events {
            let bytes = serde_json::to_vec(&app).unwrap();
            let value: serde_json::Value =
                serde_json::from_slice(&bytes).unwrap();
            assert_eq!(value["kind"], kind);
            let back: SelfApp = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(serde_json::to_vec(&back).unwrap(), bytes);
        }
    }

    fn welcome_for(to: MemberId) -> SelfApp {
        SelfApp::Welcome {
            version: EVENT_VERSION,
            to,
            gid: gid(),
            payload: Blob::new(vec![4; 8]).unwrap(),
            access: None,
            caps: Vec::new(),
        }
    }

    #[test]
    fn the_primary_takes_a_welcome_from_a_maker_only() {
        let (primary, own, other) = (id(1), id(2), id(3));
        let to_primary = welcome_for(primary.clone());
        assert!(accepts(&to_primary, &other, &primary, &primary));
        assert!(!accepts(&to_primary, &primary, &primary, &primary));
        let to_own = welcome_for(own.clone());
        assert!(accepts(&to_own, &primary, &own, &primary));
        // A device takes no welcome from another device.
        assert!(!accepts(&to_own, &other, &own, &primary));
        assert!(!accepts(&welcome_for(other), &primary, &own, &primary));
    }

    #[test]
    fn a_device_takes_tokens_only_from_another_device() {
        let (primary, own, other) = (id(1), id(2), id(3));
        let tokens = SelfApp::Tokens {
            version: EVENT_VERSION,
            write: Fixed([5; 32]),
            manage: Fixed([6; 32]),
        };
        assert!(accepts(&tokens, &primary, &own, &primary));
        // a device that removed another sends them too
        assert!(accepts(&tokens, &other, &own, &primary));
        assert!(!accepts(&tokens, &own, &own, &primary));
        assert!(!accepts(&tokens, &primary, &primary, &primary));
    }

    /// The state of device 2, which removed a device and rotated: its
    /// tokens record waits, and no commit is pending.
    fn remover_state() -> State {
        use crate::group::{DeviceEntry, SelfState};
        let mut state = primary_state(&id(2));
        let own = state.own.as_mut().unwrap();
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        own.devices = Some(SelfState {
            devices: vec![entry(1), entry(2)],
            primary: id(1),
        });
        own.log = Some(LogRef {
            log: Fixed([3; 32]),
            read: Fixed([4; 32]),
            write: Fixed([7; 32]),
        });
        own.manage = Some(Fixed([8; 32]));
        // the rotation of this device: its record waits, and the
        // commit append was refused, so no commit is pending
        own.tokens_unsent = true;
        own.outbox.push(SelfApp::Tokens {
            version: EVENT_VERSION,
            write: Fixed([7; 32]),
            manage: Fixed([8; 32]),
        });
        state
    }

    fn tokens_record(byte: u8) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&SelfApp::Tokens {
            version: EVENT_VERSION,
            write: Fixed([byte; 32]),
            manage: Fixed([byte + 1; 32]),
        })?)
    }

    #[test]
    fn a_remover_keeps_its_unsent_tokens() -> Result<()> {
        let (_dir, mut vault) = vault();
        let mut state = remover_state();
        let old = tokens_record(5)?;
        vault.transaction(|conn| {
            receive(conn, &mut state, &old, &id(1), 9)
        })?;
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.manage, Some(Fixed([8; 32])));
        assert_eq!(own.log.as_ref().unwrap().write, Fixed([7; 32]));
        assert_eq!(own.outbox.len(), 1);
        // another record keeps the mark; the appended tokens clear it
        state.own.as_mut().unwrap().outbox.insert(0, leaf(EVENT_VERSION));
        sent_self_event(&mut state, None)?;
        assert!(state.own.as_ref().unwrap().tokens_unsent);
        sent_self_event(&mut state, Some(10))?;
        assert!(!state.own.as_ref().unwrap().tokens_unsent);
        // a record before the own one is older, also when it is read
        // after the own append
        vault.transaction(|conn| {
            receive(conn, &mut state, &old, &id(1), 9)
        })?;
        assert_eq!(
            state.own.as_ref().unwrap().manage,
            Some(Fixed([8; 32]))
        );
        vault.transaction(|conn| {
            receive(conn, &mut state, &old, &id(1), 11)
        })?;
        assert_eq!(
            state.own.as_ref().unwrap().manage,
            Some(Fixed([6; 32]))
        );
        Ok(())
    }

    #[test]
    fn a_remover_with_a_lost_reply_takes_the_kept_tokens() -> Result<()> {
        let (_dir, mut vault) = vault();
        let mut state = remover_state();
        // no record is kept: the refused own record waits
        assert!(!took_skipped_tokens(&mut state));
        assert_eq!(state.own.as_ref().unwrap().outbox.len(), 1);
        // the newest skipped record is kept
        for (byte, seq) in [(20, 12), (30, 13), (40, 11)] {
            let record = tokens_record(byte)?;
            vault.transaction(|conn| {
                receive(conn, &mut state, &record, &id(1), seq)
            })?;
        }
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.manage, Some(Fixed([8; 32])));
        assert_eq!(own.skipped_tokens.as_ref().unwrap().0, 13);
        // the refusal of the own record takes the kept tokens
        assert!(took_skipped_tokens(&mut state));
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.manage, Some(Fixed([31; 32])));
        assert_eq!(own.log.as_ref().unwrap().write, Fixed([30; 32]));
        assert!(own.outbox.is_empty());
        assert!(!own.tokens_unsent);
        assert_eq!(own.tokens_seq, 13);
        assert_eq!(own.skipped_tokens, None);
        // an appended own record clears the kept one: it was older
        let mut state = remover_state();
        let record = tokens_record(20)?;
        vault.transaction(|conn| {
            receive(conn, &mut state, &record, &id(1), 12)
        })?;
        sent_self_event(&mut state, Some(14))?;
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.skipped_tokens, None);
        assert_eq!(own.manage, Some(Fixed([8; 32])));
        Ok(())
    }

    #[test]
    fn new_tokens_and_a_good_append_clear_the_refusals() -> Result<()> {
        let mut state = remover_state();
        state.own.as_mut().unwrap().self_refusals = 2;
        took_tokens(&mut state, Fixed([1; 32]), Fixed([2; 32]));
        assert_eq!(state.own.as_ref().unwrap().self_refusals, 0);
        let own = state.own.as_mut().unwrap();
        own.self_refusals = 2;
        own.outbox.push(leaf(EVENT_VERSION));
        sent_self_event(&mut state, Some(3))?;
        assert_eq!(state.own.as_ref().unwrap().self_refusals, 0);
        Ok(())
    }

    #[test]
    fn a_newer_tokens_record_drops_a_waiting_one() {
        let me = id(1);
        let mut state = primary_state(&me);
        let own = state.own.as_mut().unwrap();
        own.log = Some(LogRef {
            log: Fixed([3; 32]),
            read: Fixed([4; 32]),
            write: Fixed([5; 32]),
        });
        own.outbox.push(SelfApp::Tokens {
            version: EVENT_VERSION,
            write: Fixed([5; 32]),
            manage: Fixed([6; 32]),
        });
        own.outbox.push(leaf(EVENT_VERSION));
        took_tokens(&mut state, Fixed([7; 32]), Fixed([8; 32]));
        let own = state.own.as_ref().unwrap();
        assert!(!own
            .outbox
            .iter()
            .any(|app| matches!(app, SelfApp::Tokens { .. })));
        assert_eq!(own.outbox.len(), 1);
        assert_eq!(own.manage, Some(Fixed([8; 32])));
        let log = own.log.as_ref().unwrap();
        assert_eq!(log.write, Fixed([7; 32]));
        assert_eq!(log.read, Fixed([4; 32]));
    }

    pub(in crate::client) fn primary_state(primary: &MemberId) -> State {
        let own = OwnDevices {
            gid: Some(vec![1; 16]),
            leaf: primary.clone(),
            gateway: 0,
            log: None,
            manage: None,
            paid: false,
            cursor: 0,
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
        State {
            gateways: vec![crate::client::gateway::Gateway::new(
                0,
                crate::client::ConnectionInfo {
                    endpoint: "127.0.0.1:1".to_owned(),
                    pin: Fixed([0; 32]),
                },
            )],
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: Some(own),
        }
    }

    /// A state of a primary and the root event of a direct chat. With
    /// `mismatch`, the secret is the key of another signer.
    fn root_case(
        vault: &mut crate::vault::Vault,
        mismatch: bool,
    ) -> Result<(State, ChatOffer, Secret)> {
        vault.transaction(|conn| {
            let (root, _, root_id) = new_identity(conn)?;
            let (other, _, _) = new_identity(conn)?;
            let signer = if mismatch { &other } else { &root };
            let secret = Secret::new(chat_crypto::raw_private(signer)?);
            let offer = ChatOffer {
                gid: gid(),
                kind: GroupKind::Direct,
                log: LogRef {
                    log: Fixed([1; 32]),
                    read: Fixed([2; 32]),
                    write: Fixed([3; 32]),
                },
                manage: None,
                root: root_id,
                peer: Some(id(6)),
                creator: None,
                label: None,
                own_name: None,
                own_name_revision: None,
                gateway: None,
                aliases: Vec::new(),
                verified: None,
                checked: Vec::new(),
                read_seq: 0,
            };
            Ok((primary_state(&id(1)), offer, secret))
        })
    }

    fn vault() -> (tempfile::TempDir, crate::vault::Vault) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        let vault =
            crate::vault::Vault::create(&path, b"test password").unwrap();
        (dir, vault)
    }

    #[test]
    fn a_root_for_the_chat_gives_an_adopt() -> Result<()> {
        let (_dir, mut vault) = vault();
        let (mut state, offer, secret) = root_case(&mut vault, false)?;
        let maker = id(2);
        vault.transaction(|conn| {
            rooted_offer(conn, &mut state, &maker, offer, secret)
        })?;
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.arrivals.len(), 1);
        assert_eq!(own.arrivals[0].maker.as_ref(), Some(&maker));
        assert!(matches!(own.outbox[..], [SelfApp::Adopt { .. }]));
        Ok(())
    }

    #[test]
    fn a_root_of_another_key_is_refused() -> Result<()> {
        let (_dir, mut vault) = vault();
        let (mut state, offer, secret) = root_case(&mut vault, true)?;
        let result = vault.transaction(|conn| {
            rooted_offer(conn, &mut state, &id(2), offer, secret)
        });
        assert!(result.is_err());
        let own = state.own.as_ref().unwrap();
        assert!(own.arrivals.is_empty() && own.outbox.is_empty());
        Ok(())
    }

    #[test]
    fn a_root_of_a_chat_that_the_primary_has_is_skipped() -> Result<()> {
        let (_dir, mut vault) = vault();
        let (mut state, offer, secret) = root_case(&mut vault, false)?;
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(offer.gid.data().to_vec());
        state.chats.push(chat);
        vault.transaction(|conn| {
            rooted_offer(conn, &mut state, &id(2), offer, secret)
        })?;
        let own = state.own.as_ref().unwrap();
        assert!(own.arrivals.is_empty() && own.outbox.is_empty());
        Ok(())
    }

    #[test]
    fn a_departing_or_removed_device_loses_no_chat() -> Result<()> {
        use crate::group::{DeviceEntry, SelfState};
        let mut state = primary_state(&id(1));
        state.chats.push(Chat::new(id(9), Stage::Ready, 0)?);
        // no self group
        assert!(!detects_loss(&state, 0));
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(1), entry(2)],
            primary: id(1),
        });
        assert!(detects_loss(&state, 0));
        state.chats[0].departing = true;
        assert!(!detects_loss(&state, 0));
        state.chats[0].departing = false;
        state.own.as_mut().unwrap().leaf = id(3);
        assert!(!detects_loss(&state, 0));
        Ok(())
    }

    #[test]
    fn a_backup_key_of_another_device_is_ignored() {
        let [primary, own, other] = [1, 2, 3].map(id);
        let key = SelfApp::BackupKey {
            version: EVENT_VERSION,
            archive: Secret::new(Zeroizing::new(vec![5; 32])),
            id: Blob::new(vec![6; 8]).unwrap(),
        };
        assert!(accepts(&key, &primary, &own, &primary));
        assert!(!accepts(&key, &other, &own, &primary));
        assert!(!accepts(&key, &other, &primary, &primary));
        assert!(!accepts(&key, &primary, &primary, &primary));
        let copy = SelfApp::KeyCopy {
            version: EVENT_VERSION,
            copy: super::super::key_copy::SealedCopy {
                id: [6; 8],
                at: 1,
                sealed: gid(),
            },
        };
        assert!(accepts(&copy, &primary, &own, &primary));
        assert!(!accepts(&copy, &other, &own, &primary));
        assert!(!accepts(&copy, &other, &primary, &primary));
        let made = SelfApp::BackupMade {
            version: EVENT_VERSION,
            id: Blob::new(vec![6; 8]).unwrap(),
            at: 1,
        };
        assert!(accepts(&made, &other, &own, &primary));
        assert!(!accepts(&made, &own, &own, &primary));
    }

    #[test]
    fn only_the_primary_takes_a_lost_chat() {
        let (primary, device) = (id(1), id(2));
        let lost = SelfApp::Lost { version: EVENT_VERSION, gid: gid() };
        assert!(accepts(&lost, &device, &primary, &primary));
        assert!(!accepts(&lost, &primary, &primary, &primary));
        assert!(!accepts(&lost, &primary, &device, &primary));
    }

    #[test]
    fn a_lost_chat_tells_the_primary_one_time() -> Result<()> {
        let mut state = primary_state(&id(1));
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        chat.pending_commit = Some(PendingCommit {
            commit: Blob::new(vec![1; 16])?,
            seq: None,
            welcome: None,
            replies: Vec::new(),
            access: Vec::new(),
            close: Vec::new(),
            user: true,
            rotated: false,
            exclude: Vec::new(),
            leaving: None,
            device: None,
            rekey: None,
            returned: None,
            title: None,
        });
        state.chats.push(chat);
        lost(&mut state, 0)?;
        lost(&mut state, 0)?;
        let chat = &state.chats[0];
        assert!(chat.lost && chat.pending_commit.is_none());
        assert!(!transferable(chat));
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.outbox.len(), 1);
        assert!(matches!(
            &own.outbox[0],
            SelfApp::Lost { gid: lost, .. } if *lost == gid()
        ));
        Ok(())
    }

    #[test]
    fn a_queued_text_of_a_lost_chat_fails() -> Result<()> {
        let mut state = primary_state(&id(1));
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        chat.messages.push(History {
            id: "m".to_owned(),
            outgoing: true,
            text: "hi".to_owned(),
            timestamp: 0,
            delivery: super::super::Delivery::Queued,
            sender: None,
            seq: None,
            record_token: None,
            deleted: false,
            event: None,
        });
        let id = chat.id.clone();
        state.chats.push(chat);
        let item = |purpose| Outgoing {
            chat: id.clone(),
            payload: Blob::new(vec![1; 8]).unwrap(),
            purpose,
            to: None,
            record_hash: None,
            attempted: false,
            joiner: None,
        };
        state.outbox.push(item(Purpose::Text { message: "m".into() }));
        state
            .outbox
            .push(item(Purpose::Erase { seq: 4, token: Fixed([2; 32]) }));
        state.outbox.push(item(Purpose::Receipt));
        lost(&mut state, 0)?;
        let delivery = state.chats[0].messages[0].delivery;
        assert_eq!(delivery, super::super::Delivery::Failed);
        // a deletion is not sealed to an epoch: it waits
        assert_eq!(state.outbox.len(), 1);
        assert!(matches!(state.outbox[0].purpose, Purpose::Erase { .. }));
        Ok(())
    }

    fn erase_of(chat: &Chat) -> Outgoing {
        Outgoing {
            chat: chat.id.clone(),
            payload: Blob::new(vec![1; 8]).unwrap(),
            purpose: Purpose::Erase { seq: 4, token: Fixed([2; 32]) },
            to: None,
            record_hash: None,
            attempted: false,
            joiner: None,
        }
    }

    #[test]
    fn a_chat_lost_for_good_drops_its_erases() -> Result<()> {
        use crate::group::{DeviceEntry, SelfState};
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        let mut state = primary_state(&id(1));
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(1), entry(2)],
            primary: id(1),
        });
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        state.outbox.push(erase_of(&chat));
        state.chats.push(chat.clone());
        lost(&mut state, 0)?;
        // no return comes to the primary
        assert!(state.outbox.is_empty());
        // another device waits for a return: the erase stays
        state.own.as_mut().unwrap().leaf = id(2);
        state.chats[0] = chat.clone();
        state.outbox.push(erase_of(&chat));
        lost(&mut state, 0)?;
        assert_eq!(state.outbox.len(), 1);
        Ok(())
    }

    #[test]
    fn a_removed_device_gets_no_welcome() -> Result<()> {
        use crate::group::{DeviceEntry, SelfState};
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        let mut state = primary_state(&id(1));
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(1), entry(2)],
            primary: id(1),
        });
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        state.chats.push(chat);
        let pending = |device: MemberId| -> Result<PendingCommit> {
            Ok(PendingCommit {
                commit: Blob::new(vec![1; 16])?,
                seq: None,
                welcome: Some(Blob::new(vec![2; 16])?),
                replies: Vec::new(),
                access: Vec::new(),
                close: Vec::new(),
                user: true,
                rotated: false,
                exclude: Vec::new(),
                leaving: None,
                device: Some(device),
                rekey: None,
                returned: None,
                title: None,
            })
        };
        let dir = tempfile::tempdir()?;
        let mut vault = crate::vault::Vault::create(
            &dir.path().join("v"),
            b"synthetic transfer password",
        )?;
        vault.transaction(|conn| {
            added(conn, &mut state, 0, &pending(id(3))?, (5, 0))?;
            assert!(state.own.as_ref().unwrap().outbox.is_empty());
            added(conn, &mut state, 0, &pending(id(2))?, (6, 0))
        })?;
        let own = state.own.as_ref().unwrap();
        assert!(matches!(&own.outbox[..], [SelfApp::Welcome { .. }]));
        Ok(())
    }

    #[test]
    fn a_failed_return_drops_the_erases() -> Result<()> {
        let (_dir, mut vault) = vault();
        let (mut state, offer, _) = root_case(&mut vault, false)?;
        let mut chat = Chat::new(offer.root.clone(), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        chat.lost = true;
        state.outbox.push(erase_of(&chat));
        state.chats.push(chat);
        state.own.as_mut().unwrap().arrivals.push(Arrival {
            offer,
            leaf: id(2),
            step: Step::Linked,
            maker: None,
        });
        // a welcome that does not join
        let result = vault.transaction(|conn| {
            welcomed(
                conn,
                &mut state,
                (gid().data(), None),
                &[7; 32],
                (None, &[]),
            )
        });
        assert!(result.is_err());
        assert!(state.chats[0].lost);
        assert!(state.outbox.is_empty());
        Ok(())
    }

    #[test]
    fn a_chat_that_comes_back_keeps_its_marks_of_the_old_epochs(
    ) -> Result<()> {
        let (_dir, mut vault) = vault();
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.lost = true;
        chat.history_differs = true;
        chat.peer = Some(id(6));
        chat.verified = Some(Compared { own: id(9), peer: id(6), at: 1 });
        let mut new = Chat::new(id(9), Stage::Ready, 0)?;
        new.peer = Some(id(6));
        vault.transaction(|conn| came_back(conn, &mut chat, new))?;
        assert!(!chat.lost && chat.history_differs);
        assert!(chat.verified.is_some());
        // another peer key: the check was of the old key
        chat.lost = true;
        let mut new = Chat::new(id(9), Stage::Ready, 0)?;
        new.peer = Some(id(7));
        vault.transaction(|conn| came_back(conn, &mut chat, new))?;
        assert!(chat.verified.is_none());
        Ok(())
    }

    #[test]
    fn a_lost_chat_of_the_primary_tells_nobody() -> Result<()> {
        use super::super::{Problem, LOST_PRIMARY_TEXT};
        use crate::group::{DeviceEntry, SelfState};
        let mut state = primary_state(&id(1));
        let entry = |byte| DeviceEntry {
            leaf: id(byte),
            name: "d".into(),
            added_at: 0,
        };
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(1), entry(2)],
            primary: id(1),
        });
        let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        chat.kind = crate::group::GroupKind::Group;
        let chat_id = chat.id.clone();
        state.chats.push(chat);
        lost(&mut state, 0)?;
        assert!(state.chats[0].lost);
        assert!(state.own.as_ref().unwrap().outbox.is_empty());
        let problem = lost_problem(&state, &state.chats[0]);
        assert_eq!(problem, Problem::LostPrimary);
        assert_eq!(problem.description(), LOST_PRIMARY_TEXT);
        // a change of the group gets the same problem
        let refused = |state: &State| {
            let error = super::super::group::group_chat(state, &chat_id)
                .expect_err("a lost chat takes no change");
            error
                .downcast_ref::<super::super::ClientProblem>()
                .map(|p| p.0)
        };
        assert_eq!(refused(&state), Some(Problem::LostPrimary));
        // another device waits for the primary
        state.own.as_mut().unwrap().leaf = id(2);
        assert_eq!(lost_problem(&state, &state.chats[0]), Problem::Lost);
        assert_eq!(refused(&state), Some(Problem::Lost));
        Ok(())
    }

    #[test]
    fn a_lost_chat_comes_back_only_to_a_listed_device() -> Result<()> {
        use crate::group::{DeviceEntry, SelfState};
        let (_dir, mut vault) = vault();
        let (device, stranger) = (id(2), id(3));
        let entry = |leaf: &MemberId| DeviceEntry {
            leaf: leaf.clone(),
            name: "d".into(),
            added_at: 0,
        };
        let mut state = primary_state(&id(1));
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![entry(&id(1)), entry(&device)],
            primary: id(1),
        });
        let root = vault.transaction(|conn| Ok(new_identity(conn)?.2))?;
        let mut chat = Chat::new(root, Stage::Ready, 0)?;
        chat.group = Some(gid().data().to_vec());
        chat.peer = Some(id(6));
        chat.log = Some(LogRef {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            write: Fixed([3; 32]),
        });
        state.chats.push(chat);
        let gid = gid().data().to_vec();
        vault.transaction(|conn| {
            brought_back(conn, &mut state, &stranger, &gid)?;
            brought_back(conn, &mut state, &device, &gid)?;
            brought_back(conn, &mut state, &device, &gid)
        })?;
        let own = state.own.as_ref().unwrap();
        assert_eq!(own.transfer.len(), 1);
        assert_eq!(own.transfer[0].device, device);
        assert_eq!(own.returned.len(), 1);
        // the repair of a chat that is not proved waits too
        let waits = |state: &State| {
            state.own.as_ref().unwrap().transfer[0].step.clone()
        };
        state.returning =
            crate::client::comeback::tests::unproved_return(&gid);
        vault.transaction(|conn| {
            advance(conn, &mut state, 0, Duration::ZERO)
        })?;
        assert_eq!(waits(&state), Step::Waiting(WaitReason::Unproved));
        assert!(state.own.as_ref().unwrap().outbox.is_empty());
        assert!(!proof_came(&state));
        // so does an add whose package is here
        state.own.as_mut().unwrap().transfer[0].step = Step::Linked;
        state.own.as_mut().unwrap().transfer[0].package =
            Some(Blob::new(vec![1])?);
        vault.transaction(|conn| {
            advance(conn, &mut state, 0, Duration::ZERO)
        })?;
        assert_eq!(waits(&state), Step::Waiting(WaitReason::Unproved));
        // a lost chat takes no device, with a return or with none
        for returns in [true, false] {
            state.chats[0].lost = true;
            if returns {
                state.returning[0].joined = false;
            } else {
                state.returning.clear();
            }
            for step in [Step::Waiting(WaitReason::OldPeer), Step::Linked]
            {
                let one = &mut state.own.as_mut().unwrap().transfer[0];
                one.step = step;
                one.package = Some(Blob::new(vec![1])?);
                vault.transaction(|conn| {
                    advance(conn, &mut state, 0, Duration::ZERO)
                })?;
                let held = Step::Waiting(WaitReason::Unproved);
                assert_eq!(waits(&state), held);
                assert!(!proof_came(&state));
            }
            let package = &mut state.own.as_mut().unwrap().transfer[0];
            package.package = None;
            package.step = Step::Waiting(WaitReason::OldPeer);
            vault.transaction(|conn| {
                advance(conn, &mut state, 0, Duration::ZERO)
            })?;
            assert!(state.own.as_ref().unwrap().outbox.is_empty());
        }
        state.chats[0].lost = false;
        assert!(proof_came(&state));
        // a chat whose root is not on this device gets nothing
        state.chats[0].own = id(7);
        vault.transaction(|conn| {
            brought_back(conn, &mut state, &device, &gid)
        })?;
        assert_eq!(state.own.as_ref().unwrap().returned.len(), 1);
        Ok(())
    }

    /// The primary of a direct chat with an offer to the device 2, and
    /// the state of that device.
    fn offered_case(conn: &Connection) -> Result<(State, State)> {
        use crate::group::{DeviceEntry, GroupState, SelfState};
        let (root, credential, own) = new_identity(conn)?;
        let (other, named, peer) = new_identity(conn)?;
        let log = LogRef {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            write: Fixed([3; 32]),
        };
        let LogRef { log: at, read, write } = log.clone();
        let group = GroupState::direct(at, read, write);
        let gid =
            chat_crypto::create_group(conn, &root, credential, &group)?;
        let extensions =
            crate::group::extension::member_extensions(None, None)?;
        let package =
            chat_crypto::key_package(conn, &other, named, extensions)?;
        chat_crypto::add_member(conn, &gid, &root, &package)?;
        chat_crypto::merge_pending(conn, &gid)?;
        let mut chat = Chat::new(own, Stage::Ready, 0)?;
        chat.group = Some(gid.clone());
        chat.log = Some(log);
        let caps = own_caps().map(str::to_owned).collect();
        chat.caps.insert(peer.clone(), caps);
        chat.peer = Some(peer);
        let mut state = primary_state(&id(1));
        let entry = |leaf: MemberId| DeviceEntry {
            leaf,
            name: "d".into(),
            added_at: 0,
        };
        let list = SelfState {
            devices: vec![entry(id(1)), entry(id(2))],
            primary: id(1),
        };
        state.own.as_mut().unwrap().devices = Some(list.clone());
        state.chats.push(chat);
        start(&mut state, &[id(2)]);
        advance(conn, &mut state, 0, Duration::ZERO)?;
        let mut device = primary_state(&id(2));
        device.own.as_mut().unwrap().devices = Some(list);
        Ok((state, device))
    }

    /// Takes the waiting events of `from` to the device `to`.
    fn tell(
        conn: &Connection,
        from: &mut State,
        to: &mut State,
    ) -> Result<()> {
        let own = from.own.as_mut().unwrap();
        for event in std::mem::take(&mut own.outbox) {
            let bytes = serde_json::to_vec(&event)?;
            receive(conn, to, &bytes, &own.leaf, 1)?;
        }
        Ok(())
    }

    #[test]
    fn a_loss_after_the_offer_drops_no_package() -> Result<()> {
        // the chat is lost before the leaf, the package, or the add
        for lost_at in 0..3 {
            let (_dir, mut vault) = vault();
            vault.transaction(|conn| {
                let (mut first, mut second) = offered_case(conn)?;
                let step = |state: &mut State| {
                    advance(conn, state, 0, Duration::ZERO)?;
                    let own = state.own.as_ref().unwrap();
                    let one = &own.transfer[0];
                    Ok::<_, anyhow::Error>((
                        one.step.clone(),
                        one.package.is_some(),
                    ))
                };
                assert_eq!(step(&mut first)?, (Step::Offered, false));
                tell(conn, &mut first, &mut second)?;
                first.chats[0].lost = lost_at == 0;
                tell(conn, &mut second, &mut first)?;
                first.chats[0].lost |= lost_at == 1;
                assert_eq!(step(&mut first)?, (Step::Linked, false));
                tell(conn, &mut first, &mut second)?;
                tell(conn, &mut second, &mut first)?;
                first.chats[0].lost = true;
                let held = Step::Waiting(WaitReason::Unproved);
                for _ in 0..2 {
                    assert_eq!(step(&mut first)?, (held.clone(), true));
                    assert!(!proof_came(&first));
                }
                first.chats[0].lost = false;
                assert!(proof_came(&first));
                assert_eq!(step(&mut first)?, (Step::Linked, true));
                assert_eq!(step(&mut first)?, (Step::Committing, true));
                let own = first.own.as_ref().unwrap();
                assert!(own.outbox.is_empty(), "no second offer");
                Ok(())
            })?;
        }
        Ok(())
    }

    #[test]
    fn a_left_waits_for_the_chat_that_comes_back() -> Result<()> {
        use crate::client::comeback::{
            tests::unproved_return, ReturnState,
        };
        for (state_of, stays) in
            [(ReturnState::Waiting, true), (ReturnState::Gone, false)]
        {
            let (_dir, mut vault) = vault();
            let mut state = primary_state(&id(1));
            let mut chat = Chat::new(id(9), Stage::Ready, 0)?;
            chat.kind = GroupKind::Group;
            chat.group = Some(gid().data().to_vec());
            chat.lost = true;
            state.chats.push(chat);
            state.returning = unproved_return(gid().data());
            state.returning[0].joined = false;
            state.returning[0].state = state_of;
            vault.transaction(|conn| {
                super::left(conn, &mut state, gid().data())
            })?;
            let departing = state.chats.iter().any(|one| one.departing);
            assert_eq!(departing, stays);
            assert_eq!(state.chats.len(), usize::from(stays));
            assert_eq!(state.returning.len(), usize::from(stays));
        }
        Ok(())
    }

    #[test]
    fn the_root_of_a_chat_waits_for_the_proof() -> Result<()> {
        use crate::client::adopt::queue_roots;
        use crate::group::{DeviceEntry, SelfState};
        let (_dir, mut vault) = vault();
        let (mut state, offer, _) = root_case(&mut vault, false)?;
        let mut chat = Chat::new(offer.root.clone(), Stage::Ready, 0)?;
        chat.group = Some(offer.gid.data().to_vec());
        chat.peer = Some(id(6));
        chat.log = Some(offer.log.clone());
        state.chats = vec![chat];
        let own = state.own.as_mut().unwrap();
        let entry = |leaf: MemberId| DeviceEntry {
            leaf,
            name: "d".into(),
            added_at: 0,
        };
        own.devices = Some(SelfState {
            devices: vec![entry(own.leaf.clone()), entry(id(8))],
            primary: id(8),
        });
        state.returning = crate::client::comeback::tests::unproved_return(
            offer.gid.data(),
        );
        vault.transaction(|conn| queue_roots(conn, &mut state))?;
        let own = state.own.as_ref().unwrap();
        assert!(own.outbox.is_empty() && own.adopts.is_empty());
        // after the proof it makes the event, for which this chat has
        // no MLS group
        state.returning.clear();
        let made = vault.transaction(|conn| queue_roots(conn, &mut state));
        assert!(made.is_err());
        Ok(())
    }

    #[test]
    fn the_returns_keep_the_last_twenty() -> Result<()> {
        use crate::group::{DeviceEntry, SelfState};
        let (_dir, mut vault) = vault();
        let mut state = primary_state(&id(1));
        state.own.as_mut().unwrap().devices = Some(SelfState {
            devices: vec![DeviceEntry {
                leaf: id(2),
                name: "d".into(),
                added_at: 0,
            }],
            primary: id(1),
        });
        let root = vault.transaction(|conn| Ok(new_identity(conn)?.2))?;
        for byte in 0..25u8 {
            let mut chat = Chat::new(root.clone(), Stage::Ready, 0)?;
            chat.group = Some(vec![byte; 32]);
            chat.peer = Some(id(6));
            chat.log = Some(LogRef {
                log: Fixed([1; 32]),
                read: Fixed([2; 32]),
                write: Fixed([3; 32]),
            });
            state.chats.push(chat);
        }
        vault.transaction(|conn| {
            for byte in 0..25u8 {
                brought_back(conn, &mut state, &id(2), &[byte; 32])?;
            }
            Ok(())
        })?;
        let returned = &state.own.as_ref().unwrap().returned;
        assert_eq!(returned.len(), MAX_RETURNED);
        assert_eq!(returned[0].gid, vec![5; 32]);
        Ok(())
    }

    #[test]
    fn the_pause_is_in_its_bounds() {
        for _ in 0..100 {
            let value = pause(MIN_PAUSE, MAX_PAUSE).unwrap();
            assert!((MIN_PAUSE..=60).contains(&value));
        }
        assert_eq!(pause(MIN_PAUSE, Duration::ZERO).unwrap(), 0);
    }
}
