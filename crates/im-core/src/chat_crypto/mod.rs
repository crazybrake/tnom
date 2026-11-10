use crate::{
    group::{extension, GroupState},
    mls::Provider,
    vault::random_bytes,
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Fixed, Token, MAX_ENVELOPE};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use rusqlite::Connection;
use std::fmt;
use tls_codec::Deserialize;

const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
/// A text sealed just before a commit still opens after it.
const MAX_PAST_EPOCHS: usize = 4;

mod group;

pub(crate) use group::{
    commit, commit_proposals, join_group, leave, open_from_group,
    open_group, own_names, seal_to_member, Opened, Plan, RuleBroken,
};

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

fn roster(members: &[Member], own: &Token, peer: &Token) -> Result<()> {
    if members.len() != 2 || own == peer {
        return Err(invalid());
    }
    let mut found_own = false;
    let mut found_peer = false;
    for member in members {
        if member.index.u32() > 1 {
            return Err(invalid());
        }
        let key = member_key(&member.credential, &member.signature_key)?;
        if &key == own && !found_own {
            found_own = true;
        } else if &key == peer && !found_peer {
            found_peer = true;
        } else {
            return Err(invalid());
        }
    }
    if !found_own || !found_peer || members[0].index == members[1].index {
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
        .leaf_node_capabilities(extension::capabilities())
        .leaf_node_extensions(extensions)
        .build(SUITE, &provider, signer, credential)?
        .key_package()
        .clone())
}

/// Creates a group with one member and the group state.
pub(crate) fn create_group(
    conn: &Connection,
    signer: &SignatureKeyPair,
    credential: CredentialWithKey,
    state: &GroupState,
) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let gid = random_bytes::<32>()?.to_vec();
    let config =
        MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .capabilities(extension::capabilities())
            .with_group_context_extensions(extension::context_extensions(
                state, false,
            )?)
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
    let config =
        MlsGroupJoinConfig::builder()
            .sender_ratchet_configuration(
                SenderRatchetConfiguration::default(),
            )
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
    roster(&members, own, &peer)?;
    let local = members
        .iter()
        .find(|member| member.index == staged.own_leaf_index())
        .ok_or_else(invalid)?;
    if member_key(&local.credential, &local.signature_key)? != *own {
        return Err(invalid());
    }
    let group = staged.into_group(&provider).map_err(welcome_error)?;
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

