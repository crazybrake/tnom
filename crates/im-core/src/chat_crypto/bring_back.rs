//! The commit of a return: a member replaces all leaves of another
//! person by one new leaf with a return link. The author and each
//! receiver use the same check, `judge_return`.

use super::group::{devices_on, pending_tree, Committed, RuleBroken};
use super::{group_links, invalid, leaf_id, load, Links, SUITE};
use crate::{
    group::{
        check,
        device::{self, DeviceChange, LeafLink},
        extension, Change, GroupState, MemberId, RuleError,
    },
    mls::Provider,
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Fixed, MAX_ENVELOPE};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::OpenMlsProvider;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A valid return of the own person takes the own leaf from the chat:
/// the person came back with the new leaf. The group stays in its epoch.
#[derive(Debug)]
pub(crate) struct ReplacedByReturn(
    #[cfg_attr(not(test), allow(dead_code))] pub MemberId,
);

impl fmt::Display for ReplacedByReturn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("own leaf replaced by a return")
    }
}

impl std::error::Error for ReplacedByReturn {}

/// A valid return.
pub(super) struct Returned {
    pub root: MemberId,
    /// The new leaf.
    pub leaf: MemberId,
    pub devices: Vec<DeviceChange>,
}

/// The root of each leaf.
pub(super) fn roots(links: &Links) -> BTreeMap<MemberId, MemberId> {
    let root = |(leaf, link): (&MemberId, &LeafLink)| {
        (leaf.clone(), link.root.clone())
    };
    links.iter().map(root).collect()
}

/// Puts an added leaf into `after`. The key of a leaf of the group does
/// not come back in the commit that removes it: the device lost the
/// secrets of its used key package, so this would put the device out,
/// and the persons and their leaves would look the same.
pub(super) fn add_link(
    before: &Links,
    after: &mut Links,
    leaf: MemberId,
    link: LeafLink,
) -> Result<()> {
    ensure!(!before.contains_key(&leaf), invalid());
    ensure!(after.insert(leaf, link).is_none(), invalid());
    Ok(())
}

/// The links after the adds and the removals of a commit. It does not
/// check who proposed them.
pub(super) fn links_after(
    group: &MlsGroup,
    before: &Links,
    staged: &StagedCommit,
) -> Result<Links> {
    let gid = group.group_id().as_slice();
    let mut after = before.clone();
    for queued in staged.queued_proposals() {
        match queued.proposal() {
            Proposal::Add(add) => {
                let leaf = add.key_package().leaf_node();
                let link =
                    device::link_of(leaf, gid).map_err(|_| invalid())?;
                add_link(before, &mut after, leaf_id(leaf)?, link)?;
            }
            Proposal::Remove(remove) => {
                let tree = group.public_group();
                let leaf =
                    tree.leaf(remove.removed()).ok_or_else(invalid)?;
                after.remove(&leaf_id(leaf)?);
            }
            _ => {}
        }
    }
    Ok(after)
}

/// Checks a commit that adds a leaf with a return link; `None` when it
/// adds none. It uses only the group and the commit, so each member
/// gets the same result. The commit has only own proposals by value:
/// the add, the removals, and, with the first linked leaf of the group,
/// the device capability. The leaf of the committer gets only new
/// secrets.
pub(super) fn judge_return(
    group: &MlsGroup,
    before: &Links,
    after: &Links,
    committer: LeafNodeIndex,
    staged: &StagedCommit,
) -> Result<Option<Returned>> {
    let Some(back) = device::return_of(before, after) else {
        return Ok(None);
    };
    let mut contexts = 0;
    for queued in staged.queued_proposals() {
        ensure!(
            queued.sender() == &Sender::Member(committer)
                && queued.proposal_or_ref_type()
                    == ProposalOrRefType::Proposal,
            invalid()
        );
        match queued.proposal() {
            Proposal::Add(_) | Proposal::Remove(_) => {}
            Proposal::GroupContextExtensions(_) => contexts += 1,
            _ => return Err(invalid()),
        }
    }
    ensure!(contexts == usize::from(!devices_on(group)), invalid());
    let tree = group.public_group();
    let leaf = tree.leaf(committer).ok_or_else(invalid)?;
    let same = |next: &LeafNode| {
        next.signature_key() == leaf.signature_key()
            && next.credential() == leaf.credential()
            && next.extensions() == leaf.extensions()
            && next.capabilities() == leaf.capabilities()
    };
    ensure!(staged.update_path_leaf_node().is_none_or(same), invalid());
    let old = GroupState::from_group(group)?;
    let extensions = staged.group_context().extensions();
    let new =
        GroupState::from_extensions(extensions).map_err(|_| invalid())?;
    let expected = extension::context_extensions(&new, true)?;
    ensure!(*extensions == expected, invalid());
    let roster =
        device::classify(&roots(before), &roots(after), &BTreeSet::new());
    let author = before.get(&leaf_id(leaf)?).ok_or_else(invalid)?;
    check(&Change {
        old: &old,
        new: &new,
        committer: &author.root,
        added: &roster.added,
        removed: &roster.removed,
        leaving: &roster.leaving,
        // the whole leaf is the same, see above
        renamed: false,
        devices: &roster.devices,
        most_devices: roster.most_devices,
        leaves: roster.leaves,
        returned: Some(&back),
    })
    .map_err(RuleBroken)?;
    let leaf = after
        .iter()
        .find(|(leaf, link)| {
            link.root == back.root && !before.contains_key(leaf)
        })
        .map(|(leaf, _)| leaf.clone())
        .ok_or_else(invalid)?;
    let (root, devices) = (back.root, roster.devices);
    Ok(Some(Returned { root, leaf, devices }))
}

