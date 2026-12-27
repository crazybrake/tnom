use crate::{
    group::{
        check, device, extension, new_identity, Change, GroupKind,
        GroupState, MemberId, RuleError,
    },
    mls::Provider,
    vault::random_bytes,
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Fixed, Token, MAX_ENVELOPE};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::storage::StorageProvider as _;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use tls_codec::Deserialize;

const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
/// A text sealed just before a commit still opens after it.
const MAX_PAST_EPOCHS: usize = 4;

mod bring_back;
use bring_back::{judge_return, links_after};
mod group;
// The client link flow comes in a later task.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod self_group;

pub(crate) use bring_back::{bring_back, return_leaf, ReplacedByReturn};
#[cfg(feature = "test-hooks")]
pub(crate) use group::only_first_leave;
#[cfg(test)]
pub(crate) use group::tests as group_tests;
pub(crate) use group::{
    commit, commit_proposals, departure, epoch, join_as, keep_signer,
    leaf_map, leave_all, open_from_group, open_group,
    own_name_legacy_matches, own_name_revision, own_names, raw_private,
    root_signer, seal_to_leaf, update_group_capabilities, Departure,
    JoinedGroup, Opened, Plan, RuleBroken,
};
#[cfg(test)]
pub(crate) use group::{join_group, seal_to_member};

pub(crate) struct KeyChange {
    pub candidate: Token,
}

impl fmt::Debug for KeyChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("KeyChange(<redacted>)")
    }
}

impl fmt::Display for KeyChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("peer identity changed")
    }
}

impl std::error::Error for KeyChange {}

#[derive(Debug)]
pub(crate) struct PendingEpoch;

impl fmt::Display for PendingEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("pending epoch")
    }
}

impl std::error::Error for PendingEpoch {}

/// The keys of the group do not open a record of an epoch that it has.
/// A repeated record gives another error: its keys were right.
#[derive(Debug)]
pub(crate) struct OtherKeys;

impl fmt::Display for OtherKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("sealed with other keys")
    }
}

impl std::error::Error for OtherKeys {}

/// A valid commit takes the own leaf from the chat, and the own person
/// stays. The group stays in its epoch.
#[derive(Debug)]
pub(crate) struct SelfRemoved;

impl fmt::Display for SelfRemoved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("own leaf removed")
    }
}

impl std::error::Error for SelfRemoved {}

#[derive(Debug)]
pub(crate) struct InvalidPacket;

impl fmt::Display for InvalidPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid packet")
    }
}

impl std::error::Error for InvalidPacket {}

fn invalid() -> anyhow::Error {
    InvalidPacket.into()
}

fn member_key(credential: &Credential, signature: &[u8]) -> Result<Token> {
    let basic = BasicCredential::try_from(credential.clone())
        .map_err(|_| invalid())?;
    if basic.identity() != signature {
        return Err(invalid());
    }
    Ok(Fixed(signature.try_into().map_err(|_| invalid())?))
}

/// The link of each leaf, by leaf key.
type Links = BTreeMap<MemberId, device::LeafLink>;

/// The link of each leaf of a group, by leaf key. A leaf with a bad
/// device link is an error, so that its commit or welcome is refused.
fn group_links(group: &MlsGroup) -> Result<Links> {
    let gid = group.group_id().as_slice();
    let mut links = BTreeMap::new();
    for member in group.members() {
        let leaf =
            group.public_group().leaf(member.index).ok_or_else(invalid)?;
        let link = device::link_of(leaf, gid).map_err(|_| invalid())?;
        let key = member_key(&member.credential, &member.signature_key)?;
        links.insert(MemberId(key), link);
    }
    Ok(links)
}

/// The root of each leaf of a group, by leaf key.
pub(super) fn leaf_roots(
    group: &MlsGroup,
) -> Result<BTreeMap<MemberId, MemberId>> {
    Ok(bring_back::roots(&group_links(group)?))
}

/// The link of each leaf of a stored group. It checks every link.
pub(crate) fn leaf_links(conn: &Connection, gid: &[u8]) -> Result<Links> {
    group_links(&load(conn, gid)?)
}

/// The root of one sender, from the link of its leaf. The tree of the
/// current epoch was checked when it merged, so a record that is no
/// commit needs no other leaf.
pub(super) fn sender_root(
    group: &MlsGroup,
    sender: &Member,
) -> Result<MemberId> {
    let gid = group.group_id().as_slice();
    let leaf =
        group.public_group().leaf(sender.index).ok_or_else(invalid)?;
    device::root_of(leaf, gid).map_err(|_| invalid())
}

