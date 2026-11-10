//! MLS for groups: commits with adds, removals, and a new group state;
//! leave proposals; and records sealed to one member.

use super::{
    invalid, leaf_change, load, member_key, parse, pinned, welcome_error,
    SUITE,
};
use crate::{
    group::{
        check,
        device::{self, DeviceChange},
        extension, Change, GroupKind, GroupState, MemberId, Role,
        RuleError,
    },
    mls::Provider,
};
use anyhow::{anyhow, ensure, Result};
use ed25519_dalek::{SigningKey, VerifyingKey};
use im_wire::{Fixed, Token, MAX_ENVELOPE};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    types::{
        HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType,
    },
    OpenMlsProvider,
};
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};
use tls_codec::{Deserialize as _, Serialize as _};
use zeroize::Zeroizing;

const ACCESS_INFO: &[u8] = b"im-access-v1";
const ACCESS_HPKE: HpkeConfig = HpkeConfig(
    HpkeKemType::DhKem25519,
    HpkeKdfType::HkdfSha256,
    HpkeAeadType::ChaCha20Poly1305,
);

/// What one commit changes. `state` is the whole new group state.
pub(crate) struct Plan {
    pub adds: Vec<KeyPackage>,
    pub removes: Vec<MemberId>,
    pub remove_leaves: Vec<MemberId>,
    pub state: Option<GroupState>,
    /// A new own name in the own leaf; `Some(None)` removes it.
    pub own_name: Option<Option<String>>,
}

/// An own change that breaks a group rule.
#[derive(Debug)]
pub(crate) struct RuleBroken(pub RuleError);

impl std::fmt::Display for RuleBroken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "commit breaks a group rule: {:?}", self.0)
    }
}

impl std::error::Error for RuleBroken {}

// The client reads the merged state from MLS and only `leaving` here.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct CommitInfo {
    pub committer: MemberId,
    pub added: Vec<MemberId>,
    pub removed: Vec<MemberId>,
    pub leaving: Vec<MemberId>,
    pub devices: Vec<DeviceChange>,
    pub new_state: GroupState,
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Opened {
    Text(Vec<u8>, MemberId),
    Commit(Box<CommitInfo>),
    Leaving(MemberId),
}

fn member_id(member: &Member) -> Result<MemberId> {
    Ok(MemberId(member_key(&member.credential, &member.signature_key)?))
}

fn package_id(package: &KeyPackage) -> Result<MemberId> {
    let leaf = package.leaf_node();
    Ok(MemberId(member_key(
        leaf.credential(),
        leaf.signature_key().as_slice(),
    )?))
}

fn group_state(group: &MlsGroup) -> Result<GroupState> {
    let state = GroupState::from_group(group)?;
    ensure!(state.kind == GroupKind::Group, "not a group");
    Ok(state)
}

/// The root of each leaf of a group, by leaf key. A leaf with a bad
/// device link is an error, so that its commit or welcome is refused.
fn leaf_roots(group: &MlsGroup) -> Result<BTreeMap<MemberId, MemberId>> {
    let gid = group.group_id().as_slice();
    let mut roots = BTreeMap::new();
    for member in group.members() {
        let leaf =
            group.public_group().leaf(member.index).ok_or_else(invalid)?;
        let root = crate::group::device::root_of(leaf, gid)
            .map_err(|_| invalid())?;
        let key = member_key(&member.credential, &member.signature_key)?;
        roots.insert(MemberId(key), root);
    }
    Ok(roots)
}

/// The group has a device: each leaf must list `im.device.v1`.
fn devices_on(group: &MlsGroup) -> bool {
    let wanted = ExtensionType::Unknown(device::DEVICE_EXTENSION_TYPE);
    group
        .public_group()
        .required_capabilities()
        .is_some_and(|found| found.extension_types().contains(&wanted))
}

/// The own leaf extensions with a new own name. A device keeps its
/// link, else it would become a new person.
fn own_extensions(
    group: &MlsGroup,
    name: Option<&str>,
) -> Result<Extensions<LeafNode>> {
    let mut extensions = extension::member_extensions(name, None)?;
    let link = group.own_leaf_node().and_then(|leaf| {
        leaf.extensions().unknown(device::DEVICE_EXTENSION_TYPE)
    });
    if let Some(link) = link {
        extensions
            .add(Extension::Unknown(
                device::DEVICE_EXTENSION_TYPE,
                link.clone(),
            ))
            .map_err(|_| invalid())?;
    }
    Ok(extensions)
}

/// Leaves whose own remove proposal waits in the proposal store and can
/// go into a commit. The owner cannot leave while others stay, so the
/// proposals of the last leaves of the owner are never committed.
fn leaving_members(
    group: &MlsGroup,
    roots: &BTreeMap<MemberId, MemberId>,
    old: &GroupState,
    removing: &BTreeSet<MemberId>,
) -> Result<BTreeSet<MemberId>> {
    let members: Vec<_> = group.members().collect();
    let mut found = BTreeSet::new();
    for queued in group.pending_proposals() {
        let Proposal::Remove(remove) = queued.proposal() else {
            continue;
        };
        // The author cannot commit its own removal; another member does.
        if queued.sender() == &Sender::Member(remove.removed())
            && remove.removed() != group.own_leaf_index()
        {
            let leaf = member_id(pinned(&members, queued.sender())?)?;
            if !removing.contains(&leaf) {
                found.insert(leaf);
            }
        }
    }
    if let Some(owner) = old.owner() {
        let stays = roots.iter().any(|(leaf, root)| {
            root == owner
                && !found.contains(leaf)
                && !removing.contains(leaf)
        });
        if !stays && old.roles.len() > 1 {
            found.retain(|leaf| roots.get(leaf) != Some(owner));
        }
    }
    Ok(found)
}

