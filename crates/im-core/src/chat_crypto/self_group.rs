//! MLS for the self group: the devices of one person. The primary adds
//! devices; each device may remove another. The device list in the
//! context equals the tree.

use super::group::{member_id, package_id, process_error};
use super::{
    invalid, load, new_group, parse, pinned, seal, tree_join_config,
    welcome, welcome_error, PendingEpoch, SUITE,
};
use crate::group::self_state::{
    self_capabilities, self_context_extensions,
};
use crate::group::{extension, MemberId, SelfState};
use crate::mls::Provider;
use anyhow::{ensure, Result};
use im_wire::{Fixed, MAX_ENVELOPE};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::OpenMlsProvider;
use rusqlite::Connection;
use std::collections::BTreeSet;

/// A record of the self group: an event from one own leaf, or a merged
/// commit with the new device list.
pub(crate) enum SelfOpened {
    Event(Vec<u8>, MemberId),
    Commit(SelfState),
}

/// A key package for the self group. Its leaf lists only `im.self.v1`,
/// so a chat refuses it.
pub(crate) fn self_key_package(
    conn: &Connection,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
) -> Result<KeyPackage> {
    let provider = Provider::new(conn);
    Ok(KeyPackage::builder()
        .leaf_node_capabilities(self_capabilities())
        .build(SUITE, &provider, signer, credential)?
        .key_package()
        .clone())
}

fn signer_id(signer: &SignatureKeyPair) -> Result<MemberId> {
    Ok(MemberId(Fixed(signer.public().try_into().map_err(|_| invalid())?)))
}

fn tree_leaves(group: &MlsGroup) -> Result<BTreeSet<MemberId>> {
    group.members().map(|member| member_id(&member)).collect()
}

/// The self state of a stored self group. A chat has none.
fn self_state(group: &MlsGroup) -> Result<SelfState> {
    ensure!(group.ciphersuite() == SUITE, invalid());
    SelfState::from_extensions(group.extensions()).map_err(|_| invalid())
}

/// The device list of a stored self group.
pub(crate) fn stored_self(
    conn: &Connection,
    gid: &[u8],
) -> Result<SelfState> {
    self_state(&load(conn, gid)?)
}

/// True if a key package can join a self group.
pub(crate) fn self_package(package: &KeyPackage) -> bool {
    package.ciphersuite() == SUITE
        && package.leaf_node().capabilities().extensions().contains(
            &ExtensionType::Unknown(crate::group::SELF_EXTENSION_TYPE),
        )
}

/// Creates the self group with the own leaf as its one device and the
/// primary.
pub(crate) fn create_self(
    conn: &Connection,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    state: &SelfState,
) -> Result<Vec<u8>> {
    state.validate()?;
    let own = signer_id(signer)?;
    ensure!(
        state.primary == own && state.leaves() == BTreeSet::from([own]),
        "invalid self state"
    );
    let gid = crate::vault::random_bytes::<32>()?.to_vec();
    new_group(
        conn,
        gid,
        signer,
        credential,
        self_capabilities(),
        self_context_extensions(state)?,
    )
}

/// The primary adds one device with the device list `new`. The commit
/// stays pending until the server log accepts it.
pub(crate) fn add_self_device(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    package: KeyPackage,
    new: &SelfState,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let old = self_state(&group)?;
    ensure!(old.primary == signer_id(signer)?, "not the primary");
    ensure!(package.ciphersuite() == SUITE, invalid());
    let mut leaves = tree_leaves(&group)?;
    ensure!(leaves.insert(package_id(&package)?), invalid());
    new.validate()?;
    ensure!(
        new.primary == old.primary && new.leaves() == leaves,
        "device list differs from the tree"
    );
    let bundle = group
        .commit_builder()
        .propose_adds(vec![package])
        .propose_group_context_extensions(self_context_extensions(new)?)
        .map_err(|_| invalid())?
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        // Only the own proposals of this commit; none from the store.
        .build(provider.rand(), provider.crypto(), signer, |queued| {
            queued.proposal_or_ref_type() == ProposalOrRefType::Proposal
        })
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| anyhow::anyhow!("commit staging failed"))?;
    let (commit, welcome, _) = bundle.into_messages();
    let commit = commit.to_bytes()?;
    let welcome = welcome.ok_or_else(invalid)?.to_bytes()?;
    ensure!(
        commit.len() <= MAX_ENVELOPE && welcome.len() <= MAX_ENVELOPE,
        "commit exceeds envelope limit"
    );
    Ok((commit, welcome))
}

/// Removes the leaf of another own device. Each device of the list
/// may do it; when the leaf is the primary, this device becomes the
/// primary. The commit waits until the log takes it.
pub(crate) fn remove_self_device(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    leaf: &MemberId,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let old = self_state(&group)?;
    let own = signer_id(signer)?;
    ensure!(*leaf != own, "a device cannot remove itself");
    let index = group
        .members()
        .find(|member| member_id(member).ok().as_ref() == Some(leaf))
        .map(|member| member.index)
        .ok_or_else(invalid)?;
    let mut new = old.clone();
    new.devices.retain(|entry| entry.leaf != *leaf);
    if old.primary == *leaf {
        new.primary = own;
    }
    new.validate()?;
    let bundle = group
        .commit_builder()
        .propose_removals(vec![index])
        .propose_group_context_extensions(self_context_extensions(&new)?)
        .map_err(|_| invalid())?
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        // Only the own proposals of this commit; none from the store.
        .build(provider.rand(), provider.crypto(), signer, |queued| {
            queued.proposal_or_ref_type() == ProposalOrRefType::Proposal
        })
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| anyhow::anyhow!("commit staging failed"))?;
    let (commit, _, _) = bundle.into_messages();
    let commit = commit.to_bytes()?;
    ensure!(commit.len() <= MAX_ENVELOPE, "commit exceeds envelope limit");
    Ok(commit)
}