/// A direct chat has exactly the persons `own` and `peer`, each with
/// at most `MAX_DEVICES` leaves. The map goes from leaf to root.
fn roster(
    roots: &BTreeMap<MemberId, MemberId>,
    own: &Token,
    peer: &Token,
) -> Result<()> {
    if own == peer {
        return Err(invalid());
    }
    let mut counts = [0usize; 2];
    for root in roots.values() {
        let slot = if root.0 == *own {
            0
        } else if root.0 == *peer {
            1
        } else {
            return Err(invalid());
        };
        counts[slot] += 1;
    }
    if counts
        .iter()
        .any(|count| *count == 0 || *count > device::MAX_DEVICES)
    {
        return Err(invalid());
    }
    Ok(())
}

fn parse(bytes: &[u8]) -> Result<MlsMessageIn> {
    if bytes.len() > MAX_ENVELOPE || !bytes.starts_with(&[0, 1]) {
        return Err(invalid());
    }
    MlsMessageIn::tls_deserialize_exact(bytes).map_err(|_| invalid())
}

fn welcome(bytes: &[u8]) -> Result<Welcome> {
    let MlsMessageBodyIn::Welcome(welcome) = parse(bytes)?.extract()
    else {
        return Err(invalid());
    };
    if welcome.ciphersuite() != SUITE || welcome.secrets().len() != 1 {
        return Err(invalid());
    }
    Ok(welcome)
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static OLD_LEAVES: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Makes the new leaves of this thread list no `im.device.v1`, as the
/// leaves of a client before stage 1 did.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn make_old_leaves(on: bool) {
    OLD_LEAVES.with(|old| old.set(on));
}

/// The capabilities of a new leaf.
fn leaf_capabilities() -> Capabilities {
    #[cfg(any(test, feature = "test-hooks"))]
    if OLD_LEAVES.with(std::cell::Cell::get) {
        return Capabilities::new(
            None,
            None,
            Some(&[
                ExtensionType::Unknown(extension::EXTENSION_TYPE),
                ExtensionType::Unknown(extension::MEMBER_EXTENSION_TYPE),
            ]),
            None,
            None,
        );
    }
    extension::capabilities()
}

/// A key package for one chat identity. Its leaf lists the extension
/// of the group state, which each member must support.
pub(crate) fn key_package(
    conn: &Connection,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    extensions: Extensions<LeafNode>,
) -> Result<KeyPackage> {
    let provider = Provider::new(conn);
    Ok(KeyPackage::builder()
        .leaf_node_capabilities(leaf_capabilities())
        .leaf_node_extensions(extensions)
        .build(SUITE, &provider, signer, credential)?
        .key_package()
        .clone())
}

/// The reference of a key package: the name of its private keys.
pub(crate) fn package_ref(
    conn: &Connection,
    package: &KeyPackage,
) -> Result<KeyPackageRef> {
    Ok(package.hash_ref(Provider::new(conn).crypto())?)
}

/// The private keys of a key package. A join deletes them, so a caller
/// that can need the package again writes them back.
pub(crate) fn package_keys(
    conn: &Connection,
    name: &KeyPackageRef,
) -> Result<Option<KeyPackageBundle>> {
    Ok(Provider::new(conn).storage().key_package(name)?)
}

pub(crate) fn keep_package(
    conn: &Connection,
    name: &KeyPackageRef,
    keys: &KeyPackageBundle,
) -> Result<()> {
    Provider::new(conn).storage().write_key_package(name, keys)?;
    Ok(())
}

pub(crate) fn forget_package(
    conn: &Connection,
    name: &KeyPackageRef,
) -> Result<()> {
    Provider::new(conn).storage().delete_key_package(name)?;
    Ok(())
}

/// Whether these bytes are a private message of the group that a leaf
/// can open after a join in the epoch `from`. A commit of an epoch that
/// is over lost to another one, so it is not.
pub(crate) fn can_open(
    conn: &Connection,
    gid: &[u8],
    from: u64,
    bytes: &[u8],
) -> Result<bool> {
    let message = parse(bytes).and_then(|message| {
        message.try_into_protocol_message().map_err(|_| invalid())
    });
    let Ok(message @ ProtocolMessage::PrivateMessage(_)) = message else {
        return Ok(false);
    };
    if message.group_id().as_slice() != gid {
        return Ok(false);
    }
    let commit = message.content_type() == ContentType::Commit;
    let first = if commit { from.max(epoch(conn, gid)?) } else { from };
    Ok(message.epoch().as_u64() >= first)
}

/// Creates a group with one member and the group state.
pub(crate) fn create_group(
    conn: &Connection,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    state: &GroupState,
) -> Result<Vec<u8>> {
    new_group(
        conn,
        random_bytes::<32>()?.to_vec(),
        signer,
        credential,
        leaf_capabilities(),
        extension::context_extensions(state, false)?,
    )
}

/// The same with the ID of another group, as a bad member can do it.
#[cfg(feature = "test-hooks")]
pub(crate) fn create_group_as(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    state: &GroupState,
) -> Result<Vec<u8>> {
    let extensions = extension::context_extensions(state, false)?;
    let capabilities = leaf_capabilities();
    let gid = gid.to_vec();
    new_group(conn, gid, signer, credential, capabilities, extensions)
}