/// Makes a commit and leaves it pending until the server log accepts it.
/// The commit also holds each waiting leave proposal. The author checks
/// the rules first, so that it never sends a commit that others refuse.
pub(crate) fn commit(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    plan: Plan,
) -> Result<Committed> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let members: Vec<_> = group.members().collect();
    let old = group_state(&group)?;
    let own = MemberId(Fixed(
        signer.public().try_into().map_err(|_| invalid())?,
    ));
    let before = leaf_roots(&group)?;
    let committer = before.get(&own).cloned().ok_or_else(invalid)?;
    let mut after = before.clone();
    for package in &plan.adds {
        ensure!(package.ciphersuite() == SUITE, "invalid key package");
        let root = device::root_of(package.leaf_node(), gid)
            .map_err(|_| invalid())?;
        after.insert(package_id(package)?, root);
    }
    // A person goes with all its leaves.
    let mut removing = BTreeSet::new();
    for id in &plan.removes {
        let count = removing.len();
        removing.extend(
            before
                .iter()
                .filter(|(_, root)| *root == id)
                .map(|(leaf, _)| leaf.clone()),
        );
        ensure!(removing.len() > count, "member missing");
    }
    for leaf in &plan.remove_leaves {
        ensure!(before.contains_key(leaf), "member missing");
        removing.insert(leaf.clone());
    }
    let proposed = leaving_members(&group, &before, &old, &removing)?;
    let mut removals = Vec::new();
    let mut leaving_leaves = Vec::new();
    for member in &members {
        let leaf = member_id(member)?;
        if removing.contains(&leaf) {
            removals.push(member.index);
        } else if proposed.contains(&leaf) {
            leaving_leaves.push(member.index);
        } else {
            continue;
        }
        after.remove(&leaf);
    }
    let roster = device::classify(&before, &after, &proposed);
    let mut new = plan.state.unwrap_or_else(|| old.clone());
    for id in &roster.leaving {
        new.roles.remove(id);
    }
    let current = group.own_leaf_node().and_then(extension::member_bytes);
    let renamed = match &plan.own_name {
        Some(name) => {
            let next =
                extension::member_extensions(name.as_deref(), None)?;
            next.unknown(extension::MEMBER_EXTENSION_TYPE)
                .map(|found| found.0.clone())
                != current
        }
        None => false,
    };
    check(&Change {
        old: &old,
        new: &new,
        committer: &committer,
        added: &roster.added,
        removed: &roster.removed,
        leaving: &roster.leaving,
        renamed,
        devices: &roster.devices,
        most_devices: roster.most_devices,
        leaves: roster.leaves,
    })
    .map_err(RuleBroken)?;
    let parameters = match &plan.own_name {
        Some(name) => Some(
            LeafNodeParameters::builder()
                .with_extensions(own_extensions(&group, name.as_deref())?)
                .with_capabilities(extension::capabilities())
                .build(),
        ),
        None => None,
    };
    // The first device makes MLS refuse key packages of old clients.
    let was = devices_on(&group);
    let devices = was || roster.devices.iter().any(|change| change.added);
    let mut builder = group
        .commit_builder()
        .propose_adds(plan.adds)
        .propose_removals(removals);
    if let Some(parameters) = parameters {
        builder = builder
            .force_self_update(true)
            .leaf_node_parameters(parameters);
    }
    if new != old || devices != was {
        builder = builder
            .propose_group_context_extensions(
                extension::context_extensions(&new, devices)?,
            )
            .map_err(|_| invalid())?;
    }
    let bundle = builder
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        .build(provider.rand(), provider.crypto(), signer, |queued| {
            if queued.proposal_or_ref_type() == ProposalOrRefType::Proposal
            {
                return true;
            }
            match queued.proposal() {
                Proposal::Remove(remove) => {
                    queued.sender() == &Sender::Member(remove.removed())
                        && leaving_leaves.contains(&remove.removed())
                }
                _ => false,
            }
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
    Ok(Committed { commit, welcome, leaving: roster.leaving })
}

/// An own commit, its welcome, and the members it removes by their own
/// leave proposals. The committer cannot learn these from the rotation
/// of tokens, because a member with no token leaves with no rotation.
pub(crate) struct Committed {
    pub commit: Vec<u8>,
    pub welcome: Option<Vec<u8>>,
    pub leaving: Vec<MemberId>,
}

/// The valid own names in the leaves of a group, by root. A root with
/// more leaves takes the name of the first leaf that has one.
pub(crate) fn own_names(
    conn: &Connection,
    gid: &[u8],
) -> Result<Vec<(MemberId, String)>> {
    let group = load(conn, gid)?;
    let roots = leaf_roots(&group)?;
    let mut names: Vec<(MemberId, String)> = Vec::new();
    for member in group.members() {
        let name = group
            .public_group()
            .leaf(member.index)
            .and_then(extension::own_name_of);
        let root = roots.get(&member_id(&member)?).ok_or_else(invalid)?;
        if let Some(name) = name {
            if !names.iter().any(|(id, _)| id == root) {
                names.push((root.clone(), name));
            }
        }
    }
    Ok(names)
}

/// Commits the waiting leave proposals, if there are any.
pub(crate) fn commit_proposals(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Option<Committed>> {
    let group = load(conn, gid)?;
    let old = group_state(&group)?;
    let roots = leaf_roots(&group)?;
    if leaving_members(&group, &roots, &old, &BTreeSet::new())?.is_empty()
    {
        return Ok(None);
    }
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
        remove_leaves: Vec::new(),
        state: None,
        own_name: None,
    };
    Ok(Some(commit(conn, gid, signer, plan)?))
}

/// A proposal that removes the sender from the group.
pub(crate) fn leave(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    group_state(&group)?;
    let message = group
        .leave_group(&provider, signer)
        .map_err(|_| anyhow!("leave failed"))?
        .to_bytes()?;
    ensure!(message.len() <= MAX_ENVELOPE, "proposal exceeds limit");
    Ok(message)
}

fn process_error(
    error: ProcessMessageError<rusqlite::Error>,
) -> anyhow::Error {
    match error {
        ProcessMessageError::StorageError(error) => error.into(),
        _ => invalid(),
    }
}

/// Opens one group record. A commit is merged only when it keeps the
/// group rules; else the group stays in its epoch.
pub(crate) fn open_group(
    conn: &Connection,
    gid: &[u8],
    ciphertext: &[u8],
) -> Result<Opened> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    ensure!(group.ciphersuite() == SUITE, "invalid group");
    let old = group_state(&group)?;
    let members: Vec<_> = group.members().collect();
    let before = leaf_roots(&group)?;
    let message = parse(ciphertext)?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice() != gid {
        return Err(invalid());
    }
    if message.epoch().as_u64() > group.epoch().as_u64() {
        return Err(super::PendingEpoch.into());
    }
    let processed = group
        .process_message(&provider, message)
        .map_err(process_error)?;
    let sender = pinned(&members, processed.sender())?;
    // A device sends as its root.
    let from =
        before.get(&member_id(sender)?).cloned().ok_or_else(invalid)?;
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            Ok(Opened::Text(message.into_bytes(), from))
        }
        ProcessedMessageContent::ProposalMessage(proposal) => {
            let Proposal::Remove(remove) = proposal.proposal() else {
                return Err(invalid());
            };
            if Sender::Member(remove.removed()) != *proposal.sender() {
                return Err(invalid());
            }
            group
                .store_pending_proposal(provider.storage(), *proposal)
                .map_err(anyhow::Error::from)?;
            Ok(Opened::Leaving(from))
        }
        ProcessedMessageContent::StagedCommitMessage(staged) => {
            let mut after = before.clone();
            let mut proposed = BTreeSet::new();
            for queued in staged.queued_proposals() {
                match queued.proposal() {
                    Proposal::Add(add) => {
                        let package = add.key_package();
                        let root =
                            device::root_of(package.leaf_node(), gid)
                                .map_err(|_| invalid())?;
                        after.insert(package_id(package)?, root);
                    }
                    Proposal::Remove(remove) => {
                        let target = members
                            .iter()
                            .find(|member| {
                                member.index == remove.removed()
                            })
                            .ok_or_else(invalid)?;
                        let leaf = member_id(target)?;
                        if queued.sender()
                            == &Sender::Member(remove.removed())
                        {
                            proposed.insert(leaf.clone());
                        } else if queued.sender()
                            != &Sender::Member(sender.index)
                        {
                            return Err(invalid());
                        }
                        after.remove(&leaf);
                    }
                    Proposal::GroupContextExtensions(_) => {}
                    _ => return Err(invalid()),
                }
            }
            let mut renamed = false;
            if let Some(leaf) = staged.update_path_leaf_node() {
                leaf_change(leaf, sender)?;
                // An update keeps the root, so a device cannot drop its
                // link and become a new person.
                let root = device::root_of(leaf, gid).ok();
                ensure!(root.as_ref() == Some(&from), invalid());
                let before = group
                    .public_group()
                    .leaf(sender.index)
                    .and_then(extension::member_bytes);
                renamed = extension::member_bytes(leaf) != before;
            }
            let extensions = staged.group_context().extensions();
            let new_state = GroupState::from_extensions(extensions)
                .map_err(|_| invalid())?;
            let roster = device::classify(&before, &after, &proposed);
            // Only the group state may change, so no other context
            // extension can come in without a right. The first device
            // turns on the device capability.
            let devices = devices_on(&group)
                || roster.devices.iter().any(|change| change.added);
            let expected =
                extension::context_extensions(&new_state, devices)?;
            if *extensions != expected {
                return Err(invalid());
            }
            check(&Change {
                old: &old,
                new: &new_state,
                committer: &from,
                added: &roster.added,
                removed: &roster.removed,
                leaving: &roster.leaving,
                renamed,
                devices: &roster.devices,
                most_devices: roster.most_devices,
                leaves: roster.leaves,
            })
            .map_err(|_| invalid())?;
            group.merge_staged_commit(&provider, *staged)?;
            Ok(Opened::Commit(Box::new(CommitInfo {
                committer: from,
                added: roster.added,
                removed: roster.removed,
                leaving: roster.leaving,
                devices: roster.devices,
                new_state,
            })))
        }
        _ => Err(invalid()),
    }
}

