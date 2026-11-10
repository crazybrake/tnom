//! MLS for groups: commits with adds, removals, and a new group state;
//! leave proposals; and records sealed to one member.

use super::{
    invalid, leaf_change, load, member_key, parse, pinned, welcome_error,
    SUITE,
};
use crate::{
    group::{
        check, extension, Change, GroupKind, GroupState, MemberId, Role,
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

/// Members whose own remove proposal waits in the proposal store.
fn leaving_members(
    group: &MlsGroup,
    members: &[Member],
) -> Result<Vec<MemberId>> {
    let mut found = Vec::new();
    for queued in group.pending_proposals() {
        let Proposal::Remove(remove) = queued.proposal() else {
            continue;
        };
        // The author cannot commit its own removal; another member does.
        if queued.sender() == &Sender::Member(remove.removed())
            && remove.removed() != group.own_leaf_index()
        {
            let member = pinned(members, queued.sender())?;
            found.push(member_id(member)?);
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
    let own_leaf = group.own_leaf_index();
    let old = group_state(&group)?;
    let own = MemberId(Fixed(
        signer.public().try_into().map_err(|_| invalid())?,
    ));
    let mut added = Vec::new();
    for package in &plan.adds {
        ensure!(package.ciphersuite() == SUITE, "invalid key package");
        added.push(package_id(package)?);
    }
    let mut removals = Vec::new();
    for id in &plan.removes {
        let member = members
            .iter()
            .find(|member| member_id(member).ok().as_ref() == Some(id))
            .ok_or_else(|| anyhow!("member missing"))?;
        removals.push(member.index);
    }
    // The owner cannot leave while others stay, so its proposal is
    // never committed.
    let owner = old.owner().cloned();
    let leaving: Vec<_> = leaving_members(&group, &members)?
        .into_iter()
        .filter(|id| Some(id) != owner.as_ref() || old.roles.len() == 1)
        .collect();
    let mut new = plan.state.unwrap_or_else(|| old.clone());
    for id in &leaving {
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
        committer: &own,
        added: &added,
        removed: &plan.removes,
        leaving: &leaving,
        renamed,
        devices: &[],
        most_devices: 1,
        leaves: 0,
    })
    .map_err(RuleBroken)?;
    let mut builder = group
        .commit_builder()
        .propose_adds(plan.adds)
        .propose_removals(removals);
    if let Some(name) = &plan.own_name {
        let parameters = LeafNodeParameters::builder()
            .with_extensions(extension::member_extensions(
                name.as_deref(),
                None,
            )?)
            .with_capabilities(extension::capabilities())
            .build();
        builder = builder
            .force_self_update(true)
            .leaf_node_parameters(parameters);
    }
    if new != old {
        builder = builder
            .propose_group_context_extensions(
                extension::context_extensions(&new)?,
            )
            .map_err(|_| invalid())?;
    }
    let owner_leaf = members
        .iter()
        .find(|member| member_id(member).ok() == owner)
        .map(|member| member.index);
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
                        && remove.removed() != own_leaf
                        && (Some(remove.removed()) != owner_leaf
                            || old.roles.len() == 1)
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
    Ok(Committed { commit, welcome, leaving })
}

/// An own commit, its welcome, and the members it removes by their own
/// leave proposals. The committer cannot learn these from the rotation
/// of tokens, because a member with no token leaves with no rotation.
pub(crate) struct Committed {
    pub commit: Vec<u8>,
    pub welcome: Option<Vec<u8>>,
    pub leaving: Vec<MemberId>,
}

/// The valid own names in the leaves of a group.
pub(crate) fn own_names(
    conn: &Connection,
    gid: &[u8],
) -> Result<Vec<(MemberId, String)>> {
    let group = load(conn, gid)?;
    let mut names = Vec::new();
    for member in group.members() {
        let name = group
            .public_group()
            .leaf(member.index)
            .and_then(extension::own_name_of);
        if let Some(name) = name {
            names.push((member_id(&member)?, name));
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
    let members: Vec<_> = group.members().collect();
    let old = group_state(&group)?;
    let owner = old.owner().cloned();
    let waiting = leaving_members(&group, &members)?
        .into_iter()
        .any(|id| Some(&id) != owner.as_ref() || old.roles.len() == 1);
    if !waiting {
        return Ok(None);
    }
    let plan = Plan {
        adds: Vec::new(),
        removes: Vec::new(),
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
    let from = member_id(sender)?;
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
            let mut added = Vec::new();
            let mut removed = Vec::new();
            let mut leaving = Vec::new();
            for queued in staged.queued_proposals() {
                match queued.proposal() {
                    Proposal::Add(add) => {
                        added.push(package_id(add.key_package())?);
                    }
                    Proposal::Remove(remove) => {
                        let target = members
                            .iter()
                            .find(|member| {
                                member.index == remove.removed()
                            })
                            .ok_or_else(invalid)?;
                        let id = member_id(target)?;
                        if queued.sender()
                            == &Sender::Member(remove.removed())
                        {
                            leaving.push(id);
                        } else if queued.sender()
                            == &Sender::Member(sender.index)
                        {
                            removed.push(id);
                        } else {
                            return Err(invalid());
                        }
                    }
                    Proposal::GroupContextExtensions(_) => {}
                    _ => return Err(invalid()),
                }
            }
            let mut renamed = false;
            if let Some(leaf) = staged.update_path_leaf_node() {
                leaf_change(leaf, sender)?;
                let before = group
                    .public_group()
                    .leaf(sender.index)
                    .and_then(extension::member_bytes);
                renamed = extension::member_bytes(leaf) != before;
            }
            let extensions = staged.group_context().extensions();
            let new_state = GroupState::from_extensions(extensions)
                .map_err(|_| invalid())?;
            // Only the group state may change, so no other context
            // extension can come in without a right.
            if *extensions != extension::context_extensions(&new_state)? {
                return Err(invalid());
            }
            check(&Change {
                old: &old,
                new: &new_state,
                committer: &from,
                added: &added,
                removed: &removed,
                leaving: &leaving,
                renamed,
                devices: &[],
                most_devices: 1,
                leaves: 0,
            })
            .map_err(|_| invalid())?;
            group.merge_staged_commit(&provider, *staged)?;
            Ok(Opened::Commit(Box::new(CommitInfo {
                committer: from,
                added,
                removed,
                leaving,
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

/// Joins a group from a welcome. The new member must be in the roles of
/// the group state, and the group must have the `expected` ID of the
/// code. A stored group with that ID that no chat in `active` uses is
/// from an earlier membership (a leave or a removal), so it is deleted
/// first. With no expected ID (a join from before codes named the
/// group), stored state is never replaced.
pub(crate) fn join_group(
    conn: &Connection,
    bytes: &[u8],
    own: &MemberId,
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
    if member_id(&local)? != *own
        || state.kind != GroupKind::Group
        || state.roles.get(own) != Some(&Role::Member)
    {
        return Err(invalid());
    }
    let group = staged.into_group(&provider).map_err(welcome_error)?;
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
    let present = group
        .members()
        .any(|member| member_id(&member).ok().as_ref() == Some(to));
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
    extensions: Extensions<GroupContext>,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let bundle = group
        .commit_builder()
        .propose_group_context_extensions(extensions)
        .map_err(|_| invalid())?
        .load_psks(provider.storage())
        .map_err(|_| invalid())?
        .build(provider.rand(), provider.crypto(), signer, |_| true)
        .map_err(|_| invalid())?
        .stage_commit(&provider)
        .map_err(|_| invalid())?;
    Ok(bundle.into_messages().0.to_bytes()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_crypto::{create_group, key_package, seal};
    use crate::group::{
        load_signer, new_identity, GroupState, InviteKind, InviteRecord,
        MemberId, Role,
    };
    use crate::vault::Vault;
    use anyhow::Result;
    use im_wire::Fixed;

    const PASSWORD: &[u8] = b"synthetic group crypto password";
    const NOW: u64 = 1_800_000_000;

    struct Member {
        vault: Vault,
        id: MemberId,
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
                removes: Vec::new(),
                state: Some(next),
                own_name: None,
            };
            let welcome = commit(conn, &gid, &signer, plan)?.welcome;
            crate::chat_crypto::merge_pending(conn, &gid)?;
            Ok((gid, welcome.expect("welcome"), id))
        })?;
        for (vault, id) in [(&mut b_vault, &b_id), (&mut c_vault, &c_id)] {
            let expected = Fixed(gid.as_slice().try_into()?);
            let (joined, state) = vault.transaction(|conn| {
                join_group(conn, &welcome, id, Some(&expected), &[])
            })?;
            assert!(joined == gid);
            assert_eq!(state.roles.len(), 3);
            assert_eq!(state.roles.get(id), Some(&Role::Member));
        }
        let trio = Trio {
            _directory: directory,
            gid,
            welcome,
            a: Member { vault: a_vault, id: a_id },
            b: Member { vault: b_vault, id: b_id },
            c: Member { vault: c_vault, id: c_id },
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
        let forged = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            // A modified client skips its own check.
            unchecked_commit(
                conn,
                &gid,
                &signer,
                extension::context_extensions(&bad)?,
            )
        })?;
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
        let forged = t.b.vault.transaction(|conn| {
            let signer = load_signer(conn, &id)?;
            let mut list: Vec<Extension> =
                extension::context_extensions(&same)?
                    .iter()
                    .cloned()
                    .collect();
            list.push(Extension::ExternalSenders(Vec::new()));
            let extra = Extensions::from_vec(list)
                .map_err(|_| anyhow::anyhow!("extensions"))?;
            unchecked_commit(conn, &gid, &signer, extra)
        })?;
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
                    extension::context_extensions(&next)?,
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
            Ok(join_group(conn, &welcome, &b_id, None, &[]).is_err())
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
                join_group(conn, &welcome, &id, Some(&other), &[]);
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
}