pub(crate) fn open(
    conn: &Connection,
    gid: &[u8],
    own: &Token,
    peer: &Token,
    creator: &Token,
    ciphertext: &[u8],
) -> Result<Option<Vec<u8>>> {
    let provider = Provider::new(conn);
    let mut group = load(conn, gid)?;
    let members: Vec<_> = group.members().collect();
    roster(&members, own, peer)?;
    let first = members
        .iter()
        .find(|member| member.index.u32() == 0)
        .ok_or_else(invalid)?;
    if member_key(&first.credential, &first.signature_key)? != *creator
        || group.ciphersuite() != SUITE
    {
        return Err(invalid());
    }
    let local = members
        .iter()
        .find(|member| member.index == group.own_leaf_index())
        .ok_or_else(invalid)?;
    if member_key(&local.credential, &local.signature_key)? != *own {
        return Err(invalid());
    }
    let message = parse(ciphertext)?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice() != gid {
        return Err(invalid());
    }
    if message.epoch().as_u64() > group.epoch().as_u64() {
        return Err(PendingEpoch.into());
    }
    let processed =
        group.process_message(&provider, message).map_err(|error| {
            match error {
                ProcessMessageError::StorageError(error) => error.into(),
                _ => invalid(),
            }
        })?;
    let sender = pinned(&members, processed.sender())?;
    if member_key(&sender.credential, &sender.signature_key)? != *peer {
        return Err(invalid());
    }
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            Ok(Some(message.into_bytes()))
        }
        ProcessedMessageContent::StagedCommitMessage(staged) => {
            if member_key(&sender.credential, &sender.signature_key)?
                != *creator
                || staged.self_removed()
                || staged.queued_proposals().any(|proposal| {
                    !matches!(proposal.proposal(), Proposal::Update(_))
                })
            {
                return Err(invalid());
            }
            if let Some(leaf) = staged.update_path_leaf_node() {
                leaf_change(leaf, sender)?;
            }
            for update in staged.update_proposals() {
                let member = pinned(&members, update.sender())?;
                leaf_change(update.update_proposal().leaf_node(), member)?;
            }
            group.merge_staged_commit(&provider, *staged)?;
            Ok(None)
        }
        ProcessedMessageContent::ProposalMessage(proposal) => {
            let Proposal::Update(update) = proposal.proposal() else {
                return Err(invalid());
            };
            leaf_change(update.leaf_node(), sender)?;
            // A stored proposal would block each later own message until a
            // commit, and this version makes no such commit.
            Err(invalid())
        }
        _ => Err(invalid()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{new_identity, MemberId};
    use crate::{mls::Provider, vault::Vault};
    use im_wire::Fixed;
    use openmls_basic_credential::SignatureKeyPair;
    use openmls_traits::types::SignatureScheme;

    const SUITE: Ciphersuite =
        Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
    const PASSWORD: &[u8] = b"synthetic chat crypto password";

    struct Pair {
        directory: tempfile::TempDir,
        a: Vault,
        b: Vault,
        gid: Vec<u8>,
        a_key: Token,
        b_key: Token,
    }

    fn credential(signer: &SignatureKeyPair) -> CredentialWithKey {
        CredentialWithKey {
            credential: BasicCredential::new(signer.to_public_vec())
                .into(),
            signature_key: signer.to_public_vec().into(),
        }
    }

    fn tokens() -> GroupState {
        GroupState::direct(Fixed([4; 32]), Fixed([5; 32]), Fixed([6; 32]))
    }

    fn signer_of(conn: &Connection, key: &Token) -> SignatureKeyPair {
        crate::group::load_signer(conn, &MemberId(key.clone())).unwrap()
    }

    fn pair() -> Result<Pair> {
        let directory = tempfile::tempdir()?;
        let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
        let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
        let (package, b_key) = b.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            Ok((
                key_package(
                    conn,
                    &signer,
                    credential,
                    Extensions::empty(),
                )?,
                id.0,
            ))
        })?;
        let (gid, welcome, a_key) = a.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            let gid = create_group(conn, &signer, credential, &tokens())?;
            let (_, welcome) = add_member(conn, &gid, &signer, &package)?;
            assert!(pending_commit(conn, &gid)?);
            merge_pending(conn, &gid)?;
            Ok((gid, welcome, id.0))
        })?;
        assert_eq!(gid.len(), 32);
        let refs = welcome_refs(&welcome)?;
        assert_eq!(refs.len(), 1);
        let (joined, peer) =
            b.transaction(|conn| join(conn, &welcome, &b_key))?;
        assert!(gid == joined);
        assert_eq!(peer, a_key);
        Ok(Pair { directory, a, b, gid, a_key, b_key })
    }

    #[test]
    fn each_identity_is_new() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut vault =
            Vault::create(&directory.path().join("v"), PASSWORD)?;
        let (first, second) = vault.transaction(|conn| {
            Ok((new_identity(conn)?.2, new_identity(conn)?.2))
        })?;
        assert!(first != second);
        Ok(())
    }

    #[test]
    fn a_signer_reopens_from_the_vault() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("v");
        let mut vault = Vault::create(&path, PASSWORD)?;
        let id = vault.transaction(|conn| Ok(new_identity(conn)?.2))?;
        drop(vault);
        let mut vault = Vault::open(&path, PASSWORD)?;
        let signer = vault
            .transaction(|conn| crate::group::load_signer(conn, &id))?;
        assert_eq!(signer.public(), id.0 .0.as_slice());
        Ok(())
    }

    #[test]
    fn group_state_round_trips_through_a_real_group() -> Result<()> {
        let mut pair = pair()?;
        let gid = pair.gid.clone();
        for vault in [&mut pair.a, &mut pair.b] {
            let found = vault.transaction(|conn| state(conn, &gid))?;
            assert!(found.read == Fixed([5; 32]));
            assert!(found.write == Some(Fixed([6; 32])));
            assert_eq!(found.kind, crate::group::GroupKind::Direct);
        }
        Ok(())
    }

    #[test]
    fn a_key_package_without_the_extension_capability_cannot_join(
    ) -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
        let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
        let package = b.transaction(|conn| {
            let provider = Provider::new(conn);
            let (signer, credential, _) = new_identity(conn)?;
            Ok(KeyPackage::builder()
                .build(SUITE, &provider, &signer, credential)?
                .key_package()
                .clone())
        })?;
        a.transaction(|conn| {
            let (signer, credential, _) = new_identity(conn)?;
            let gid = create_group(conn, &signer, credential, &tokens())?;
            assert!(add_member(conn, &gid, &signer, &package).is_err());
            assert!(!pending_commit(conn, &gid)?);
            Ok(())
        })
    }

    fn update(
        vault: &mut Vault,
        gid: &[u8],
        rotate: bool,
    ) -> Result<(Vec<u8>, Option<Token>)> {
        vault.transaction(|conn| {
            let provider = Provider::new(conn);
            let own: Token = Fixed(
                MlsGroup::load(
                    provider.storage(),
                    &GroupId::from_slice(gid),
                )?
                .unwrap()
                .own_leaf()
                .unwrap()
                .signature_key()
                .as_slice()
                .try_into()?,
            );
            let signer = signer_of(conn, &own);
            let mut group = MlsGroup::load(
                provider.storage(),
                &GroupId::from_slice(gid),
            )?
            .unwrap();
            let replacement =
                SignatureKeyPair::new(SignatureScheme::ED25519)?;
            let bundle = if rotate {
                group.self_update_with_new_signer(
                    &provider,
                    &signer,
                    NewSignerBundle {
                        signer: &replacement,
                        credential_with_key: credential(&replacement),
                    },
                    LeafNodeParameters::default(),
                )?
            } else {
                group.self_update(
                    &provider,
                    &signer,
                    LeafNodeParameters::default(),
                )?
            };
            let packet = bundle.commit().to_bytes()?;
            group.merge_pending_commit(&provider)?;
            let key = rotate
                .then(|| Fixed(replacement.public().try_into().unwrap()));
            Ok((packet, key))
        })
    }

    #[test]
    fn real_groups_reopen_and_exchange_authenticated_text() -> Result<()> {
        let Pair { directory, a, b, gid, a_key, b_key } = pair()?;
        drop((a, b));
        let mut a = Vault::open(&directory.path().join("a"), PASSWORD)?;
        let mut b = Vault::open(&directory.path().join("b"), PASSWORD)?;
        let packet = a.transaction(|conn| {
            seal(conn, &gid, &signer_of(conn, &a_key), b"hello")
        })?;
        let plaintext = b.transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?;
        assert!(plaintext.as_deref() == Some(b"hello".as_slice()));
        let packet = b.transaction(|conn| {
            seal(conn, &gid, &signer_of(conn, &b_key), b"reply")
        })?;
        let plaintext = a.transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &packet)
        })?;
        assert!(plaintext.as_deref() == Some(b"reply".as_slice()));
        Ok(())
    }

    #[test]
    fn real_signed_key_rotation_is_blocked_before_merge() -> Result<()> {
        let mut pair = pair()?;
        let old = pair.a.transaction(|conn| {
            seal(
                conn,
                &pair.gid,
                &signer_of(conn, &pair.a_key),
                b"old authenticated identity",
            )
        })?;
        let (packet, replacement) = update(&mut pair.a, &pair.gid, true)?;
        let error = pair
            .b
            .transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.b_key,
                    &pair.a_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        let change = error
            .downcast_ref::<KeyChange>()
            .expect("real authenticated rotation must be distinguished");
        assert_eq!(&change.candidate, replacement.as_ref().unwrap());
        let plaintext = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &old,
            )
        })?;
        assert!(
            plaintext.as_deref()
                == Some(b"old authenticated identity".as_slice())
        );
        Ok(())
    }

    #[test]
    fn modified_rotation_never_creates_a_key_change() -> Result<()> {
        let mut pair = pair()?;
        let old = pair.a.transaction(|conn| {
            seal(
                conn,
                &pair.gid,
                &signer_of(conn, &pair.a_key),
                b"intact trusted state",
            )
        })?;
        let (mut packet, _) = update(&mut pair.a, &pair.gid, true)?;
        let last = packet.len() - 1;
        packet[last] ^= 1;
        let error = pair
            .b
            .transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.b_key,
                    &pair.a_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        assert!(error.downcast_ref::<InvalidPacket>().is_some());
        assert!(error.downcast_ref::<KeyChange>().is_none());
        let plaintext = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &old,
            )
        })?;
        assert!(
            plaintext.as_deref()
                == Some(b"intact trusted state".as_slice())
        );
        Ok(())
    }

    #[test]
    fn normal_creator_update_advances_epoch_and_allows_text() -> Result<()>
    {
        let mut pair = pair()?;
        let (packet, _) = update(&mut pair.a, &pair.gid, false)?;
        let content = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &packet,
            )
        })?;
        assert!(content.is_none());
        let packet = pair.a.transaction(|conn| {
            seal(
                conn,
                &pair.gid,
                &signer_of(conn, &pair.a_key),
                b"new epoch text",
            )
        })?;
        let plaintext = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &packet,
            )
        })?;
        assert!(
            plaintext.as_deref() == Some(b"new epoch text".as_slice())
        );
        Ok(())
    }

    #[test]
    fn future_epoch_is_pending_until_authenticated_commit() -> Result<()> {
        let mut pair = pair()?;
        let (commit, _) = update(&mut pair.a, &pair.gid, false)?;
        let packet = pair.a.transaction(|conn| {
            seal(
                conn,
                &pair.gid,
                &signer_of(conn, &pair.a_key),
                b"future epoch text",
            )
        })?;
        let error = pair
            .b
            .transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.b_key,
                    &pair.a_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        assert!(error.downcast_ref::<PendingEpoch>().is_some());
        pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &commit,
            )
        })?;
        let plaintext = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &packet,
            )
        })?;
        assert!(
            plaintext.as_deref() == Some(b"future epoch text".as_slice())
        );
        Ok(())
    }

    #[test]
    fn noncreator_cannot_commit_normal_updates() -> Result<()> {
        let mut pair = pair()?;
        let (packet, _) = update(&mut pair.b, &pair.gid, false)?;
        let error = pair
            .a
            .transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.a_key,
                    &pair.b_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        assert!(error.downcast_ref::<InvalidPacket>().is_some());
        Ok(())
    }

    #[test]
    fn storage_failure_never_becomes_a_discardable_packet() -> Result<()> {
        let mut pair = pair()?;
        let packet = pair.a.transaction(|conn| {
            seal(
                conn,
                &pair.gid,
                &signer_of(conn, &pair.a_key),
                b"retry after storage failure",
            )
        })?;
        let error = pair
            .b
            .transaction(|conn| {
                conn.execute_batch(
                    "CREATE TEMP TRIGGER reject_crypto_state
                 BEFORE INSERT ON openmls_group_data
                 BEGIN
                    SELECT RAISE(ABORT,'injected storage failure');
                 END;",
                )?;
                open(
                    conn,
                    &pair.gid,
                    &pair.b_key,
                    &pair.a_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        assert!(error.downcast_ref::<InvalidPacket>().is_none());
        assert!(error.downcast_ref::<rusqlite::Error>().is_some());
        let plaintext = pair.b.transaction(|conn| {
            open(
                conn,
                &pair.gid,
                &pair.b_key,
                &pair.a_key,
                &pair.a_key,
                &packet,
            )
        })?;
        assert!(
            plaintext.as_deref()
                == Some(b"retry after storage failure".as_slice())
        );
        Ok(())
    }

    #[test]
    fn bounded_out_of_order_messages_remain_decryptable() -> Result<()> {
        let mut pair = pair()?;
        let first = pair.a.transaction(|conn| {
            seal(conn, &pair.gid, &signer_of(conn, &pair.a_key), b"first")
        })?;
        let second = pair.a.transaction(|conn| {
            seal(conn, &pair.gid, &signer_of(conn, &pair.a_key), b"second")
        })?;
        for (packet, expected) in [
            (&second, b"second".as_slice()),
            (&first, b"first".as_slice()),
        ] {
            let plaintext = pair.b.transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.b_key,
                    &pair.a_key,
                    &pair.a_key,
                    packet,
                )
            })?;
            assert!(plaintext.as_deref() == Some(expected));
        }
        Ok(())
    }

    #[test]
    fn an_update_proposal_does_not_block_later_messages() -> Result<()> {
        let mut pair = pair()?;
        let proposal = pair.b.transaction(|conn| {
            let provider = Provider::new(conn);
            let signer = signer_of(conn, &pair.b_key);
            let mut group = load(conn, &pair.gid)?;
            let (message, _) = group.propose_self_update(
                &provider,
                &signer,
                LeafNodeParameters::default(),
            )?;
            group.clear_pending_proposals(provider.storage())?;
            Ok(message.to_bytes()?)
        })?;
        let (a_key, b_key, gid) =
            (pair.a_key.clone(), pair.b_key.clone(), pair.gid.clone());
        let refused = pair.a.transaction(|conn| {
            Ok(open(conn, &gid, &a_key, &b_key, &a_key, &proposal)
                .is_err())
        })?;
        assert!(refused);
        let text = pair.b.transaction(|conn| {
            seal(conn, &gid, &signer_of(conn, &b_key), b"after")
        })?;
        let plaintext = pair.a.transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &text)
        })?;
        assert!(plaintext.as_deref() == Some(b"after".as_slice()));
        pair.a.transaction(|conn| {
            seal(conn, &gid, &signer_of(conn, &a_key), b"receipt")
        })?;
        Ok(())
    }

    #[test]
    fn authenticated_update_proposal_blocks_key_change() -> Result<()> {
        let mut pair = pair()?;
        let (packet, candidate) = pair.b.transaction(|conn| {
            let provider = Provider::new(conn);
            let signer = signer_of(conn, &pair.b_key);
            let replacement =
                SignatureKeyPair::new(SignatureScheme::ED25519)?;
            let mut group = load(conn, &pair.gid)?;
            let (message, _) = group.propose_self_update_with_new_signer(
                &provider,
                &signer,
                NewSignerBundle {
                    signer: &replacement,
                    credential_with_key: credential(&replacement),
                },
                LeafNodeParameters::default(),
            )?;
            let candidate = Fixed(replacement.public().try_into()?);
            Ok((message.to_bytes()?, candidate))
        })?;
        let error = pair
            .a
            .transaction(|conn| {
                open(
                    conn,
                    &pair.gid,
                    &pair.a_key,
                    &pair.b_key,
                    &pair.a_key,
                    &packet,
                )
            })
            .unwrap_err();
        let change = error.downcast_ref::<KeyChange>().expect(
            "authenticated update proposal must detect replacement",
        );
        assert_eq!(change.candidate, candidate);
        Ok(())
    }

    #[test]
    fn joining_three_member_roster_is_rejected_and_keys_roll_back(
    ) -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
        let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
        let (package, own) = b.transaction(|conn| {
            let (signer, credential, id) = new_identity(conn)?;
            Ok((
                key_package(
                    conn,
                    &signer,
                    credential,
                    Extensions::empty(),
                )?,
                id.0,
            ))
        })?;
        let welcome = a.transaction(|conn| {
            let provider = Provider::new(conn);
            let (signer, _, _) = new_identity(conn)?;
            let extra = SignatureKeyPair::new(SignatureScheme::ED25519)?;
            let extra_package = KeyPackage::builder().build(
                SUITE,
                &provider,
                &extra,
                credential(&extra),
            )?;
            let config = MlsGroupCreateConfig::builder()
                .ciphersuite(SUITE)
                .use_ratchet_tree_extension(true)
                .build();
            let mut group = MlsGroup::new_with_group_id(
                &provider,
                &signer,
                &config,
                GroupId::from_slice(&[7; 32]),
                credential(&signer),
            )?;
            group.add_members(
                &provider,
                &signer,
                std::slice::from_ref(extra_package.key_package()),
            )?;
            group.merge_pending_commit(&provider)?;
            let (_, welcome, _) = group.add_members(
                &provider,
                &signer,
                std::slice::from_ref(&package),
            )?;
            Ok(welcome.to_bytes()?)
        })?;
        let error =
            b.transaction(|conn| join(conn, &welcome, &own)).unwrap_err();
        assert!(error.downcast_ref::<InvalidPacket>().is_some());
        let valid = a.transaction(|conn| {
            let (signer, credential, _) = new_identity(conn)?;
            let gid = create_group(conn, &signer, credential, &tokens())?;
            let (_, welcome) = add_member(conn, &gid, &signer, &package)?;
            merge_pending(conn, &gid)?;
            Ok(welcome)
        })?;
        b.transaction(|conn| join(conn, &valid, &own))?;
        Ok(())
    }
}