fn group_welcome(bytes: &[u8]) -> Result<Welcome> {
    let MlsMessageBodyIn::Welcome(welcome) = parse(bytes)?.extract()
    else {
        return Err(invalid());
    };
    if welcome.ciphersuite() != SUITE || welcome.secrets().is_empty() {
        return Err(invalid());
    }
    Ok(welcome)
}

/// Joins a group from a welcome. The new leaf must be `own_leaf`, and
/// its root `own_root` must be in the roles of the group state. The
/// group must have the `expected` ID of the code. A stored group with
/// that ID that no chat in `active` uses is from an earlier membership
/// (a leave or a removal), so it is deleted first. With no expected ID
/// (a join from before codes named the group), stored state is never
/// replaced.
pub(crate) fn join_group(
    conn: &Connection,
    bytes: &[u8],
    own_leaf: &MemberId,
    own_root: &MemberId,
    expected: Option<&Token>,
    active: &[Vec<u8>],
) -> Result<(Vec<u8>, GroupState)> {
    let provider = Provider::new(conn);
    let config =
        MlsGroupJoinConfig::builder()
            // A member that joined adds others too, and its welcome must
            // carry the tree.
            .use_ratchet_tree_extension(true)
            .sender_ratchet_configuration(
                SenderRatchetConfiguration::default(),
            )
            .max_past_epochs(super::MAX_PAST_EPOCHS)
            .build();
    let processed = ProcessedWelcome::new_from_welcome(
        &provider,
        &config,
        group_welcome(bytes)?,
    )
    .map_err(welcome_error)?;
    let gid = processed.unverified_group_info().group_id().clone();
    ensure!(!active.contains(&gid.to_vec()), invalid());
    match expected {
        Some(expected) => {
            ensure!(gid.as_slice() == expected.0.as_slice(), invalid());
            if let Some(mut stale) =
                MlsGroup::load(provider.storage(), &gid)?
            {
                stale.delete(provider.storage())?;
            }
        }
        None => ensure!(
            MlsGroup::load(provider.storage(), &gid)?.is_none(),
            invalid()
        ),
    }
    let staged = processed
        .into_staged_welcome(&provider, None)
        .map_err(welcome_error)?;
    let context = staged.group_context();
    if context.protocol_version() != ProtocolVersion::Mls10
        || context.group_id().as_slice().len() != 32
    {
        return Err(invalid());
    }
    let state = GroupState::from_extensions(context.extensions())
        .map_err(|_| invalid())?;
    state.validate().map_err(|_| invalid())?;
    let local = staged
        .members()
        .find(|member| member.index == staged.own_leaf_index())
        .ok_or_else(invalid)?;
    let leaf = staged.own_leaf_node().ok_or_else(invalid)?;
    let root = device::root_of(leaf, gid.as_slice()).ok();
    // A new person joins as a member; a device joins a person.
    let role = state.roles.get(own_root);
    let allowed = if own_leaf == own_root {
        role == Some(&Role::Member)
    } else {
        role.is_some()
    };
    if member_id(&local)? != *own_leaf
        || root.as_ref() != Some(own_root)
        || state.kind != GroupKind::Group
        || !allowed
    {
        return Err(invalid());
    }
    let mut group = staged.into_group(&provider).map_err(welcome_error)?;
    // A bad link on any leaf refuses the whole welcome.
    if leaf_roots(&group).is_err() {
        group.delete(provider.storage())?;
        return Err(invalid());
    }
    Ok((group.group_id().as_slice().to_vec(), state))
}

/// The X25519 form of an Ed25519 member key. HPKE to this key needs no
/// key that MLS rotates, so a record opens in any later epoch.
fn access_key(member: &MemberId) -> Result<[u8; 32]> {
    let key =
        VerifyingKey::from_bytes(&member.0 .0).map_err(|_| invalid())?;
    Ok(key.to_montgomery().to_bytes())
}