/// Joins the self group as `own_leaf`. The welcome must have the self
/// state with `primary` and the own leaf, its device list must equal
/// the tree, and it must not be a chat. A stored group with the same
/// ID is never replaced.
pub(crate) fn join_self(
    conn: &Connection,
    bytes: &[u8],
    own_leaf: &MemberId,
    primary: &MemberId,
) -> Result<(Vec<u8>, SelfState)> {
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
    let extensions = context.extensions();
    let state =
        SelfState::from_extensions(extensions).map_err(|_| invalid())?;
    let leaves = staged
        .members()
        .map(|member| member_id(&member))
        .collect::<Result<BTreeSet<_>>>()?;
    let local = staged
        .members()
        .find(|member| member.index == staged.own_leaf_index())
        .ok_or_else(invalid)?;
    if context.protocol_version() != ProtocolVersion::Mls10
        || gid.as_slice().len() != 32
        || extensions.unknown(extension::EXTENSION_TYPE).is_some()
        || *extensions != self_context_extensions(&state)?
        || member_id(&local)? != *own_leaf
        || state.primary != *primary
        || !leaves.contains(primary)
        || state.leaves() != leaves
    {
        return Err(invalid());
    }
    staged.into_group(&provider).map_err(welcome_error)?;
    Ok((gid.to_vec(), state))
}

/// Opens one self group record. A commit merges only when the primary
/// made it with adds and one new device list that equals the tree;
/// else the group stays in its epoch.
pub(crate) fn open_self(
    conn: &Connection,
    gid: &[u8],
    bytes: &[u8],
) -> Result<SelfOpened> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let old = self_state(&group)?;
    let members: Vec<_> = group.members().collect();
    let message = parse(bytes)?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice() != gid {
        return Err(invalid());
    }
    if message.epoch().as_u64() > group.epoch().as_u64() {
        return Err(PendingEpoch.into());
    }
    let processed = group
        .process_message(&provider, message)
        .map_err(process_error)?;
    let sender = pinned(&members, processed.sender())?;
    let from = member_id(sender)?;
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            Ok(SelfOpened::Event(message.into_bytes(), from))
        }
        // The primary adds; each device of the list may remove one
        // other leaf, and a removed primary hands its role to it.
        ProcessedMessageContent::StagedCommitMessage(staged) => {
            let mut leaves = tree_leaves(&group)?;
            let mut contexts = 0;
            let (mut adds, mut removed) = (0, Vec::new());
            for queued in staged.queued_proposals() {
                match queued.proposal() {
                    Proposal::Add(add) => {
                        let id = package_id(add.key_package())?;
                        ensure!(leaves.insert(id), invalid());
                        adds += 1;
                    }
                    Proposal::Remove(remove) => {
                        let gone = members
                            .iter()
                            .find(|member| {
                                member.index == remove.removed()
                            })
                            .ok_or_else(invalid)?;
                        removed.push(member_id(gone)?);
                    }
                    Proposal::GroupContextExtensions(_) => contexts += 1,
                    _ => return Err(invalid()),
                }
            }
            let primary = match removed.as_slice() {
                [] => {
                    ensure!(from == old.primary, invalid());
                    old.primary.clone()
                }
                [gone] if adds == 0 && *gone != from => {
                    ensure!(leaves.remove(gone), invalid());
                    if *gone == old.primary {
                        from.clone()
                    } else {
                        old.primary.clone()
                    }
                }
                _ => return Err(invalid()),
            };
            // The path of the primary keeps its key and its leaf.
            if let Some(leaf) = staged.update_path_leaf_node() {
                let old_leaf = group
                    .public_group()
                    .leaf(sender.index)
                    .ok_or_else(invalid)?;
                ensure!(
                    leaf.signature_key() == old_leaf.signature_key()
                        && leaf.credential() == old_leaf.credential()
                        && leaf.extensions() == old_leaf.extensions()
                        && leaf.capabilities() == old_leaf.capabilities(),
                    invalid()
                );
            }
            let extensions = staged.group_context().extensions();
            let new = SelfState::from_extensions(extensions)
                .map_err(|_| invalid())?;
            if contexts != 1
                || *extensions != self_context_extensions(&new)?
                || new.primary != primary
                || new.leaves() != leaves
            {
                return Err(invalid());
            }
            // A staying device keeps its entry. The leaf sets are equal,
            // so each other entry is of an added leaf.
            ensure!(
                new.devices.iter().all(|entry| {
                    old.devices
                        .iter()
                        .find(|stay| stay.leaf == entry.leaf)
                        .is_none_or(|stay| stay == entry)
                }),
                invalid()
            );
            group.merge_staged_commit(&provider, *staged)?;
            Ok(SelfOpened::Commit(new))
        }
        _ => Err(invalid()),
    }
}

/// Seals an event or a note for the other own devices.
pub(crate) fn seal_self(
    conn: &Connection,
    gid: &[u8],
    signer: &SignatureKeyPair,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    self_state(&load(conn, gid)?)?;
    seal(conn, gid, signer, plaintext)
}

#[cfg(test)]
mod tests;