/// Creates a group with one leaf, this ID, and these context
/// extensions.
fn new_group(
    conn: &Connection,
    gid: Vec<u8>,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    capabilities: Capabilities,
    extensions: Extensions<GroupContext>,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let config =
        MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .capabilities(capabilities)
            .with_group_context_extensions(extensions)
            .sender_ratchet_configuration(
                SenderRatchetConfiguration::default(),
            )
            .max_past_epochs(MAX_PAST_EPOCHS)
            .build();
    MlsGroup::new_with_group_id(
        &provider,
        signer,
        &config,
        GroupId::from_slice(&gid),
        credential,
    )?;
    Ok(gid)
}

/// Adds a member. The commit stays pending until the server log accepts
/// it, so that a refused commit never changes the group.
pub(crate) fn add_member(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    peer: &KeyPackage,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let provider = Provider::new(conn);
    if peer.ciphersuite() != SUITE {
        return Err(invalid());
    }
    let leaf = peer.leaf_node();
    let peer_key =
        member_key(leaf.credential(), leaf.signature_key().as_slice())?;
    if peer_key.0.as_slice() == signer.public() {
        return Err(invalid());
    }
    let mut group = load(conn, gid)?;
    let (commit, welcome, _) = group
        .add_members(&provider, signer, std::slice::from_ref(peer))
        .map_err(|_| invalid())?;
    let commit = commit.to_bytes()?;
    let welcome = welcome.to_bytes()?;
    ensure!(
        commit.len() <= MAX_ENVELOPE && welcome.len() <= MAX_ENVELOPE,
        "setup exceeds envelope limit"
    );
    Ok((commit, welcome))
}

/// The pending commit of this group, if one exists.
pub(crate) fn pending_commit(
    conn: &Connection,
    gid: &[u8],
) -> Result<bool> {
    Ok(load(conn, gid)?.pending_commit().is_some())
}

pub(crate) fn merge_pending(conn: &Connection, gid: &[u8]) -> Result<()> {
    let provider = Provider::new(conn);
    load(conn, gid)?.merge_pending_commit(&provider)?;
    Ok(())
}

/// Drops the own pending commit, so that the group stays in its epoch.
pub(crate) fn clear_pending(conn: &Connection, gid: &[u8]) -> Result<()> {
    let provider = Provider::new(conn);
    load(conn, gid)?.clear_pending_commit(provider.storage())?;
    Ok(())
}

/// The group state of a stored group.
pub(crate) fn state(conn: &Connection, gid: &[u8]) -> Result<GroupState> {
    GroupState::from_group(&load(conn, gid)?)
}

/// The join config of a group whose members add others: their
/// welcomes carry the tree, unless a commit makes one with no tree.
fn tree_join_config() -> MlsGroupJoinConfig {
    join_config(true)
}

/// The join config, with or without the tree in a welcome.
fn join_config(tree: bool) -> MlsGroupJoinConfig {
    MlsGroupJoinConfig::builder()
        .use_ratchet_tree_extension(tree)
        .sender_ratchet_configuration(
            SenderRatchetConfiguration::default(),
        )
        .max_past_epochs(MAX_PAST_EPOCHS)
        .build()
}

#[cfg(test)]
pub(crate) fn welcome_refs(bytes: &[u8]) -> Result<Vec<Vec<u8>>> {
    Ok(welcome(bytes)?
        .secrets()
        .iter()
        .map(|entry| entry.new_member().as_slice().to_vec())
        .collect())
}

fn welcome_error(error: WelcomeError<rusqlite::Error>) -> anyhow::Error {
    match error {
        WelcomeError::StorageError(error) => error.into(),
        WelcomeError::PublicGroupError(
            CreationFromExternalError::WriteToStorageError(error),
        ) => error.into(),
        _ => invalid(),
    }
}