/// Seals a record that only one member can open, such as the tokens of
/// its rights.
pub(crate) fn seal_to_member(
    conn: &Connection,
    gid: &[u8],
    to: &MemberId,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let group = load(conn, gid)?;
    // The root leaf can go while a device stays, so look for the root.
    let present = leaf_roots(&group)?.values().any(|root| root == to);
    ensure!(present, "member missing");
    let sealed = provider
        .crypto()
        .hpke_seal(
            ACCESS_HPKE,
            &access_key(to)?,
            ACCESS_INFO,
            gid,
            plaintext,
        )
        .map_err(|_| anyhow!("access record encryption failed"))?;
    let bytes = sealed.tls_serialize_detached()?;
    ensure!(bytes.len() <= MAX_ENVELOPE, "record exceeds envelope limit");
    Ok(bytes)
}

/// The Ed25519 key of a signer. The key pair type has no public getter
/// for it, so it comes from the TLS form, which starts with it.
fn signing_key(signer: &SignatureKeyPair) -> Result<SigningKey> {
    let encoded = Zeroizing::new(signer.tls_serialize_detached()?);
    let private =
        tls_codec::SecretVLBytes::tls_deserialize(&mut encoded.as_slice())
            .map_err(|_| invalid())?;
    let seed: &[u8; 32] =
        private.as_slice().try_into().map_err(|_| invalid())?;
    let key = SigningKey::from_bytes(seed);
    ensure!(
        key.verifying_key().as_bytes().as_slice() == signer.public(),
        "signer key mismatch"
    );
    Ok(key)
}

pub(crate) fn open_from_group(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    sealed: &[u8],
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let secret = Zeroizing::new(signing_key(signer)?.to_scalar_bytes());
    let input = HpkeCiphertext::tls_deserialize_exact(sealed)
        .map_err(|_| invalid())?;
    provider
        .crypto()
        .hpke_open(
            ACCESS_HPKE,
            &input,
            secret.as_slice(),
            ACCESS_INFO,
            gid,
        )
        .map_err(|_| invalid())
}

