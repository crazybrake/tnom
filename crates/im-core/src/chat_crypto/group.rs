//! MLS for groups: commits with adds, removals, and a new group state;
//! leave proposals; and records sealed to one member.

use super::bring_back::{judge_return, links_after, roots};
use super::{
    group_links, invalid, keeps_link, leaf_change, leaf_of, leaf_roots,
    load, member_key, parse, pinned, sender_root, welcome_error, SUITE,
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
use openmls::{framing::errors::MessageDecryptionError, prelude::*};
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
    /// The person that came back by a return in this commit.
    pub returned: Option<MemberId>,
    pub new_state: GroupState,
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Opened {
    /// The text, the root of its sender, and the leaf of the device.
    Text(Vec<u8>, MemberId, MemberId),
    Commit(Box<CommitInfo>),
    Leaving(MemberId),
}

pub(super) fn member_id(member: &Member) -> Result<MemberId> {
    Ok(MemberId(member_key(&member.credential, &member.signature_key)?))
}

pub(super) fn package_id(package: &KeyPackage) -> Result<MemberId> {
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

/// The group has a device: each leaf must list `im.device.v1`.
pub(super) fn devices_on(group: &MlsGroup) -> bool {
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
    revision: u64,
) -> Result<Extensions<LeafNode>> {
    let mut extensions =
        extension::member_extensions_at(name, None, Some(revision))?;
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

/// Whether `sender` proposes the removal of a leaf of its own root.
/// The roots come from the verified links of the leaves, so a person
/// cannot name a leaf of another person.
fn own_remove(
    roots: &BTreeMap<MemberId, MemberId>,
    members: &[Member],
    sender: &Sender,
    removed: LeafNodeIndex,
) -> Result<bool> {
    let author = member_id(pinned(members, sender)?)?;
    let target = members
        .iter()
        .find(|member| member.index == removed)
        .ok_or_else(invalid)?;
    let target = member_id(target)?;
    Ok(roots
        .get(&author)
        .is_some_and(|root| roots.get(&target) == Some(root)))
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static ONLY_FIRST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Makes the commits of this thread take only the first waiting leave
/// proposal, as a manager that read the log in the middle would.
#[cfg(feature = "test-hooks")]
pub(crate) fn only_first_leave(on: bool) {
    ONLY_FIRST.with(|flag| flag.set(on));
}

/// Leaves whose own remove proposal waits in the proposal store and can
/// go into a commit. A leaf of a person may propose the removal of any
/// leaf of the same person. The owner cannot leave while others stay,
/// so the proposals of the last leaves of the owner are never
/// committed.
fn leaving_members(
    group: &MlsGroup,
    roots: &BTreeMap<MemberId, MemberId>,
    old: &GroupState,
    removing: &BTreeSet<MemberId>,
) -> Result<BTreeSet<MemberId>> {
    let members: Vec<_> = group.members().collect();
    let mut order = Vec::new();
    #[cfg(feature = "test-hooks")]
    let mut own_author = BTreeSet::new();
    for queued in group.pending_proposals() {
        let Proposal::Remove(remove) = queued.proposal() else {
            continue;
        };
        // The author cannot commit the removal of its own leaf.
        if remove.removed() == group.own_leaf_index()
            || !own_remove(
                roots,
                &members,
                queued.sender(),
                remove.removed(),
            )?
        {
            continue;
        }
        let target = members
            .iter()
            .find(|member| member.index == remove.removed())
            .ok_or_else(invalid)?;
        let leaf = member_id(target)?;
        #[cfg(feature = "test-hooks")]
        if queued.sender() == &Sender::Member(remove.removed()) {
            own_author.insert(leaf.clone());
        }
        if !removing.contains(&leaf) && !order.contains(&leaf) {
            order.push(leaf);
        }
    }
    // The store has no fixed order. The log has the leave of the
    // leaf itself first, so the hook takes that one.
    #[cfg(feature = "test-hooks")]
    if ONLY_FIRST.with(std::cell::Cell::get) {
        order.sort_by_key(|leaf| !own_author.contains(leaf));
        order.truncate(1);
    }
    let mut found: BTreeSet<MemberId> = order.into_iter().collect();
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
/// A welcome with the tree that is over `inline` bytes is made again
/// with no tree, and `Committed::tree` then holds the tree of the new
/// epoch, for the joiner to get apart.
pub(crate) fn commit(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    plan: Plan,
    inline: usize,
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
        let link = device::link_of(package.leaf_node(), gid)
            .map_err(|_| invalid())?;
        // Only `bring_back` makes a commit with a return link.
        ensure!(!link.returns, RuleBroken(RuleError::Return));
        let old = after.insert(package_id(package)?, link.root);
        ensure!(old.is_none(), invalid());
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
    let next_extensions = match &plan.own_name {
        Some(name) => {
            let revision = group
                .epoch()
                .as_u64()
                .checked_add(1)
                .ok_or_else(invalid)?;
            Some(own_extensions(&group, name.as_deref(), revision)?)
        }
        None => {
            let own =
                group.own_leaf_node().and_then(extension::own_name_record);
            name_records_of(&group)?
                .into_iter()
                .find(|(root, _, _)| root == &committer)
                .filter(|(_, name, revision)| {
                    *revision > 0
                        && own.as_ref() != Some(&(name.clone(), *revision))
                })
                .map(|(_, name, revision)| {
                    own_extensions(&group, name.as_deref(), revision)
                })
                .transpose()?
        }
    };
    let renamed = next_extensions.as_ref().is_some_and(|next| {
        next.unknown(extension::MEMBER_EXTENSION_TYPE)
            .map(|found| found.0.clone())
            != current
    });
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
        returned: None,
    })
    .map_err(RuleBroken)?;
    let parameters = next_extensions.map(|extensions| {
        LeafNodeParameters::builder()
            .with_extensions(extensions)
            .with_capabilities(extension::capabilities())
            .build()
    });
    // The first device makes MLS refuse key packages of old clients.
    let was = devices_on(&group);
    let devices = was || roster.devices.iter().any(|change| change.added);
    let extensions = if new != old || devices != was {
        Some(extension::context_extensions(&new, devices)?)
    } else {
        None
    };
    let staging = Staging {
        adds: plan.adds,
        removals,
        parameters,
        extensions,
        before: &before,
        members: &members,
        leaving_leaves: &leaving_leaves,
    };
    let bundle = staging.stage(&mut group, &provider, signer)?;
    let (mut commit, mut welcome, _) = bundle.into_messages();
    let mut tree = None;
    if welcome.as_ref().is_some_and(|w| w.tls_serialized_len() > inline) {
        // Again with no tree: the tree goes apart.
        group
            .clear_pending_commit(provider.storage())
            .map_err(|_| anyhow!("commit staging failed"))?;
        let with_tree = group.configuration().clone();
        group.set_configuration(
            provider.storage(),
            &super::join_config(false),
        )?;
        let staged = staging.stage(&mut group, &provider, signer);
        group.set_configuration(provider.storage(), &with_tree)?;
        (commit, welcome, _) = staged?.into_messages();
        tree = Some(pending_tree(&group, &provider)?);
    }
    let commit = commit.to_bytes()?;
    let welcome = welcome.map(|welcome| welcome.to_bytes()).transpose()?;
    ensure!(
        commit.len() <= MAX_ENVELOPE
            && welcome.as_ref().is_none_or(|w| w.len() <= MAX_ENVELOPE),
        "commit exceeds envelope limit"
    );
    Ok(Committed { commit, welcome, tree, leaving: roster.leaving })
}

/// The tree of the epoch that the pending commit makes.
pub(super) fn pending_tree(
    group: &MlsGroup,
    provider: &Provider,
) -> Result<Vec<u8>> {
    let pending = group.pending_commit().ok_or_else(invalid)?;
    let next = pending
        .export_ratchet_tree(
            provider.crypto(),
            group.export_ratchet_tree(),
        )
        .map_err(|_| invalid())?
        .ok_or_else(invalid)?;
    Ok(next.tls_serialize_detached()?)
}

/// The parts of a commit, so that it can be made a second time.
struct Staging<'a> {
    adds: Vec<KeyPackage>,
    removals: Vec<LeafNodeIndex>,
    parameters: Option<LeafNodeParameters>,
    extensions: Option<Extensions<GroupContext>>,
    before: &'a BTreeMap<MemberId, MemberId>,
    members: &'a [Member],
    leaving_leaves: &'a [LeafNodeIndex],
}

impl Staging<'_> {
    fn stage(
        &self,
        group: &mut MlsGroup,
        provider: &Provider,
        signer: &SignatureKeyPair,
    ) -> Result<CommitMessageBundle> {
        let mut builder = group
            .commit_builder()
            .propose_adds(self.adds.clone())
            .propose_removals(self.removals.clone());
        if let Some(parameters) = &self.parameters {
            builder = builder
                .force_self_update(true)
                .leaf_node_parameters(parameters.clone());
        }
        if let Some(extensions) = &self.extensions {
            builder = builder
                .propose_group_context_extensions(extensions.clone())
                .map_err(|_| invalid())?;
        }
        // Each leaf goes once, also when two leaves proposed its removal.
        let mut taken: Vec<LeafNodeIndex> = Vec::new();
        builder
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .build(provider.rand(), provider.crypto(), signer, |queued| {
                if queued.proposal_or_ref_type()
                    == ProposalOrRefType::Proposal
                {
                    return true;
                }
                match queued.proposal() {
                    Proposal::Remove(remove) => {
                        let index = remove.removed();
                        let own = own_remove(
                            self.before,
                            self.members,
                            queued.sender(),
                            index,
                        );
                        if own.unwrap_or(false)
                            && self.leaving_leaves.contains(&index)
                            && !taken.contains(&index)
                        {
                            taken.push(index);
                            return true;
                        }
                        false
                    }
                    _ => false,
                }
            })
            .map_err(|_| invalid())?
            .stage_commit(provider)
            .map_err(|_| anyhow!("commit staging failed"))
    }
}

/// An own commit, its welcome, and the members it removes by their own
/// leave proposals. The committer cannot learn these from the rotation
/// of tokens, because a member with no token leaves with no rotation.
pub(crate) struct Committed {
    pub commit: Vec<u8>,
    pub welcome: Option<Vec<u8>>,
    /// The tree of the new epoch when the welcome left it out.
    pub tree: Option<Vec<u8>>,
    pub leaving: Vec<MemberId>,
}

/// The latest name per root, including explicit removals on a device.
pub(crate) fn own_names(
    conn: &Connection,
    gid: &[u8],
) -> Result<Vec<(MemberId, String)>> {
    Ok(name_records(conn, gid)?
        .into_iter()
        .filter_map(|(id, name, _)| name.map(|name| (id, name)))
        .collect())
}

/// A same-value save can repair an experimental, unreadable record.
pub(crate) fn own_name_legacy_matches(
    conn: &Connection,
    gid: &[u8],
    name: Option<&str>,
) -> Result<bool> {
    let group = load(conn, gid)?;
    Ok(group.own_leaf_node().is_some_and(|leaf| {
        extension::own_name_legacy_matches(leaf, name)
    }))
}

/// Preserve the current name revision when another own device joins.
pub(crate) fn own_name_revision(
    conn: &Connection,
    gid: &[u8],
    root: &MemberId,
) -> Result<Option<u64>> {
    Ok(name_records(conn, gid)?
        .into_iter()
        .find(|(id, _, _)| id == root)
        .and_then(|(_, _, revision)| (revision > 0).then_some(revision)))
}

fn name_records(
    conn: &Connection,
    gid: &[u8],
) -> Result<Vec<(MemberId, Option<String>, u64)>> {
    let group = load(conn, gid)?;
    name_records_of(&group)
}

fn name_records_of(
    group: &MlsGroup,
) -> Result<Vec<(MemberId, Option<String>, u64)>> {
    let roots = leaf_roots(group)?;
    let mut names: Vec<(MemberId, Option<String>, u64)> = Vec::new();
    for member in group.members() {
        let name = group
            .public_group()
            .leaf(member.index)
            .and_then(extension::own_name_record);
        let root = roots.get(&member_id(&member)?).ok_or_else(invalid)?;
        let Some((name, revision)) = name else { continue };
        if revision > group.epoch().as_u64() {
            continue;
        }
        if let Some(current) =
            names.iter_mut().find(|(id, _, _)| id == root)
        {
            if revision > current.2 {
                *current = (root.clone(), name, revision);
            }
        } else {
            names.push((root.clone(), name, revision));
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
    Ok(Some(commit(conn, gid, signer, plan, usize::MAX)?))
}

/// Updates the capabilities of the own leaf in a group.
pub(crate) fn update_group_capabilities(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Vec<u8>> {
    let group = load(conn, gid)?;
    group_state(&group)?;
    super::capabilities_commit(conn, group, signer)
}

/// A proposal that removes the sender from the group.
#[cfg(test)]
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

/// The proposals that remove the whole person of the signer: one for
/// each leaf of its root. The own leaf goes first, so that a commit of
/// only a part still leaves the other, living leaves to try again.
pub(crate) fn leave_all(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Vec<Vec<u8>>> {
    leave_missing(conn, gid, signer, false)
}

/// The proposals for each leaf of the own root that has none waiting
/// in this epoch. With `skip_waiting`, a leaf that already has one
/// is not proposed again.
fn leave_missing(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    skip_waiting: bool,
) -> Result<Vec<Vec<u8>>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    group_state(&group)?;
    let roots = leaf_roots(&group)?;
    let members: Vec<_> = group.members().collect();
    let own = group.own_leaf_index();
    let own_root = roots
        .get(&member_id(pinned(&members, &Sender::Member(own))?)?)
        .ok_or_else(invalid)?;
    let waiting: Vec<LeafNodeIndex> = group
        .pending_proposals()
        .filter_map(|queued| match queued.proposal() {
            Proposal::Remove(remove) if skip_waiting => {
                Some(remove.removed())
            }
            _ => None,
        })
        .collect();
    let mut mine = Vec::new();
    for member in &members {
        if member.index != own
            && !waiting.contains(&member.index)
            && roots.get(&member_id(member)?) == Some(own_root)
        {
            mine.push(member.index);
        }
    }
    let mut messages = Vec::new();
    if !waiting.contains(&own) {
        let first = group
            .leave_group(&provider, signer)
            .map_err(|_| anyhow!("leave failed"))?;
        messages.push(first.to_bytes()?);
    }
    for index in mine {
        let (message, _) = group
            .propose_remove_member(&provider, signer, index)
            .map_err(|_| anyhow!("leave failed"))?;
        messages.push(message.to_bytes()?);
    }
    ensure!(
        messages.iter().all(|m| m.len() <= MAX_ENVELOPE),
        "proposal exceeds limit"
    );
    Ok(messages)
}

/// What a leaf that must leave does next.
pub(crate) enum Departure {
    /// The leaf is not in the group any more.
    Gone,
    /// Every leaf of the person has a proposal in this epoch.
    Waiting,
    /// The proposals to send.
    Propose(Vec<Vec<u8>>),
}

/// The step of a device that left as a person: it proposes the removal
/// of each own leaf that has no proposal in the epoch. A lost epoch
/// then cannot keep a leaf of the person in the group.
pub(crate) fn departure(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
) -> Result<Departure> {
    let group = load(conn, gid)?;
    group_state(&group)?;
    let own = group.own_leaf_index();
    if !group.members().any(|member| member.index == own) {
        return Ok(Departure::Gone);
    }
    drop(group);
    let messages = leave_missing(conn, gid, signer, true)?;
    if messages.is_empty() {
        return Ok(Departure::Waiting);
    }
    Ok(Departure::Propose(messages))
}

/// The epoch of the stored group.
pub(crate) fn epoch(conn: &Connection, gid: &[u8]) -> Result<u64> {
    Ok(load(conn, gid)?.epoch().as_u64())
}

pub(super) fn process_error(
    error: ProcessMessageError<rusqlite::Error>,
) -> anyhow::Error {
    match error {
        ProcessMessageError::StorageError(error) => error.into(),
        ProcessMessageError::ValidationError(
            ValidationError::UnableToDecrypt(
                MessageDecryptionError::AeadError,
            ),
        ) => super::OtherKeys.into(),
        _ => invalid(),
    }
}

/// Opens one group record. A commit is merged only when it keeps the
/// group rules; else the group stays in its epoch. With `detect_loss`, a
/// commit that takes the own leaf while the own person stays is not
/// merged: it gives `SelfRemoved`. A valid return of the own person that
/// takes the own leaf always gives `ReplacedByReturn`.
pub(crate) fn open_group(
    conn: &Connection,
    gid: &[u8],
    ciphertext: &[u8],
    detect_loss: bool,
) -> Result<Opened> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    ensure!(group.ciphersuite() == SUITE, "invalid group");
    let old = group_state(&group)?;
    let members: Vec<_> = group.members().collect();
    let message = parse(ciphertext)?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice() != gid {
        return Err(invalid());
    }
    // Only a commit changes the tree, so only a commit needs all roots.
    let before = if matches!(message.content_type(), ContentType::Commit) {
        Some(group_links(&group)?)
    } else {
        None
    };
    if message.epoch().as_u64() > group.epoch().as_u64() {
        return Err(super::PendingEpoch.into());
    }
    let processed = group
        .process_message(&provider, message)
        .map_err(process_error)?;
    let sender = pinned(&members, processed.sender())?;
    // A device sends as its root.
    let from = sender_root(&group, sender)?;
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            let leaf = super::leaf_of(sender)?;
            Ok(Opened::Text(message.into_bytes(), from, leaf))
        }
        ProcessedMessageContent::ProposalMessage(proposal) => {
            let Proposal::Remove(remove) = proposal.proposal() else {
                return Err(invalid());
            };
            let roots = leaf_roots(&group)?;
            if !own_remove(
                &roots,
                &members,
                proposal.sender(),
                remove.removed(),
            )? {
                return Err(invalid());
            }
            group
                .store_pending_proposal(provider.storage(), *proposal)
                .map_err(anyhow::Error::from)?;
            Ok(Opened::Leaving(from))
        }
        ProcessedMessageContent::StagedCommitMessage(staged) => {
            let links = before.ok_or_else(invalid)?;
            let next = links_after(&group, &links, &staged)?;
            let back =
                judge_return(&group, &links, &next, sender.index, &staged)
                    .map_err(|_| invalid())?;
            if let Some(back) = back {
                if staged.self_removed() {
                    return Err(super::ReplacedByReturn(back.leaf).into());
                }
                group.merge_staged_commit(&provider, *staged)?;
                return Ok(Opened::Commit(Box::new(CommitInfo {
                    committer: from,
                    added: Vec::new(),
                    removed: Vec::new(),
                    leaving: Vec::new(),
                    devices: back.devices,
                    returned: Some(back.root),
                    new_state: old,
                })));
            }
            let before = roots(&links);
            let mut after = roots(&next);
            let mut proposed = BTreeSet::new();
            for queued in staged.queued_proposals() {
                match queued.proposal() {
                    Proposal::Add(_) => {}
                    Proposal::Remove(remove) => {
                        let target = members
                            .iter()
                            .find(|member| {
                                member.index == remove.removed()
                            })
                            .ok_or_else(invalid)?;
                        let leaf = member_id(target)?;
                        let by_ref = queued.proposal_or_ref_type()
                            == ProposalOrRefType::Reference;
                        if by_ref
                            && own_remove(
                                &before,
                                &members,
                                queued.sender(),
                                remove.removed(),
                            )?
                        {
                            proposed.insert(leaf);
                        } else if queued.sender()
                            != &Sender::Member(sender.index)
                        {
                            return Err(invalid());
                        }
                    }
                    Proposal::GroupContextExtensions(_) => {}
                    _ => return Err(invalid()),
                }
            }
            let old_leaf = group.public_group().leaf(sender.index);
            // Each person may give its leaf the capabilities of this
            // version, also with no right.
            let capabilities = old_leaf
                .is_some_and(|old| super::capabilities_only(old, &staged));
            // Each person may give its leaf a new key with a link to
            // its root. It is a device change of that root.
            let rekey = old_leaf
                .is_some_and(|old| super::is_rekey(old, &staged, gid));
            if rekey {
                super::apply_rekey(&mut after, sender, &staged)?;
            }
            let mut renamed = false;
            if let Some(leaf) = staged.update_path_leaf_node() {
                if !rekey {
                    leaf_change(leaf, sender)?;
                }
                let link = links.get(&leaf_of(sender)?);
                ensure!(keeps_link(link, leaf, gid, rekey), invalid());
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
            if !capabilities {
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
                    // `judge_return` found no return link
                    returned: None,
                })
                .map_err(|_| invalid())?;
            }
            if detect_loss && staged.self_removed() {
                let own = group.own_leaf_index();
                let own =
                    members.iter().find(|member| member.index == own);
                let root = match own {
                    Some(member) => before.get(&member_id(member)?),
                    None => None,
                };
                if root
                    .is_some_and(|root| new_state.roles.contains_key(root))
                {
                    return Err(super::SelfRemoved.into());
                }
            }
            group.merge_staged_commit(&provider, *staged)?;
            Ok(Opened::Commit(Box::new(CommitInfo {
                committer: from,
                added: roster.added,
                removed: roster.removed,
                leaving: roster.leaving,
                // A rekey keeps the devices of the person.
                devices: if rekey { Vec::new() } else { roster.devices },
                returned: None,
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

/// What a welcome gives.
pub(crate) struct JoinedGroup {
    pub gid: Vec<u8>,
    pub state: GroupState,
    /// The person that made the welcome: the signer of the group info.
    pub maker: MemberId,
}

/// Joins a group from a welcome. The new leaf must be `own_leaf`, and
/// its root `own_root` must be in the roles of the group state. The
/// group must have the `expected` ID of the code. A stored group with
/// that ID that no chat in `active` uses is from an earlier membership
/// (a leave or a removal), so it is deleted first. With no expected ID
/// (a join from before codes named the group), stored state is never
/// replaced.
pub(crate) fn join_as(
    conn: &Connection,
    bytes: &[u8],
    tree: Option<&[u8]>,
    own_leaf: &MemberId,
    own_root: &MemberId,
    expected: Option<&Token>,
    active: &[Vec<u8>],
) -> Result<JoinedGroup> {
    let provider = Provider::new(conn);
    // A member that joined adds others too.
    let processed = ProcessedWelcome::new_from_welcome(
        &provider,
        &super::tree_join_config(),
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
    // A tree from outside the welcome: openmls checks it against the
    // tree hash of the signed group info.
    let tree = tree
        .map(|mut bytes| {
            let tree = RatchetTreeIn::tls_deserialize(&mut bytes)
                .map_err(|_| invalid())?;
            ensure!(bytes.is_empty(), invalid());
            Ok(tree)
        })
        .transpose()?;
    let staged = processed
        .into_staged_welcome(&provider, tree)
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
    let maker = staged.welcome_sender()?;
    let maker =
        device::root_of(maker, gid.as_slice()).map_err(|_| invalid())?;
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
    let gid = group.group_id().as_slice().to_vec();
    Ok(JoinedGroup { gid, state, maker })
}

/// `join_as` with no maker, for the tests.
#[cfg(test)]
pub(crate) fn join_group(
    conn: &Connection,
    bytes: &[u8],
    tree: Option<&[u8]>,
    own_leaf: &MemberId,
    own_root: &MemberId,
    expected: Option<&Token>,
    active: &[Vec<u8>],
) -> Result<(Vec<u8>, GroupState)> {
    let joined =
        join_as(conn, bytes, tree, own_leaf, own_root, expected, active)?;
    Ok((joined.gid, joined.state))
}

/// The X25519 form of an Ed25519 member key. HPKE to this key needs no
/// key that MLS rotates, so a record opens in any later epoch.
fn access_key(member: &MemberId) -> Result<[u8; 32]> {
    let key =
        VerifyingKey::from_bytes(&member.0 .0).map_err(|_| invalid())?;
    Ok(key.to_montgomery().to_bytes())
}

/// The root of each leaf key in the tree. It checks every device link,
/// so a caller that needs it more than once keeps the result.
pub(crate) fn leaf_map(
    conn: &Connection,
    gid: &[u8],
) -> Result<BTreeMap<MemberId, MemberId>> {
    leaf_roots(&load(conn, gid)?)
}

/// Seals a record that only one leaf can open, such as the tokens of
/// the rights of its person. The leaf must be in `leaves`.
#[cfg(test)]
pub(crate) fn seal_to_member(
    conn: &Connection,
    gid: &[u8],
    to: &MemberId,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    seal_to_leaf(conn, gid, &leaf_map(conn, gid)?, to, plaintext)
}

/// Like `seal_to_member`, with the leaf map of the caller.
pub(crate) fn seal_to_leaf(
    conn: &Connection,
    gid: &[u8],
    leaves: &BTreeMap<MemberId, MemberId>,
    to: &MemberId,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    // The root leaf can go while a device stays, so `to` is a leaf.
    ensure!(leaves.contains_key(to), "leaf missing");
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

/// The raw private key of a signer. The key pair type has no public
/// getter for it, so it comes from the TLS form, which starts with it.
pub(crate) fn raw_private(
    signer: &SignatureKeyPair,
) -> Result<Zeroizing<Vec<u8>>> {
    let encoded = Zeroizing::new(signer.tls_serialize_detached()?);
    let private =
        tls_codec::SecretVLBytes::tls_deserialize(&mut encoded.as_slice())
            .map_err(|_| invalid())?;
    Ok(Zeroizing::new(private.as_slice().to_vec()))
}

/// The Ed25519 key of a signer.
fn signing_key(signer: &SignatureKeyPair) -> Result<SigningKey> {
    let private = raw_private(signer)?;
    let seed: &[u8; 32] =
        private.as_slice().try_into().map_err(|_| invalid())?;
    let key = SigningKey::from_bytes(seed);
    ensure!(
        key.verifying_key().as_bytes().as_slice() == signer.public(),
        "signer key mismatch"
    );
    Ok(key)
}

/// The signer of a root from its raw private key. The key must fit
/// the public key of the root.
pub(crate) fn root_signer(
    secret: &[u8],
    root: &MemberId,
) -> Result<SignatureKeyPair> {
    let seed: &[u8; 32] = secret.try_into().map_err(|_| invalid())?;
    let key = SigningKey::from_bytes(seed);
    ensure!(
        key.verifying_key().as_bytes() == &root.0 .0,
        "root key mismatch"
    );
    Ok(SignatureKeyPair::from_raw(
        openmls_traits::types::SignatureScheme::ED25519,
        secret.to_vec(),
        root.0 .0.to_vec(),
    ))
}

/// Stores a signer in the vault.
pub(crate) fn keep_signer(
    conn: &Connection,
    signer: &SignatureKeyPair,
) -> Result<()> {
    signer.store(Provider::new(conn).storage())?;
    Ok(())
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
pub(crate) mod tests;