pub(crate) fn join(
    conn: &Connection,
    bytes: &[u8],
    own: &Token,
) -> Result<(Vec<u8>, Token)> {
    let provider = Provider::new(conn);
    // A text sealed just before a commit opens after it, as for the
    // creator.
    let config =
        MlsGroupJoinConfig::builder()
            .sender_ratchet_configuration(
                SenderRatchetConfiguration::default(),
            )
            .max_past_epochs(MAX_PAST_EPOCHS)
            .build();
    let staged = ProcessedWelcome::new_from_welcome(
        &provider,
        &config,
        welcome(bytes)?,
    )
    .map_err(welcome_error)?
    .into_staged_welcome(&provider, None)
    .map_err(welcome_error)?;
    let members: Vec<_> = staged.members().collect();
    if staged.welcome_sender_index().u32() != 0
        || staged.own_leaf_index().u32() != 1
        || staged.group_context().protocol_version()
            != ProtocolVersion::Mls10
        || staged.group_context().group_id().as_slice().len() != 32
    {
        return Err(invalid());
    }
    let creator = members
        .iter()
        .find(|member| member.index.u32() == 0)
        .ok_or_else(invalid)?;
    let peer = member_key(&creator.credential, &creator.signature_key)?;
    let local = members
        .iter()
        .find(|member| member.index == staged.own_leaf_index())
        .ok_or_else(invalid)?;
    // A person joins a chat with only the two first leaves.
    if members.len() != 2
        || member_key(&local.credential, &local.signature_key)? != *own
    {
        return Err(invalid());
    }
    let mut group = staged.into_group(&provider).map_err(welcome_error)?;
    if leaf_roots(&group)
        .and_then(|roots| roster(&roots, own, &peer))
        .is_err()
    {
        group.delete(provider.storage())?;
        return Err(invalid());
    }
    Ok((group.group_id().as_slice().to_vec(), peer))
}

/// Deletes the stored MLS group: its epoch secrets and its context,
/// which holds the log ID and the read token. A missing group is no
/// error.
pub(crate) fn forget(conn: &Connection, gid: &[u8]) -> Result<()> {
    let provider = Provider::new(conn);
    if let Some(mut group) =
        MlsGroup::load(provider.storage(), &GroupId::from_slice(gid))?
    {
        group.delete(provider.storage())?;
    }
    Ok(())
}

fn load(conn: &Connection, gid: &[u8]) -> Result<MlsGroup> {
    MlsGroup::load(
        Provider::new(conn).storage(),
        &GroupId::from_slice(gid),
    )?
    .ok_or_else(|| anyhow!("stored group missing"))
}

pub(crate) fn seal(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let ciphertext =
        group.create_message(&provider, signer, plaintext)?.to_bytes()?;
    ensure!(
        ciphertext.len() <= MAX_ENVELOPE,
        "message exceeds envelope limit"
    );
    Ok(ciphertext)
}

fn pinned<'a>(
    members: &'a [Member],
    sender: &Sender,
) -> Result<&'a Member> {
    let Sender::Member(index) = sender else {
        return Err(invalid());
    };
    members
        .iter()
        .find(|member| &member.index == index)
        .ok_or_else(invalid)
}

fn leaf_change(leaf: &LeafNode, expected: &Member) -> Result<()> {
    let candidate =
        member_key(leaf.credential(), leaf.signature_key().as_slice())?;
    let old = member_key(&expected.credential, &expected.signature_key)?;
    if candidate != old {
        return Err(KeyChange { candidate }.into());
    }
    Ok(())
}

/// Whether a member is the leaf of a root itself, not a device.
fn member_is(member: &Member, root: &Token) -> bool {
    member.signature_key.as_slice() == root.0.as_slice()
}

/// The leaf key of one member of the tree.
fn leaf_of(member: &Member) -> Result<MemberId> {
    Ok(MemberId(member_key(&member.credential, &member.signature_key)?))
}

fn leaf_id(leaf: &LeafNode) -> Result<MemberId> {
    Ok(MemberId(member_key(
        leaf.credential(),
        leaf.signature_key().as_slice(),
    )?))
}

/// Opens a record of a direct chat. Returns the text and the root of
/// its sender, or `None` after a commit. `own`, `peer`, and `creator`
/// are roots.
#[cfg(test)]
pub(crate) fn open(
    conn: &Connection,
    gid: &[u8],
    own: &Token,
    peer: &Token,
    creator: &Token,
    ciphertext: &[u8],
) -> Result<Option<(Vec<u8>, MemberId)>> {
    Ok(open_devices(conn, gid, own, peer, creator, ciphertext)?
        .text
        .map(|(body, from, _)| (body, from)))
}

/// The text, the root of its sender, and the leaf of the sending
/// device.
pub(crate) type OpenedText = (Vec<u8>, MemberId, MemberId);

/// What a record of a direct chat gives: a text, or the changes of a
/// merged commit.
pub(crate) struct OpenedDirect {
    pub text: Option<OpenedText>,
    pub devices: Vec<device::DeviceChange>,
    /// The person that came back by a return in this commit.
    pub returned: Option<MemberId>,
}