/// The new leaf of a request and its return link. A package with
/// another suite or with no valid return link for this group is an
/// error.
pub(crate) fn return_leaf(
    package: &KeyPackage,
    gid: &[u8],
) -> Result<(MemberId, LeafLink)> {
    ensure!(package.ciphersuite() == SUITE, invalid());
    let leaf = package.leaf_node();
    let link = device::link_of(leaf, gid).map_err(|_| invalid())?;
    ensure!(link.returns, invalid());
    Ok((leaf_id(leaf)?, link))
}

/// Brings a person back, in a direct chat or in a group: the leaf of
/// `package`, which has a return link, takes the place of all leaves of
/// its root. Waiting leave proposals stay out of the commit. The commit
/// stays pending until the server log accepts it, and no other commit
/// may be pending. `inline` is as in `commit`.
pub(crate) fn bring_back(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    package: KeyPackage,
    inline: usize,
) -> Result<Committed> {
    let provider = Provider::new(conn);
    ensure!(package.ciphersuite() == SUITE, invalid());
    let mut group = load(conn, gid)?;
    ensure!(group.pending_commit().is_none(), "a commit is pending");
    let before = group_links(&group)?;
    let own = MemberId(Fixed(
        signer.public().try_into().map_err(|_| invalid())?,
    ));
    let author = before.get(&own).ok_or_else(invalid)?;
    let link = device::link_of(package.leaf_node(), gid)
        .map_err(|_| invalid())?;
    ensure!(
        link.returns && link.root != author.root,
        RuleBroken(RuleError::Return)
    );
    let mut removals = Vec::new();
    for member in group.members() {
        let leaf = before.get(&super::leaf_of(&member)?);
        if leaf.ok_or_else(invalid)?.root == link.root {
            removals.push(member.index);
        }
    }
    let context = if devices_on(&group) {
        None
    } else {
        let state = GroupState::from_group(&group)?;
        Some(extension::context_extensions(&state, true)?)
    };
    let stage = |group: &mut MlsGroup, tree: bool| {
        let mut builder = group
            .commit_builder()
            .consume_proposal_store(false)
            .propose_adds([package.clone()])
            .propose_removals(removals.iter().copied());
        if let Some(context) = &context {
            builder = builder
                .propose_group_context_extensions(context.clone())
                .map_err(|_| invalid())?;
        }
        let bundle = builder
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .use_ratchet_tree_extension(tree)
            .build(provider.rand(), provider.crypto(), signer, |_| true)
            .map_err(|_| invalid())?
            .stage_commit(&provider)
            .map_err(|_| anyhow!("commit staging failed"))?;
        let (commit, welcome, _) = bundle.into_messages();
        Ok::<_, anyhow::Error>((commit, welcome.ok_or_else(invalid)?))
    };
    let made = checked(&mut group, &provider, &before, stage, inline);
    if made.is_err() {
        // A caller can go on in the same transaction.
        group.clear_pending_commit(provider.storage())?;
    }
    made
}

/// Stages the commit of a return and checks it. After an error, the
/// commit can still be pending.
fn checked(
    group: &mut MlsGroup,
    provider: &Provider,
    before: &Links,
    stage: impl Fn(
        &mut MlsGroup,
        bool,
    ) -> Result<(MlsMessageOut, MlsMessageOut)>,
    inline: usize,
) -> Result<Committed> {
    let (mut commit, mut welcome) = stage(group, true)?;
    let mut tree = None;
    if welcome.tls_serialized_len() > inline {
        // Again with no tree: the tree goes apart.
        group
            .clear_pending_commit(provider.storage())
            .map_err(|_| anyhow!("commit staging failed"))?;
        (commit, welcome) = stage(group, false)?;
        tree = Some(pending_tree(group, provider)?);
    }
    let staged = group.pending_commit().ok_or_else(invalid)?;
    let own = group.own_leaf_index();
    let after = links_after(group, before, staged)?;
    judge_return(group, before, &after, own, staged)?
        .ok_or_else(invalid)?;
    let commit = commit.to_bytes()?;
    let welcome = welcome.to_bytes()?;
    ensure!(
        commit.len() <= MAX_ENVELOPE && welcome.len() <= MAX_ENVELOPE,
        "commit exceeds envelope limit"
    );
    let (welcome, leaving) = (Some(welcome), Vec::new());
    Ok(Committed { commit, welcome, tree, leaving })
}