/// A commit with no rule check, as a modified client would make it.
#[cfg(test)]
fn unchecked_commit(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    adds: Vec<KeyPackage>,
    extensions: Extensions<GroupContext>,
) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let bundle = group
        .commit_builder()
        .propose_adds(adds)
        .propose_group_context_extensions(extensions)
        .map_err(|_| invalid())?
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        .build(provider.rand(), provider.crypto(), signer, |_| true)
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| invalid())?;
    let (commit, welcome, _) = bundle.into_messages();
    let welcome = welcome.map(|welcome| welcome.to_bytes()).transpose()?;
    Ok((commit.to_bytes()?, welcome))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_crypto::{create_group, key_package, seal};
    use crate::group::device::{sign_link, DeviceChange};
    use crate::group::{
        load_signer, new_identity, GroupState, InviteKind, InviteRecord,
        MemberId, Role,
    };
    use crate::vault::Vault;
    use anyhow::Result;
    use im_wire::{Blob, Fixed};

    const PASSWORD: &[u8] = b"synthetic group crypto password";
    const NOW: u64 = 1_800_000_000;

    struct Member {
        vault: Vault,
        id: MemberId,
        _home: Option<tempfile::TempDir>,
    }

    struct Trio {
        _directory: tempfile::TempDir,
        gid: Vec<u8>,
        welcome: Vec<u8>,
        a: Member,
        b: Member,
        c: Member,
    }

    fn invited(owner: &MemberId) -> GroupState {
        let mut state = GroupState::group(
            Fixed([4; 32]),
            Fixed([5; 32]),
            "team",
            owner.clone(),
        )
        .unwrap();
        state.invites.push(InviteRecord {
            id: Fixed([7; 32]),
            kind: InviteKind::Link,
            uses_left: 5,
            expires_at: NOW + 86_400,
            approval: false,
            join_box: Fixed([8; 32]),
            creator: owner.clone(),
        });
        state
    }

    fn trio() -> Result<Trio> {
        let directory = tempfile::tempdir()?;
        let mut vaults = Vec::new();
        for name in ["a", "b", "c"] {
            vaults.push(Vault::create(
                &directory.path().join(name),
                PASSWORD,
            )?);
        }
        let mut c_vault = vaults.pop().unwrap();
        let mut b_vault = vaults.pop().unwrap();
        let mut a_vault = vaults.pop().unwrap();
        let package = |vault: &mut Vault| {
            vault.transaction(|conn| {
                let (signer, credential, id) = new_identity(conn)?;
                Ok((
                    key_package(
                        conn,
                        &signer,
                        credential,
                        Extensions::empty(),
                    )?,
                    id,
                ))
            })
        };
        let (b_package, b_id) = package(&mut b_vault)?;
        let (c_package, c_id) = package(&mut c_vault)?;
        let (gid, welcome, a_id) = a_vault.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            let state = invited(&id);
            let gid = create_group(conn, &signer, credential, &state)?;
            let mut next = state.clone();
            next.roles.insert(b_id.clone(), Role::Member);
            next.roles.insert(c_id.clone(), Role::Member);
            next.invites[0].uses_left = 3;
            let plan = Plan {
                adds: vec![b_package.clone(), c_package.clone()],
                state: Some(next),
                ..empty()
            };
            let welcome = commit(conn, &gid, &signer, plan)?.welcome;
            crate::chat_crypto::merge_pending(conn, &gid)?;
            Ok((gid, welcome.expect("welcome"), id))
        })?;
        for (vault, id) in [(&mut b_vault, &b_id), (&mut c_vault, &c_id)] {
            let expected = Fixed(gid.as_slice().try_into()?);
            let (joined, state) = vault.transaction(|conn| {
                join_group(conn, &welcome, id, id, Some(&expected), &[])
            })?;
            assert!(joined == gid);
            assert_eq!(state.roles.len(), 3);
            assert_eq!(state.roles.get(id), Some(&Role::Member));
        }
        let trio = Trio {
            _directory: directory,
            gid,
            welcome,
            a: Member { vault: a_vault, id: a_id, _home: None },
            b: Member { vault: b_vault, id: b_id, _home: None },
            c: Member { vault: c_vault, id: c_id, _home: None },
        };
        Ok(trio)
    }

    fn text(
        from: &mut Member,
        gid: &[u8],
        body: &[u8],
    ) -> Result<Vec<u8>> {
        let id = from.id.clone();
        from.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            seal(conn, gid, &signer, body)
        })
    }

    fn open(to: &mut Member, gid: &[u8], bytes: &[u8]) -> Result<Opened> {
        to.vault.transaction(|conn| open_group(conn, gid, bytes))
    }

    fn epoch(member: &mut Member, gid: &[u8]) -> Result<u64> {
        member.vault.transaction(|conn| {
            Ok(crate::chat_crypto::load(conn, gid)?.epoch().as_u64())
        })
    }

    fn make_commit(
        from: &mut Member,
        gid: &[u8],
        plan: Plan,
    ) -> Result<Vec<u8>> {
        let id = from.id.clone();
        from.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            let commit = commit(conn, gid, &signer, plan)?.commit;
            crate::chat_crypto::merge_pending(conn, gid)?;
            Ok(commit)
        })
    }

    fn current(member: &mut Member, gid: &[u8]) -> Result<GroupState> {
        member
            .vault
            .transaction(|conn| crate::chat_crypto::state(conn, gid))
    }

    #[test]
    fn a_group_of_three_exchanges_text() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let hello = text(&mut t.a, &gid, b"hello")?;
        for member in [&mut t.b, &mut t.c] {
            match open(member, &gid, &hello)? {
                Opened::Text(body, from) => {
                    assert_eq!(body, b"hello");
                    assert!(from == t.a.id);
                }
                _ => panic!("expected text"),
            }
        }
        let reply = text(&mut t.b, &gid, b"hi")?;
        for member in [&mut t.a, &mut t.c] {
            let Opened::Text(body, from) = open(member, &gid, &reply)?
            else {
                panic!("expected text");
            };
            assert_eq!(body, b"hi");
            assert!(from == t.b.id);
        }
        Ok(())
    }

    #[test]
    fn a_rename_by_a_member_is_merged_by_all() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let plan = Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: None,
            own_name: Some(Some("anna".into())),
        };
        let commit = make_commit(&mut t.c, &gid, plan)?;
        assert!(matches!(
            open(&mut t.a, &gid, &commit)?,
            Opened::Commit(_)
        ));
        let names = t.a.vault.transaction(|conn| own_names(conn, &gid))?;
        assert_eq!(names, [(t.c.id.clone(), "anna".to_owned())]);
        Ok(())
    }

    #[test]
    fn an_update_that_changes_the_signature_key_is_refused() -> Result<()>
    {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let forged = t.b.vault.transaction(|conn| {
            let (signer, credential, _) = new_identity(conn)?;
            let provider = Provider::new(conn);
            let mut group = crate::chat_crypto::load(conn, &gid)?;
            let parameters = LeafNodeParameters::builder()
                .with_credential_with_key(credential)
                .build();
            let bundle = group
                .commit_builder()
                .force_self_update(true)
                .leaf_node_parameters(parameters)
                .load_psks(provider.storage())
                .map_err(|_| invalid())?
                .build(provider.rand(), provider.crypto(), &signer, |_| {
                    true
                })
                .map_err(|_| invalid())?
                .stage_commit(&provider)
                .map_err(|_| invalid())?;
            Ok(bundle.into_messages().0.to_bytes()?)
        })?;
        let before = epoch(&mut t.a, &gid)?;
        assert!(open(&mut t.a, &gid, &forged).is_err());
        assert_eq!(epoch(&mut t.a, &gid)?, before);
        Ok(())
    }

    #[test]
    fn a_commit_that_breaks_a_rule_is_not_merged() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut bad = current(&mut t.b, &gid)?;
        bad.roles.insert(t.c.id.clone(), Role::Admin);
        let id = t.b.id.clone();
        let forged =
            t.b.vault
                .transaction(|conn| {
                    let signer = load_signer(conn, &id)?;
                    // A modified client skips its own check.
                    unchecked_commit(
                        conn,
                        &gid,
                        &signer,
                        Vec::new(),
                        extension::context_extensions(&bad, false)?,
                    )
                })?
                .0;
        let before = epoch(&mut t.a, &gid)?;
        assert!(open(&mut t.a, &gid, &forged).is_err());
        assert!(open(&mut t.c, &gid, &forged).is_err());
        assert_eq!(epoch(&mut t.a, &gid)?, before);
        assert_eq!(epoch(&mut t.c, &gid)?, before);

        let mut good = current(&mut t.a, &gid)?;
        good.roles.insert(t.c.id.clone(), Role::Reader);
        let plan = Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: Some(good),
            own_name: None,
        };
        let valid = make_commit(&mut t.a, &gid, plan)?;
        let Opened::Commit(info) = open(&mut t.c, &gid, &valid)? else {
            panic!("expected commit");
        };
        assert!(info.committer == t.a.id);
        assert_eq!(info.new_state.roles.get(&t.c.id), Some(&Role::Reader));
        assert_eq!(epoch(&mut t.c, &gid)?, before + 1);
        let after = text(&mut t.a, &gid, b"after")?;
        assert!(matches!(open(&mut t.c, &gid, &after)?, Opened::Text(..)));
        Ok(())
    }

    #[test]
    fn a_commit_that_breaks_a_rule_is_refused_by_its_author() -> Result<()>
    {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut bad = current(&mut t.b, &gid)?;
        bad.roles.insert(t.c.id.clone(), Role::Admin);
        let plan = Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: Some(bad),
            own_name: None,
        };
        assert!(make_commit(&mut t.b, &gid, plan).is_err());
        Ok(())
    }

    #[test]
    fn a_leave_proposal_is_committed_by_another_member() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let id = t.c.id.clone();
        let proposal = t.c.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            leave(conn, &gid, &signer)
        })?;
        for member in [&mut t.a, &mut t.b] {
            let Opened::Leaving(who) = open(member, &gid, &proposal)?
            else {
                panic!("expected leaving");
            };
            assert!(who == t.c.id);
        }
        let id = t.b.id.clone();
        let committed = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            let found = commit_proposals(conn, &gid, &signer)?;
            crate::chat_crypto::merge_pending(conn, &gid)?;
            Ok(found.expect("a commit"))
        })?;
        assert!(committed.leaving.contains(&t.c.id));
        let Opened::Commit(info) =
            open(&mut t.a, &gid, &committed.commit)?
        else {
            panic!("expected commit");
        };
        assert_eq!(info.leaving, vec![t.c.id.clone()]);
        assert!(info.removed.is_empty());
        assert!(info.added.is_empty());
        assert!(!info.new_state.roles.contains_key(&t.c.id));
        let after = text(&mut t.a, &gid, b"after")?;
        assert!(matches!(open(&mut t.b, &gid, &after)?, Opened::Text(..)));
        Ok(())
    }

    #[test]
    fn a_removed_member_cannot_read_the_next_text() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut next = current(&mut t.a, &gid)?;
        next.roles.remove(&t.c.id);
        next.read = Fixed([9; 32]);
        let plan = Plan {
            adds: Vec::new(),
            removes: vec![t.c.id.clone()],
            remove_leaves: Vec::new(),
            state: Some(next),
            own_name: None,
        };
        let removal = make_commit(&mut t.a, &gid, plan)?;
        let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
            panic!("expected commit");
        };
        assert_eq!(info.removed, vec![t.c.id.clone()]);
        let _ = open(&mut t.c, &gid, &removal);
        let secret = text(&mut t.a, &gid, b"secret")?;
        assert!(matches!(
            open(&mut t.b, &gid, &secret)?,
            Opened::Text(..)
        ));
        assert!(open(&mut t.c, &gid, &secret).is_err());
        Ok(())
    }

    #[test]
    fn a_record_sealed_to_one_member_opens_only_for_it() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let to = t.b.id.clone();
        let sealed = t.a.vault.transaction(|conn| {
            seal_to_member(conn, &gid, &to, b"token")
        })?;
        let id = t.b.id.clone();
        let opened = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            open_from_group(conn, &gid, &signer, &sealed)
        })?;
        assert_eq!(opened, b"token");
        let id = t.c.id.clone();
        let refused = t.c.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            Ok(open_from_group(conn, &gid, &signer, &sealed).is_err())
        })?;
        assert!(refused);
        let mut changed = sealed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        let id = t.b.id.clone();
        let refused = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            Ok(open_from_group(conn, &gid, &signer, &changed).is_err())
        })?;
        assert!(refused);
        Ok(())
    }

    #[test]
    fn the_leaver_cannot_commit_its_own_leave() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let id = t.c.id.clone();
        let found = t.c.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            leave(conn, &gid, &signer)?;
            commit_proposals(conn, &gid, &signer)
        })?;
        assert!(found.is_none());
        Ok(())
    }

    #[test]
    fn a_commit_must_keep_the_context_extensions() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let same = current(&mut t.b, &gid)?;
        let id = t.b.id.clone();
        let forged = t
            .b
            .vault
            .transaction(|conn| {
                let signer = load_signer(conn, &id)?;
                let mut list: Vec<Extension> =
                    extension::context_extensions(&same, false)?
                        .iter()
                        .cloned()
                        .collect();
                list.push(Extension::ExternalSenders(Vec::new()));
                let extra = Extensions::from_vec(list)
                    .map_err(|_| anyhow::anyhow!("extensions"))?;
                unchecked_commit(conn, &gid, &signer, Vec::new(), extra)
            })?
            .0;
        assert!(open(&mut t.a, &gid, &forged).is_err());
        Ok(())
    }

    #[test]
    fn a_welcome_with_a_bad_title_is_refused() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
        let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
        let (package, b_id) = b.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            Ok((
                key_package(
                    conn,
                    &signer,
                    credential,
                    Extensions::empty(),
                )?,
                id,
            ))
        })?;
        let welcome = a.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            let mut state = invited(&id);
            state.title = "bad\u{1b}[2J".into();
            let gid = create_group(conn, &signer, credential, &state)?;
            let mut next = state.clone();
            next.roles.insert(b_id.clone(), Role::Member);
            next.invites[0].uses_left = 4;
            let provider = crate::mls::Provider::new(conn);
            let mut group = crate::chat_crypto::load(conn, &gid)?;
            let bundle = group
                .commit_builder()
                .propose_adds(vec![package.clone()])
                .propose_group_context_extensions(
                    extension::context_extensions(&next, false)?,
                )
                .map_err(|_| anyhow::anyhow!("proposal"))?
                .load_psks(provider.storage())
                .map_err(|_| anyhow::anyhow!("psks"))?
                .build(provider.rand(), provider.crypto(), &signer, |_| {
                    true
                })
                .map_err(|_| anyhow::anyhow!("build"))?
                .stage_commit(&provider)
                .map_err(|_| anyhow::anyhow!("stage"))?;
            Ok(bundle.into_messages().1.expect("welcome").to_bytes()?)
        })?;
        let joined = b.transaction(|conn| {
            Ok(join_group(conn, &welcome, &b_id, &b_id, None, &[])
                .is_err())
        })?;
        assert!(joined);
        Ok(())
    }

    #[test]
    fn a_welcome_for_another_group_keeps_the_stored_group() -> Result<()> {
        let mut t = trio()?;
        let (gid, welcome, id) =
            (t.gid.clone(), t.welcome.clone(), t.b.id.clone());
        let other = Fixed([1; 32]);
        t.b.vault.transaction(|conn| {
            let refused =
                join_group(conn, &welcome, &id, &id, Some(&other), &[]);
            assert!(refused.is_err());
            // The group of b is still there and works.
            crate::chat_crypto::load(conn, &gid)?;
            Ok(())
        })?;
        let body = text(&mut t.b, &gid, b"still here")?;
        assert!(matches!(open(&mut t.a, &gid, &body)?, Opened::Text(..)));
        Ok(())
    }

    #[test]
    fn a_text_from_the_last_epoch_opens_after_a_commit() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let early = text(&mut t.b, &gid, b"early")?;
        let mut next = current(&mut t.a, &gid)?;
        next.title = "renamed".into();
        let plan = Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: Some(next),
            own_name: None,
        };
        let change = make_commit(&mut t.a, &gid, plan)?;
        assert!(matches!(
            open(&mut t.c, &gid, &change)?,
            Opened::Commit(_)
        ));
        assert!(matches!(open(&mut t.c, &gid, &early)?, Opened::Text(..)));
        Ok(())
    }

    fn empty() -> Plan {
        Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: None,
            own_name: None,
        }
    }

    /// A new vault with a leaf key and a key package that `root` links
    /// to itself in the group. With `bad`, the link signature is wrong.
    fn new_device(
        root: &mut Member,
        gid: &[u8],
        bad: bool,
    ) -> Result<(Member, KeyPackage)> {
        let home = tempfile::tempdir()?;
        let mut vault = Vault::create(&home.path().join("d"), PASSWORD)?;
        let root_id = root.id.clone();
        let root_signer =
            root.vault.transaction(|conn| load_signer(conn, &root_id))?;
        let (id, package) = vault.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            let mut link = sign_link(&root_signer, gid, &id)?;
            if bad {
                let mut bytes = link.signature.data().to_vec();
                bytes[0] ^= 1;
                link.signature = Blob::new(bytes)?;
            }
            let extensions =
                extension::member_extensions(None, Some(&link))?;
            let package =
                key_package(conn, &signer, credential, extensions)?;
            Ok((id, package))
        })?;
        Ok((Member { vault, id, _home: Some(home) }, package))
    }

    /// Adds a device of `member` and joins it. Also returns the commit
    /// that the other leaves must open.
    fn device_of(
        member: &mut Member,
        gid: &[u8],
    ) -> Result<(Member, Vec<u8>)> {
        let (mut device, package) = new_device(member, gid, false)?;
        let id = member.id.clone();
        let committed = member.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            let plan = Plan { adds: vec![package], ..empty() };
            let committed = commit(conn, gid, &signer, plan)?;
            crate::chat_crypto::merge_pending(conn, gid)?;
            Ok(committed)
        })?;
        let welcome = committed.welcome.expect("welcome");
        let expected = Fixed(gid.try_into()?);
        let leaf = device.id.clone();
        device.vault.transaction(|conn| {
            join_group(conn, &welcome, &leaf, &id, Some(&expected), &[])
        })?;
        Ok((device, committed.commit))
    }

    fn merge_all(
        members: Vec<&mut Member>,
        gid: &[u8],
        bytes: &[u8],
    ) -> Result<()> {
        for member in members {
            let opened = open(member, gid, bytes)?;
            assert!(matches!(opened, Opened::Commit(_)));
        }
        Ok(())
    }

    fn leaves(member: &mut Member, gid: &[u8]) -> Result<usize> {
        member.vault.transaction(|conn| {
            Ok(crate::chat_crypto::load(conn, gid)?.members().count())
        })
    }

    /// A key package of a new person. With `old`, it is from a client
    /// from before devices: its leaf does not list `im.device.v1`.
    fn new_package(
        old: bool,
    ) -> Result<(tempfile::TempDir, MemberId, KeyPackage)> {
        let home = tempfile::tempdir()?;
        let mut vault = Vault::create(&home.path().join("n"), PASSWORD)?;
        let (id, package) = vault.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            if !old {
                let none = Extensions::empty();
                let package =
                    key_package(conn, &signer, credential, none)?;
                return Ok((id, package));
            }
            let capabilities = Capabilities::new(
                None,
                None,
                Some(&[
                    ExtensionType::Unknown(extension::EXTENSION_TYPE),
                    ExtensionType::Unknown(
                        extension::MEMBER_EXTENSION_TYPE,
                    ),
                ]),
                None,
                None,
            );
            let package = KeyPackage::builder()
                .leaf_node_capabilities(capabilities)
                .build(SUITE, &Provider::new(conn), &signer, credential)?
                .key_package()
                .clone();
            Ok((id, package))
        })?;
        Ok((home, id, package))
    }

    #[test]
    fn a_text_from_a_device_opens_as_its_root() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut a2, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
        let hello = text(&mut a2, &gid, b"from a2")?;
        let Opened::Text(body, from) = open(&mut t.b, &gid, &hello)?
        else {
            panic!("expected text");
        };
        assert_eq!(body, b"from a2");
        assert!(from == t.a.id);
        Ok(())
    }

    #[test]
    fn a_device_reads_texts_of_others() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut a2, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
        let hello = text(&mut t.b, &gid, b"from bob")?;
        let Opened::Text(body, from) = open(&mut a2, &gid, &hello)? else {
            panic!("expected text");
        };
        assert_eq!(body, b"from bob");
        assert!(from == t.b.id);
        Ok(())
    }

    #[test]
    fn a_reader_adds_its_own_device() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut next = current(&mut t.a, &gid)?;
        next.roles.insert(t.c.id.clone(), Role::Reader);
        let plan = Plan { state: Some(next), ..empty() };
        let demoted = make_commit(&mut t.a, &gid, plan)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &demoted)?;
        let (_c2, added) = device_of(&mut t.c, &gid)?;
        for member in [&mut t.a, &mut t.b] {
            let Opened::Commit(info) = open(member, &gid, &added)? else {
                panic!("expected commit");
            };
            assert!(info.committer == t.c.id);
            assert!(info.added.is_empty());
            assert_eq!(info.devices.len(), 1);
        }
        assert_eq!(leaves(&mut t.a, &gid)?, 4);
        Ok(())
    }

    #[test]
    fn a_device_with_a_link_to_another_root_is_refused() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (_device, package) = new_device(&mut t.a, &gid, false)?;
        let plan = Plan { adds: vec![package.clone()], ..empty() };
        assert!(make_commit(&mut t.b, &gid, plan).is_err());
        let state = current(&mut t.b, &gid)?;
        let id = t.b.id.clone();
        let forged = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            unchecked_commit(
                conn,
                &gid,
                &signer,
                vec![package],
                extension::context_extensions(&state, true)?,
            )
        })?;
        let before = epoch(&mut t.a, &gid)?;
        assert!(open(&mut t.a, &gid, &forged.0).is_err());
        assert!(open(&mut t.c, &gid, &forged.0).is_err());
        assert_eq!(epoch(&mut t.a, &gid)?, before);
        assert_eq!(epoch(&mut t.c, &gid)?, before);
        Ok(())
    }

    #[test]
    fn a_bad_link_in_a_welcome_is_refused() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut device, package) = new_device(&mut t.a, &gid, true)?;
        let plan = Plan { adds: vec![package.clone()], ..empty() };
        assert!(make_commit(&mut t.a, &gid, plan).is_err());
        let state = current(&mut t.a, &gid)?;
        let id = t.a.id.clone();
        let (forged, welcome) = t.a.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            unchecked_commit(
                conn,
                &gid,
                &signer,
                vec![package],
                extension::context_extensions(&state, true)?,
            )
        })?;
        let before = epoch(&mut t.b, &gid)?;
        assert!(open(&mut t.b, &gid, &forged).is_err());
        assert_eq!(epoch(&mut t.b, &gid)?, before);
        let welcome = welcome.expect("welcome");
        let expected = Fixed(gid.as_slice().try_into()?);
        let leaf = device.id.clone();
        let refused = device.vault.transaction(|conn| {
            let joined = join_group(
                conn,
                &welcome,
                &leaf,
                &id,
                Some(&expected),
                &[],
            );
            let stored = MlsGroup::load(
                Provider::new(conn).storage(),
                &GroupId::from_slice(&gid),
            )?;
            Ok(joined.is_err() && stored.is_none())
        })?;
        assert!(refused);
        Ok(())
    }

    #[test]
    fn removing_a_person_removes_all_its_leaves() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut b2, added) = device_of(&mut t.b, &gid)?;
        merge_all(vec![&mut t.a, &mut t.c], &gid, &added)?;
        let (mut b3, added) = device_of(&mut t.b, &gid)?;
        merge_all(vec![&mut t.a, &mut t.c, &mut b2], &gid, &added)?;
        assert_eq!(leaves(&mut t.a, &gid)?, 5);
        let mut next = current(&mut t.a, &gid)?;
        next.roles.remove(&t.b.id);
        let plan = Plan {
            removes: vec![t.b.id.clone()],
            state: Some(next),
            ..empty()
        };
        let removal = make_commit(&mut t.a, &gid, plan)?;
        let Opened::Commit(info) = open(&mut t.c, &gid, &removal)? else {
            panic!("expected commit");
        };
        assert_eq!(info.removed, vec![t.b.id.clone()]);
        assert!(info.devices.is_empty());
        assert!(!info.new_state.roles.contains_key(&t.b.id));
        assert_eq!(leaves(&mut t.c, &gid)?, 2);
        let _ = open(&mut b3, &gid, &removal);
        let secret = text(&mut t.a, &gid, b"secret")?;
        assert!(open(&mut b3, &gid, &secret).is_err());
        Ok(())
    }

    #[test]
    fn a_device_removes_another_own_device() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut a2, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
        let (a3, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c, &mut a2], &gid, &added)?;
        let plan = Plan { remove_leaves: vec![a3.id.clone()], ..empty() };
        let removal = make_commit(&mut a2, &gid, plan)?;
        let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
            panic!("expected commit");
        };
        assert!(info.committer == t.a.id);
        assert!(info.removed.is_empty() && info.leaving.is_empty());
        assert_eq!(
            info.devices,
            vec![DeviceChange {
                root: t.a.id.clone(),
                added: false,
                own_proposal: false,
            }]
        );
        merge_all(vec![&mut t.a, &mut t.c], &gid, &removal)?;
        assert_eq!(leaves(&mut t.b, &gid)?, 4);
        Ok(())
    }

    fn rename(
        member: &mut Member,
        gid: &[u8],
        name: &str,
    ) -> Result<Vec<u8>> {
        let plan = Plan { own_name: Some(Some(name.into())), ..empty() };
        make_commit(member, gid, plan)
    }

    /// Alice with the name "anna" on her root leaf and on a2; then a2
    /// removes the root leaf. All have merged; returns a2.
    fn root_leaf_gone(t: &mut Trio) -> Result<Member> {
        let gid = t.gid.clone();
        let (mut a2, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
        let named = rename(&mut t.a, &gid, "anna")?;
        merge_all(vec![&mut t.b, &mut t.c, &mut a2], &gid, &named)?;
        let named = rename(&mut a2, &gid, "anna")?;
        merge_all(vec![&mut t.a, &mut t.b, &mut t.c], &gid, &named)?;
        let names = t.b.vault.transaction(|conn| own_names(conn, &gid))?;
        assert_eq!(names, [(t.a.id.clone(), "anna".to_owned())]);
        let plan = Plan { remove_leaves: vec![t.a.id.clone()], ..empty() };
        let removal = make_commit(&mut a2, &gid, plan)?;
        let Opened::Commit(info) = open(&mut t.b, &gid, &removal)? else {
            panic!("expected commit");
        };
        assert_eq!(info.new_state.roles.get(&t.a.id), Some(&Role::Owner));
        assert!(info.removed.is_empty());
        merge_all(vec![&mut t.c], &gid, &removal)?;
        Ok(a2)
    }

    #[test]
    fn a_device_stays_when_its_root_leaf_goes() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut a2 = root_leaf_gone(&mut t)?;
        let hello = text(&mut a2, &gid, b"still alice")?;
        let Opened::Text(_, from) = open(&mut t.b, &gid, &hello)? else {
            panic!("expected text");
        };
        assert!(from == t.a.id);
        let names = t.b.vault.transaction(|conn| own_names(conn, &gid))?;
        assert_eq!(names, [(t.a.id.clone(), "anna".to_owned())]);
        Ok(())
    }

    #[test]
    fn a_record_seals_to_a_root_whose_leaf_went() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        root_leaf_gone(&mut t)?;
        let to = t.a.id.clone();
        let sealed = t
            .b
            .vault
            .transaction(|conn| seal_to_member(conn, &gid, &to, b"token"));
        assert!(sealed.is_ok());
        Ok(())
    }

    #[test]
    fn a_leave_of_one_device_keeps_the_person() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let (mut a2, added) = device_of(&mut t.a, &gid)?;
        merge_all(vec![&mut t.b, &mut t.c], &gid, &added)?;
        let id = a2.id.clone();
        let proposal = a2.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            leave(conn, &gid, &signer)
        })?;
        let alice = t.a.id.clone();
        for member in [&mut t.a, &mut t.b, &mut t.c] {
            let Opened::Leaving(who) = open(member, &gid, &proposal)?
            else {
                panic!("expected leaving");
            };
            assert!(who == alice);
        }
        let id = t.b.id.clone();
        let committed = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            let found = commit_proposals(conn, &gid, &signer)?;
            crate::chat_crypto::merge_pending(conn, &gid)?;
            Ok(found.expect("a commit"))
        })?;
        assert!(committed.leaving.is_empty());
        for member in [&mut t.a, &mut t.c] {
            let Opened::Commit(info) =
                open(member, &gid, &committed.commit)?
            else {
                panic!("expected commit");
            };
            assert!(info.leaving.is_empty() && info.removed.is_empty());
            assert_eq!(
                info.devices,
                vec![DeviceChange {
                    root: alice.clone(),
                    added: false,
                    own_proposal: true,
                }]
            );
            assert_eq!(
                info.new_state.roles.get(&alice),
                Some(&Role::Owner)
            );
        }
        assert_eq!(leaves(&mut t.c, &gid)?, 3);
        let hello = text(&mut t.a, &gid, b"still here")?;
        assert!(matches!(open(&mut t.b, &gid, &hello)?, Opened::Text(..)));
        Ok(())
    }

    #[test]
    fn a_sixth_device_is_refused_by_its_author() -> Result<()> {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let mut devices = Vec::new();
        let mut packages = Vec::new();
        for _ in 0..4 {
            let (device, package) = new_device(&mut t.a, &gid, false)?;
            devices.push(device);
            packages.push(package);
        }
        let plan = Plan { adds: packages, ..empty() };
        make_commit(&mut t.a, &gid, plan)?;
        assert_eq!(leaves(&mut t.a, &gid)?, 7);
        let (_sixth, package) = new_device(&mut t.a, &gid, false)?;
        let plan = Plan { adds: vec![package], ..empty() };
        let error = make_commit(&mut t.a, &gid, plan).err().expect("err");
        assert!(matches!(
            error.downcast_ref::<RuleBroken>(),
            Some(RuleBroken(RuleError::Devices))
        ));
        Ok(())
    }

    #[test]
    fn an_old_key_package_is_refused_after_the_first_device() -> Result<()>
    {
        let mut t = trio()?;
        let gid = t.gid.clone();
        let invite = |t: &mut Trio, id: &MemberId| -> Result<GroupState> {
            let mut next = current(&mut t.a, &gid)?;
            next.roles.insert(id.clone(), Role::Member);
            next.invites[0].uses_left -= 1;
            Ok(next)
        };
        let (_a2, _) = device_of(&mut t.a, &gid)?;
        let (_old_home, old_id, old) = new_package(true)?;
        let next = invite(&mut t, &old_id)?;
        let plan = Plan { adds: vec![old], state: Some(next), ..empty() };
        let error = make_commit(&mut t.a, &gid, plan).err().expect("err");
        assert!(error.downcast_ref::<RuleBroken>().is_none());
        // The same add with a package of a current client works.
        let (_new_home, new_id, new) = new_package(false)?;
        let next = invite(&mut t, &new_id)?;
        let plan = Plan { adds: vec![new], state: Some(next), ..empty() };
        make_commit(&mut t.a, &gid, plan)?;
        Ok(())
    }
}