/// Like `open`, and also returns the leaf of the sending device and
/// the changes of a merged commit.
pub(crate) fn open_devices(
    conn: &Connection,
    gid: &[u8],
    own: &Token,
    peer: &Token,
    creator: &Token,
    ciphertext: &[u8],
) -> Result<OpenedDirect> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let members: Vec<_> = group.members().collect();
    let message = parse(ciphertext)?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice() != gid {
        return Err(invalid());
    }
    // Only a commit changes the tree, so only a commit needs all roots.
    let before = if matches!(message.content_type(), ContentType::Commit) {
        let before = group_links(&group)?;
        roster(&bring_back::roots(&before), own, peer)?;
        // MLS can put a later leaf in the slot of the creator leaf, so
        // the creator is a person of the chat, not leaf 0.
        let local = group.own_leaf_node().ok_or_else(invalid)?;
        let local = before.get(&leaf_id(local)?);
        ensure!(local.is_some_and(|l| l.root.0 == *own), invalid());
        Some(before)
    } else {
        None
    };
    if (creator != own && creator != peer) || group.ciphersuite() != SUITE
    {
        return Err(invalid());
    }
    if message.epoch().as_u64() > group.epoch().as_u64() {
        return Err(PendingEpoch.into());
    }
    let processed = group
        .process_message(&provider, message)
        .map_err(group::process_error)?;
    let sender = pinned(&members, processed.sender())?;
    // A device sends as its root.
    let from = sender_root(&group, sender)?;
    // A new key on an own leaf is no change of the peer.
    let changed = |leaf: &LeafNode, member: &Member| {
        leaf_change(leaf, member).map_err(|error| {
            if from.0 == *peer && member_is(member, peer) {
                error
            } else {
                invalid()
            }
        })
    };
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            let leaf = leaf_of(sender)?;
            Ok(OpenedDirect {
                text: Some((message.into_bytes(), from, leaf)),
                devices: Vec::new(),
                returned: None,
            })
        }
        ProcessedMessageContent::StagedCommitMessage(staged) => {
            let before = before.as_ref().ok_or_else(invalid)?;
            let after = links_after(&group, before, &staged)?;
            let back = judge_return(
                &group,
                before,
                &after,
                sender.index,
                &staged,
            )
            .map_err(|_| invalid())?;
            if let Some(back) = back {
                roster(&bring_back::roots(&after), own, peer)?;
                if staged.self_removed() {
                    return Err(ReplacedByReturn(back.leaf).into());
                }
                group.merge_staged_commit(&provider, *staged)?;
                return Ok(OpenedDirect {
                    text: None,
                    devices: back.devices,
                    returned: Some(back.root),
                });
            }
            // Else only an own device can take the own leaf: it removes
            // a device of the own person.
            if staged.self_removed() && from.0 != *own {
                return Err(invalid());
            }
            let updates = staged.queued_proposals().all(|proposal| {
                matches!(proposal.proposal(), Proposal::Update(_))
            });
            let old = group.public_group().leaf(sender.index);
            // Each person may give its leaf the capabilities of this
            // version.
            let capabilities =
                old.is_some_and(|old| capabilities_only(old, &staged));
            // Each person may give its leaf a new key with a link to
            // its root. It is a device change of that root.
            let rekey = old.is_some_and(|old| is_rekey(old, &staged, gid));
            let mut devices = Vec::new();
            if (from.0 != *creator || !updates || rekey) && !capabilities {
                devices = device_commit(
                    &group, before, &after, sender, &staged, rekey,
                )?;
            }
            if let Some(leaf) = staged.update_path_leaf_node() {
                if !rekey {
                    changed(leaf, sender)?;
                }
                let link = before.get(&leaf_of(sender)?);
                ensure!(keeps_link(link, leaf, gid, rekey), invalid());
            }
            for update in staged.update_proposals() {
                let member = pinned(&members, update.sender())?;
                changed(update.update_proposal().leaf_node(), member)?;
            }
            if staged.self_removed() {
                return Err(SelfRemoved.into());
            }
            group.merge_staged_commit(&provider, *staged)?;
            Ok(OpenedDirect { text: None, devices, returned: None })
        }
        ProcessedMessageContent::ProposalMessage(proposal) => {
            let Proposal::Update(update) = proposal.proposal() else {
                return Err(invalid());
            };
            changed(update.leaf_node(), sender)?;
            // A stored proposal would block each later own message until a
            // commit, and this version makes no such commit.
            Err(invalid())
        }
        _ => Err(invalid()),
    }
}

/// Whether the new leaf `new` of a committer has a legal link after the
/// link `old`. An update keeps the link, so a device cannot drop it and
/// become a new person. A rekey makes a new link to the same root: it
/// has the kind `device`, and its number is not lower. So a leaf that
/// came by a return is a normal device leaf after its rekey, and the
/// used return link still has no higher number than the leaf.
fn keeps_link(
    old: Option<&device::LeafLink>,
    new: &LeafNode,
    gid: &[u8],
    rekey: bool,
) -> bool {
    let (Some(old), Ok(new)) = (old, device::link_of(new, gid)) else {
        return false;
    };
    if rekey {
        new.root == old.root && !new.returns && new.number >= old.number
    } else {
        new == *old
    }
}

/// Checks a commit of a direct chat that only adds or removes leaves
/// of the root of its sender. The two persons must stay. The maps are
/// the links before and after its adds and removals.
fn device_commit(
    group: &MlsGroup,
    before: &Links,
    after: &Links,
    sender: &Member,
    staged: &StagedCommit,
    rekey: bool,
) -> Result<Vec<device::DeviceChange>> {
    let before = &bring_back::roots(before);
    let mut after = bring_back::roots(after);
    let committer = before.get(&leaf_of(sender)?).ok_or_else(invalid)?;
    for queued in staged.queued_proposals() {
        if queued.sender() != &Sender::Member(sender.index) {
            return Err(invalid());
        }
        match queued.proposal() {
            Proposal::Add(_)
            | Proposal::Remove(_)
            | Proposal::GroupContextExtensions(_) => {}
            _ => return Err(invalid()),
        }
    }
    if rekey {
        apply_rekey(&mut after, sender, staged)?;
    }
    let own = &committer.0;
    let peer = before
        .values()
        .find(|root| *root != committer)
        .ok_or_else(invalid)?;
    roster(&after, own, &peer.0)?;
    let roster = device::classify(before, &after, &BTreeSet::new());
    let old = GroupState::from_group(group)?;
    let extensions = staged.group_context().extensions();
    let new =
        GroupState::from_extensions(extensions).map_err(|_| invalid())?;
    // The first device turns on the device capability.
    let devices = group::devices_on(group)
        || roster.devices.iter().any(|change| change.added);
    if roster.devices.is_empty()
        || *extensions != extension::context_extensions(&new, devices)?
    {
        return Err(invalid());
    }
    check(&Change {
        old: &old,
        new: &new,
        committer,
        added: &roster.added,
        removed: &roster.removed,
        leaving: &roster.leaving,
        renamed: false,
        devices: &roster.devices,
        most_devices: roster.most_devices,
        leaves: roster.leaves,
        // `judge_return` found no return link
        returned: None,
    })
    .map_err(|_| invalid())?;
    // A rekey keeps the devices of the person: it shows no change.
    Ok(if rekey { Vec::new() } else { roster.devices })
}

/// Adds and removes leaves of `own` in a direct chat. The commit stays
/// pending until the server log accepts it. Also returns a welcome
/// when the commit adds.
pub(crate) fn change_devices(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    own: &Token,
    peer: &Token,
    adds: &[KeyPackage],
    removes: &[MemberId],
) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let before = leaf_roots(&group)?;
    let leaf = MemberId(Fixed(
        signer.public().try_into().map_err(|_| invalid())?,
    ));
    let committer = before.get(&leaf).cloned().ok_or_else(invalid)?;
    ensure!(committer.0 == *own, invalid());
    let mut after = before.clone();
    for package in adds {
        ensure!(package.ciphersuite() == SUITE, invalid());
        let leaf = package.leaf_node();
        let link = device::link_of(leaf, gid).map_err(|_| invalid())?;
        // Only `bring_back` makes a commit with a return link.
        ensure!(!link.returns, RuleBroken(RuleError::Return));
        let old = after.insert(leaf_id(leaf)?, link.root);
        ensure!(old.is_none(), invalid());
    }
    let mut removals = Vec::new();
    for member in group.members() {
        let key = MemberId(member_key(
            &member.credential,
            &member.signature_key,
        )?);
        if removes.contains(&key) {
            removals.push(member.index);
            after.remove(&key);
        }
    }
    ensure!(removals.len() == removes.len(), "member missing");
    roster(&after, own, peer)?;
    let roster = device::classify(&before, &after, &BTreeSet::new());
    ensure!(!roster.devices.is_empty(), invalid());
    let state = GroupState::from_group(&group)?;
    check(&Change {
        old: &state,
        new: &state,
        committer: &committer,
        added: &roster.added,
        removed: &roster.removed,
        leaving: &roster.leaving,
        renamed: false,
        devices: &roster.devices,
        most_devices: roster.most_devices,
        leaves: roster.leaves,
        returned: None,
    })
    .map_err(RuleBroken)?;
    // The first device makes MLS refuse key packages of old clients.
    let was = group::devices_on(&group);
    let devices = was || roster.devices.iter().any(|change| change.added);
    let mut builder = group
        .commit_builder()
        .propose_adds(adds.iter().cloned())
        .propose_removals(removals);
    if devices != was {
        builder = builder
            .propose_group_context_extensions(
                extension::context_extensions(&state, devices)?,
            )
            .map_err(|_| invalid())?;
    }
    let bundle = builder
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        // A device adds others too, so its welcome must carry the tree.
        .use_ratchet_tree_extension(true)
        .build(provider.rand(), provider.crypto(), signer, |queued| {
            queued.proposal_or_ref_type() == ProposalOrRefType::Proposal
        })
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| anyhow!("commit staging failed"))?;
    let (commit, welcome, _) = bundle.into_messages();
    let commit = commit.to_bytes()?;
    let welcome = welcome.map(|welcome| welcome.to_bytes()).transpose()?;
    ensure!(
        commit.len() <= MAX_ENVELOPE
            && welcome.as_ref().is_none_or(|w| w.len() <= MAX_ENVELOPE),
        "commit exceeds envelope limit"
    );
    Ok((commit, welcome))
}

/// Whether a leaf lists `im.device.v1` in its capabilities.
fn lists_devices(leaf: &LeafNode) -> bool {
    let wanted = ExtensionType::Unknown(device::DEVICE_EXTENSION_TYPE);
    leaf.capabilities().extensions().contains(&wanted)
}

/// The roots of the leaves that list no `im.device.v1`.
pub(crate) fn old_leaf_roots(
    conn: &Connection,
    gid: &[u8],
) -> Result<BTreeSet<MemberId>> {
    let group = load(conn, gid)?;
    let tree = group.public_group();
    let roots = leaf_roots(&group)?;
    let mut old = BTreeSet::new();
    for member in group.members() {
        if tree.leaf(member.index).is_some_and(lists_devices) {
            continue;
        }
        let key = member_key(&member.credential, &member.signature_key)?;
        old.insert(roots.get(&MemberId(key)).ok_or_else(invalid)?.clone());
    }
    Ok(old)
}

/// True when each leaf lists `im.device.v1`. Else MLS refuses the
/// commit of the first device.
#[cfg(any(test, feature = "test-hooks"))]
pub(crate) fn leaves_ready(conn: &Connection, gid: &[u8]) -> Result<bool> {
    Ok(old_leaf_roots(conn, gid)?.is_empty())
}

/// True when the own leaf lists `im.device.v1`.
pub(crate) fn own_leaf_ready(
    conn: &Connection,
    gid: &[u8],
) -> Result<bool> {
    let group = load(conn, gid)?;
    Ok(group.own_leaf_node().is_some_and(lists_devices))
}

/// A commit with no proposals whose own leaf keeps its key and its
/// extensions and gets the capabilities of this version. The commit
/// stays pending until the server log accepts it.
fn capabilities_commit(
    conn: &Connection,
    mut group: MlsGroup,
    signer: &SignatureKeyPair,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let leaf = group.own_leaf_node().ok_or_else(invalid)?;
    // The others refuse an update that changes nothing.
    ensure!(*leaf.capabilities() != extension::capabilities(), invalid());
    let parameters = LeafNodeParameters::builder()
        .with_extensions(leaf.extensions().clone())
        .with_capabilities(extension::capabilities())
        .build();
    let bundle = group
        .commit_builder()
        .force_self_update(true)
        .leaf_node_parameters(parameters)
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        .build(provider.rand(), provider.crypto(), signer, |_| false)
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| anyhow!("commit staging failed"))?;
    let commit = bundle.into_messages().0.to_bytes()?;
    ensure!(commit.len() <= MAX_ENVELOPE, "commit exceeds envelope limit");
    Ok(commit)
}

/// Whether a commit has no proposals and only gives the leaf `old` of
/// its sender the capabilities of this version.
pub(super) fn capabilities_only(
    old: &LeafNode,
    staged: &StagedCommit,
) -> bool {
    let wanted = extension::capabilities();
    staged.queued_proposals().next().is_none()
        && staged.update_path_leaf_node().is_some_and(|leaf| {
            leaf.extensions() == old.extensions()
                && *leaf.capabilities() == wanted
                && *old.capabilities() != wanted
        })
}

/// Gives the own leaf a new key with a device link to `root`, in one
/// pending commit with no proposals. The link has `number`, or version 1
/// with none; it must not be lower than the number of the leaf. Other
/// leaf fields stay. Returns the commit and the new leaf.
pub(crate) fn rekey_leaf(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    root: &SignatureKeyPair,
    number: Option<u64>,
) -> Result<(Vec<u8>, MemberId)> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let leaf = group.own_leaf_node().ok_or_else(invalid)?.clone();
    let root_id =
        MemberId(Fixed(root.public().try_into().map_err(|_| invalid())?));
    let old = device::link_of(&leaf, gid).map_err(|_| invalid())?;
    ensure!(
        old.root == root_id
            && number.unwrap_or(0) >= old.number
            && group::devices_on(&group),
        invalid()
    );
    // A stored proposal, such as a leave, must not get lost. The
    // caller tries again after a commit takes it.
    ensure!(
        group.pending_proposals().next().is_none(),
        "pending proposals block the rekey"
    );
    let (new_signer, credential, id) = new_identity(conn)?;
    let link = device::sign_device(root, gid, &id, number)?;
    let mut list: Vec<_> = leaf
        .extensions()
        .iter()
        .filter(|found| !is_link(found))
        .cloned()
        .collect();
    list.push(Extension::Unknown(
        device::DEVICE_EXTENSION_TYPE,
        UnknownExtension(link.to_bytes()?),
    ));
    let parameters = LeafNodeParameters::builder()
        .with_extensions(
            Extensions::from_vec(list).map_err(|_| invalid())?,
        )
        .with_capabilities(leaf.capabilities().clone())
        .build();
    let bundle = group
        .commit_builder()
        // A pending proposal would make the others refuse the rekey.
        .consume_proposal_store(false)
        .leaf_node_parameters(parameters)
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        .build_with_new_signer(
            provider.rand(),
            provider.crypto(),
            signer,
            NewSignerBundle {
                signer: &new_signer,
                credential_with_key: credential,
            },
            |_| false,
        )
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| anyhow!("commit staging failed"))?;
    let commit = bundle.into_messages().0.to_bytes()?;
    ensure!(commit.len() <= MAX_ENVELOPE, "commit exceeds envelope limit");
    Ok((commit, id))
}

fn is_link(extension: &Extension) -> bool {
    extension.extension_type()
        == ExtensionType::Unknown(device::DEVICE_EXTENSION_TYPE)
}

/// Whether a commit has no proposals and only gives the leaf `old` of
/// its sender a new signature key with a link to the same root. The
/// other extensions and the capabilities must stay.
pub(super) fn is_rekey(
    old: &LeafNode,
    staged: &StagedCommit,
    gid: &[u8],
) -> bool {
    let Some(new) = staged.update_path_leaf_node() else {
        return false;
    };
    let (Ok(key), Ok(root), Ok(was)) = (
        leaf_id(new),
        device::root_of(new, gid),
        device::root_of(old, gid),
    ) else {
        return false;
    };
    let others = |leaf: &LeafNode| -> Vec<Extension> {
        leaf.extensions()
            .iter()
            .filter(|found| !is_link(found))
            .cloned()
            .collect()
    };
    staged.queued_proposals().next().is_none()
        && new.signature_key() != old.signature_key()
        // The new leaf must have a link, so the root key cannot return.
        && key != root
        && root == was
        && new.capabilities() == old.capabilities()
        && others(new) == others(old)
}

/// Moves the root of the sender leaf to the new leaf of a rekey in the
/// map `after`, from leaf to root.
pub(super) fn apply_rekey(
    after: &mut BTreeMap<MemberId, MemberId>,
    sender: &Member,
    staged: &StagedCommit,
) -> Result<()> {
    let old =
        MemberId(member_key(&sender.credential, &sender.signature_key)?);
    let leaf = staged.update_path_leaf_node().ok_or_else(invalid)?;
    let root = after.remove(&old).ok_or_else(invalid)?;
    // A key of another leaf cannot come back as the new key.
    ensure!(after.insert(leaf_id(leaf)?, root).is_none(), invalid());
    Ok(())
}

/// Updates the capabilities of the own leaf in a direct chat.
pub(crate) fn update_capabilities(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Vec<u8>> {
    let group = load(conn, gid)?;
    let state = GroupState::from_group(&group)?;
    ensure!(state.kind == GroupKind::Direct, "not a direct chat");
    capabilities_commit(conn, group, signer)
}

/// Joins a direct chat as a device of `own`. The new leaf must be
/// `own_leaf` with a link to `own`, and the chat must have the two
/// persons `own` and `peer`.
pub(crate) fn join_device(
    conn: &Connection,
    bytes: &[u8],
    own_leaf: &Token,
    own: &Token,
    peer: &Token,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let processed = ProcessedWelcome::new_from_welcome(
        &provider,
        &tree_join_config(),
        welcome(bytes)?,
    )
    .map_err(welcome_error)?;
    let gid = processed.unverified_group_info().group_id().clone();
    ensure!(
        MlsGroup::load(provider.storage(), &gid)?.is_none(),
        invalid()
    );
    let staged = processed
        .into_staged_welcome(&provider, None)
        .map_err(welcome_error)?;
    let context = staged.group_context();
    let state = GroupState::from_extensions(context.extensions())
        .map_err(|_| invalid())?;
    let leaf = staged.own_leaf_node().ok_or_else(invalid)?;
    let root = device::root_of(leaf, gid.as_slice()).ok();
    if context.protocol_version() != ProtocolVersion::Mls10
        || gid.as_slice().len() != 32
        || state.kind != GroupKind::Direct
        || leaf_id(leaf)?.0 != *own_leaf
        || root.map(|root| root.0).as_ref() != Some(own)
    {
        return Err(invalid());
    }
    let mut group = staged.into_group(&provider).map_err(welcome_error)?;
    // A bad link on any leaf, or a third person, refuses the welcome.
    if leaf_roots(&group)
        .and_then(|roots| roster(&roots, own, peer))
        .is_err()
    {
        group.delete(provider.storage())?;
        return Err(invalid());
    }
    Ok(gid.to_vec())
}

#[cfg(test)]
pub(crate) mod tests;
