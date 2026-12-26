use super::*;
use crate::group::{new_identity, MemberId};
use crate::{mls::Provider, vault::Vault};
use im_wire::Fixed;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::types::SignatureScheme;

const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
const PASSWORD: &[u8] = b"synthetic chat crypto password";

pub(crate) struct Pair {
    pub directory: tempfile::TempDir,
    pub a: Vault,
    pub b: Vault,
    pub gid: Vec<u8>,
    pub a_key: Token,
    pub b_key: Token,
}

fn credential(signer: &SignatureKeyPair) -> CredentialWithKey {
    CredentialWithKey {
        credential: BasicCredential::new(signer.to_public_vec()).into(),
        signature_key: signer.to_public_vec().into(),
    }
}

fn tokens() -> GroupState {
    GroupState::direct(Fixed([4; 32]), Fixed([5; 32]), Fixed([6; 32]))
}

pub(crate) fn signer_of(
    conn: &Connection,
    key: &Token,
) -> SignatureKeyPair {
    crate::group::load_signer(conn, &MemberId(key.clone())).unwrap()
}

pub(crate) fn pair() -> Result<Pair> {
    let directory = tempfile::tempdir()?;
    let mut a = Vault::create(&directory.path().join("a"), PASSWORD)?;
    let mut b = Vault::create(&directory.path().join("b"), PASSWORD)?;
    let (package, b_key) = b.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        Ok((
            key_package(conn, &signer, credential, Extensions::empty())?,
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
    let mut vault = Vault::create(&directory.path().join("v"), PASSWORD)?;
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
    let signer =
        vault.transaction(|conn| crate::group::load_signer(conn, &id))?;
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
            MlsGroup::load(provider.storage(), &GroupId::from_slice(gid))?
                .unwrap()
                .own_leaf()
                .unwrap()
                .signature_key()
                .as_slice()
                .try_into()?,
        );
        let signer = signer_of(conn, &own);
        let mut group =
            MlsGroup::load(provider.storage(), &GroupId::from_slice(gid))?
                .unwrap();
        let replacement = SignatureKeyPair::new(SignatureScheme::ED25519)?;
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
    assert!(
        plaintext.map(|found| found.0).as_deref()
            == Some(b"hello".as_slice())
    );
    let packet = b.transaction(|conn| {
        seal(conn, &gid, &signer_of(conn, &b_key), b"reply")
    })?;
    let plaintext = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &packet)
    })?;
    assert!(
        plaintext.map(|found| found.0).as_deref()
            == Some(b"reply".as_slice())
    );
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
        open(conn, &pair.gid, &pair.b_key, &pair.a_key, &pair.a_key, &old)
    })?;
    assert!(
        plaintext.map(|found| found.0).as_deref()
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
        open(conn, &pair.gid, &pair.b_key, &pair.a_key, &pair.a_key, &old)
    })?;
    assert!(
        plaintext.map(|found| found.0).as_deref()
            == Some(b"intact trusted state".as_slice())
    );
    Ok(())
}

#[test]
fn normal_creator_update_advances_epoch_and_allows_text() -> Result<()> {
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
        plaintext.map(|found| found.0).as_deref()
            == Some(b"new epoch text".as_slice())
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
        plaintext.map(|found| found.0).as_deref()
            == Some(b"future epoch text".as_slice())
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
        plaintext.map(|found| found.0).as_deref()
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
    for (packet, expected) in
        [(&second, b"second".as_slice()), (&first, b"first".as_slice())]
    {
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
        assert!(
            plaintext.map(|found| found.0).as_deref() == Some(expected)
        );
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
        Ok(open(conn, &gid, &a_key, &b_key, &a_key, &proposal).is_err())
    })?;
    assert!(refused);
    let text = pair.b.transaction(|conn| {
        seal(conn, &gid, &signer_of(conn, &b_key), b"after")
    })?;
    let plaintext = pair.a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &text)
    })?;
    assert!(
        plaintext.map(|found| found.0).as_deref()
            == Some(b"after".as_slice())
    );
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
        let replacement = SignatureKeyPair::new(SignatureScheme::ED25519)?;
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
    let change = error
        .downcast_ref::<KeyChange>()
        .expect("authenticated update proposal must detect replacement");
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
            key_package(conn, &signer, credential, Extensions::empty())?,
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

/// One device of a person: its own vault and leaf key.
pub(crate) struct Device {
    _home: tempfile::TempDir,
    pub vault: Vault,
    pub key: Token,
}

/// A key package of a new device. Its link names the key of `signer`
/// as the root; with no `signer`, the package has no link.
pub(crate) fn device_package(
    signer: Option<&SignatureKeyPair>,
    gid: &[u8],
) -> Result<(Device, KeyPackage)> {
    device_package_with(|id| {
        signer.map(|root| device::sign_link(root, gid, id)).transpose()
    })
}

/// A key package of a new device with the link that `link` makes for
/// its leaf.
pub(crate) fn device_package_with(
    link: impl FnOnce(&MemberId) -> Result<Option<device::DeviceLink>>,
) -> Result<(Device, KeyPackage)> {
    let home = tempfile::tempdir()?;
    let mut vault = Vault::create(&home.path().join("d"), PASSWORD)?;
    let (key, package) = vault.transaction(|conn| {
        let (own, credential, id) = new_identity(conn)?;
        let extensions = crate::group::extension::member_extensions(
            None,
            link(&id)?.as_ref(),
        )?;
        let package = key_package(conn, &own, credential, extensions)?;
        Ok((id.0, package))
    })?;
    Ok((Device { _home: home, vault, key }, package))
}

/// A key package of a new leaf with this lifetime and link.
pub(crate) fn package_with_life(
    conn: &Connection,
    life: Lifetime,
    link: impl FnOnce(&MemberId) -> Result<device::DeviceLink>,
) -> Result<KeyPackage> {
    let (signer, credential, id) = new_identity(conn)?;
    let link = link(&id)?;
    let provider = Provider::new(conn);
    Ok(KeyPackage::builder()
        .key_package_lifetime(life)
        .leaf_node_capabilities(leaf_capabilities())
        .leaf_node_extensions(extension::member_extensions(
            None,
            Some(&link),
        )?)
        .build(SUITE, &provider, &signer, credential)?
        .key_package()
        .clone())
}

/// Adds a device of `own` from the leaf `leaf` in `vault` and joins
/// it. Also returns the commit that the other leaves must open.
pub(crate) fn device_of(
    vault: &mut Vault,
    leaf: &Token,
    own: &Token,
    peer: &Token,
    gid: &[u8],
) -> Result<(Device, Vec<u8>)> {
    let root = vault.transaction(|conn| Ok(signer_of(conn, own)))?;
    let (mut device, package) = device_package(Some(&root), gid)?;
    let (commit, welcome) = vault.transaction(|conn| {
        let signer = signer_of(conn, leaf);
        let made = change_devices(
            conn,
            gid,
            &signer,
            own,
            peer,
            &[package],
            &[],
        )?;
        merge_pending(conn, gid)?;
        Ok(made)
    })?;
    let welcome = welcome.expect("welcome");
    let key = device.key.clone();
    device.vault.transaction(|conn| {
        join_device(conn, &welcome, &key, own, peer)
    })?;
    Ok((device, commit))
}

pub(crate) fn text(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    body: &[u8],
) -> Result<Vec<u8>> {
    vault.transaction(|conn| seal(conn, gid, &signer_of(conn, leaf), body))
}

fn epoch(vault: &mut Vault, gid: &[u8]) -> Result<u64> {
    vault.transaction(|conn| Ok(load(conn, gid)?.epoch().as_u64()))
}

#[test]
fn a_creator_device_talks_to_the_peer() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut a2, commit) =
        device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    let opened = b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    assert!(opened.is_none());
    // The first device makes MLS refuse key packages of old clients.
    let on =
        b.transaction(|conn| Ok(group::devices_on(&load(conn, &gid)?)))?;
    assert!(on);
    let packet = text(&mut a2.vault, &gid, &a2.key, b"from a2")?;
    let (body, from) = b
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"from a2");
    assert_eq!(from, MemberId(a_key.clone()));
    let packet = text(&mut b, &gid, &b_key, b"to a2")?;
    let (body, from) = a2
        .vault
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"to a2");
    assert_eq!(from, MemberId(b_key));
    Ok(())
}

#[test]
fn the_joiner_adds_its_own_device() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut b2, commit) =
        device_of(&mut b, &b_key, &b_key, &a_key, &gid)?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    assert!(opened.is_none());
    let packet = text(&mut a, &gid, &a_key, b"to b2")?;
    let (body, from) = b2
        .vault
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"to b2");
    assert_eq!(from, MemberId(a_key));
    Ok(())
}

#[test]
fn a_text_of_an_own_device_names_the_own_root() -> Result<()> {
    let Pair { directory: _d, mut a, gid, a_key, b_key, .. } = pair()?;
    let (mut a2, _) = device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    let packet = text(&mut a2.vault, &gid, &a2.key, b"own")?;
    let (body, from) = a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"own");
    assert_eq!(from, MemberId(a_key));
    Ok(())
}

/// The peer adds a package with no rule check, as a modified client.
fn foreign_add(pair: &mut Pair, package: &KeyPackage) -> Result<Vec<u8>> {
    let (gid, b_key) = (pair.gid.clone(), pair.b_key.clone());
    pair.b.transaction(|conn| {
        let signer = signer_of(conn, &b_key);
        Ok(add_member(conn, &gid, &signer, package)?.0)
    })
}

#[test]
fn a_device_linked_to_the_peer_is_refused() -> Result<()> {
    let mut pair = pair()?;
    let (gid, a_key) = (pair.gid.clone(), pair.a_key.clone());
    let b_key = pair.b_key.clone();
    // A first device turns devices on, so that only the root check of
    // the next add can refuse it.
    let (_a2, commit) =
        device_of(&mut pair.a, &a_key, &a_key, &b_key, &gid)?;
    pair.b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let root = pair.a.transaction(|conn| Ok(signer_of(conn, &a_key)))?;
    let (_device, package) = device_package(Some(&root), &gid)?;
    let commit = foreign_add(&mut pair, &package)?;
    let before = epoch(&mut pair.a, &gid)?;
    let error = pair
        .a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &commit)
        })
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidPacket>().is_some());
    assert_eq!(epoch(&mut pair.a, &gid)?, before);
    Ok(())
}

#[test]
fn a_third_person_is_refused() -> Result<()> {
    let mut pair = pair()?;
    let gid = pair.gid.clone();
    let (_device, package) = device_package(None, &gid)?;
    let commit = foreign_add(&mut pair, &package)?;
    let before = epoch(&mut pair.a, &gid)?;
    let (a_key, b_key) = (pair.a_key.clone(), pair.b_key.clone());
    let error = pair
        .a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &commit)
        })
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidPacket>().is_some());
    assert_eq!(epoch(&mut pair.a, &gid)?, before);
    Ok(())
}

#[test]
fn a_device_works_after_the_creator_leaf_goes() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut a2, commit) =
        device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let removes = [MemberId(a_key.clone())];
    let (commit, welcome) = a2.vault.transaction(|conn| {
        let signer = signer_of(conn, &a2.key);
        let made = change_devices(
            conn,
            &gid,
            &signer,
            &a_key,
            &b_key,
            &[],
            &removes,
        )?;
        merge_pending(conn, &gid)?;
        Ok(made)
    })?;
    assert!(welcome.is_none());
    let opened = b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    assert!(opened.is_none());
    let packet = text(&mut a2.vault, &gid, &a2.key, b"still here")?;
    let (_, from) = b
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(from, MemberId(a_key.clone()));
    // The blank slot of the creator leaf can take a device of the peer.
    let (mut b2, commit) =
        device_of(&mut b, &b_key, &b_key, &a_key, &gid)?;
    a2.vault.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let packet = text(&mut a2.vault, &gid, &a2.key, b"to b2")?;
    let (body, from) = b2
        .vault
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"to b2");
    assert_eq!(from, MemberId(a_key));
    Ok(())
}

#[test]
fn a_direct_text_checks_only_the_link_of_its_sender() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut a2, commit) =
        device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let mut packets = Vec::new();
    for _ in 0..10 {
        packets.push(text(&mut a2.vault, &gid, &a2.key, b"hi")?);
    }
    let before = device::root_checks();
    for packet in &packets {
        b.transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, packet)
        })?
        .expect("text");
    }
    assert_eq!(device::root_checks() - before, 10);
    Ok(())
}

#[test]
fn a_new_key_on_a_device_leaf_of_the_peer_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut a2, commit) =
        device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let (packet, _) = update(&mut a2.vault, &gid, true)?;
    let error = b
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })
        .unwrap_err();
    assert!(error.downcast_ref::<KeyChange>().is_none());
    assert!(error.downcast_ref::<InvalidPacket>().is_some());
    Ok(())
}

#[test]
fn a_new_key_on_the_root_leaf_of_the_peer_is_a_key_change() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (_a2, commit) = device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let (packet, key) = update(&mut a, &gid, true)?;
    let error = b
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })
        .unwrap_err();
    let change = error.downcast_ref::<KeyChange>().expect("key change");
    assert_eq!(Some(&change.candidate), key.as_ref());
    Ok(())
}

/// A pair whose two leaves list no `im.device.v1`.
fn old_pair() -> Result<Pair> {
    make_old_leaves(true);
    let made = pair();
    make_old_leaves(false);
    made
}

/// A commit with no proposals and a new own leaf, as a modified client
/// could make it. It stays pending.
fn raw_update(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    extensions: Extensions<LeafNode>,
) -> Result<Vec<u8>> {
    vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = signer_of(conn, leaf);
        let mut group = load(conn, gid)?;
        let parameters = LeafNodeParameters::builder()
            .with_extensions(extensions)
            .with_capabilities(extension::capabilities())
            .build();
        let bundle = group
            .commit_builder()
            .force_self_update(true)
            .leaf_node_parameters(parameters)
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)
            .map_err(|_| invalid())?
            .stage_commit(&provider)
            .map_err(|_| invalid())?;
        Ok(bundle.into_messages().0.to_bytes()?)
    })
}

fn update_caps(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
) -> Result<Vec<u8>> {
    vault.transaction(|conn| {
        let commit =
            update_capabilities(conn, gid, &signer_of(conn, leaf))?;
        merge_pending(conn, gid)?;
        Ok(commit)
    })
}

fn ready(vault: &mut Vault, gid: &[u8]) -> Result<bool> {
    vault.transaction(|conn| leaves_ready(conn, gid))
}

#[test]
fn a_capabilities_update_of_the_own_leaf_is_accepted() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } =
        old_pair()?;
    // The joiner is no creator, so only the capabilities rule lets it in.
    let commit = update_caps(&mut b, &gid, &b_key)?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    assert!(opened.is_none());
    let lists = a.transaction(|conn| {
        let group = load(conn, &gid)?;
        let wanted = ExtensionType::Unknown(device::DEVICE_EXTENSION_TYPE);
        let lists = group.members().all(|member| {
            let leaf = group.public_group().leaf(member.index).unwrap();
            let own =
                member.signature_key.as_slice() == b_key.0.as_slice();
            leaf.capabilities().extensions().contains(&wanted) == own
        });
        Ok(lists)
    })?;
    assert!(lists);
    let packet = text(&mut b, &gid, &b_key, b"after the update")?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &packet)
    })?;
    assert_eq!(opened.expect("text").0, b"after the update");
    Ok(())
}

#[test]
fn a_capabilities_update_that_changes_the_name_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } =
        old_pair()?;
    let named = extension::member_extensions(Some("bob"), None)?;
    let commit = raw_update(&mut b, &gid, &b_key, named)?;
    let before = epoch(&mut a, &gid)?;
    let error = a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &commit)
        })
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidPacket>().is_some());
    assert_eq!(epoch(&mut a, &gid)?, before);
    Ok(())
}

#[test]
fn a_capabilities_update_that_drops_the_link_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut b2, commit) =
        device_of(&mut b, &b_key, &b_key, &a_key, &gid)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let key = b2.key.clone();
    let commit =
        raw_update(&mut b2.vault, &gid, &key, Extensions::empty())?;
    let before = epoch(&mut a, &gid)?;
    let error = a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &commit)
        })
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidPacket>().is_some());
    assert_eq!(epoch(&mut a, &gid)?, before);
    Ok(())
}

#[test]
fn an_old_leaf_blocks_devices_until_its_update() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } =
        old_pair()?;
    assert!(!ready(&mut a, &gid)?);
    let commit = update_caps(&mut b, &gid, &b_key)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    // The own leaf of the creator is still old.
    assert!(!ready(&mut a, &gid)?);
    let commit = update_caps(&mut a, &gid, &a_key)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    assert!(ready(&mut a, &gid)?);
    assert!(ready(&mut b, &gid)?);
    Ok(())
}

/// Gives the leaf `leaf` a new key with a link to `root` and merges.
fn rekey(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    root: &Token,
) -> Result<(Vec<u8>, Token)> {
    vault.transaction(|conn| {
        let signer = signer_of(conn, leaf);
        let root = signer_of(conn, root);
        let (commit, id) = rekey_leaf(conn, gid, &signer, &root, None)?;
        merge_pending(conn, gid)?;
        Ok((commit, id.0))
    })
}

/// A rekey as a modified client could make it: `root` signs the link,
/// the leaf gets the name `name`, and the leaves `removes` go.
fn forged_rekey(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    root: &SignatureKeyPair,
    name: Option<&str>,
    removes: &[Token],
) -> Result<Vec<u8>> {
    let link = |id: &MemberId| device::sign_link(root, gid, id);
    forged_rekey_with(vault, gid, leaf, link, name, removes)
}

/// Like `forged_rekey`, with the link that `link` makes for the leaf.
fn forged_rekey_with(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    link: impl FnOnce(&MemberId) -> Result<device::DeviceLink>,
    name: Option<&str>,
    removes: &[Token],
) -> Result<Vec<u8>> {
    vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = signer_of(conn, leaf);
        let mut group = load(conn, gid)?;
        let (new, credential, id) = new_identity(conn)?;
        let extensions =
            extension::member_extensions(name, Some(&link(&id)?))?;
        let indexes: Vec<_> = group
            .members()
            .filter(|member| {
                removes.iter().any(|key| {
                    member.signature_key.as_slice() == key.0.as_slice()
                })
            })
            .map(|member| member.index)
            .collect();
        let parameters = LeafNodeParameters::builder()
            .with_extensions(extensions)
            .with_capabilities(extension::capabilities())
            .build();
        let bundle = group
            .commit_builder()
            .propose_removals(indexes)
            .leaf_node_parameters(parameters)
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .build_with_new_signer(
                provider.rand(),
                provider.crypto(),
                &signer,
                NewSignerBundle {
                    signer: &new,
                    credential_with_key: credential,
                },
                |_| true,
            )
            .map_err(|_| invalid())?
            .stage_commit(&provider)
            .map_err(|_| invalid())?;
        Ok(bundle.into_messages().0.to_bytes()?)
    })
}

/// A rekey of the bound leaf `leaf` back to the key of its root, with
/// no link, as a modified client could make it.
fn rekey_to_root(
    vault: &mut Vault,
    gid: &[u8],
    leaf: &Token,
    root: &Token,
) -> Result<Vec<u8>> {
    vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = signer_of(conn, leaf);
        let new = signer_of(conn, root);
        let credential = credential(&new);
        let mut group = load(conn, gid)?;
        let extensions = extension::member_extensions(None, None)?;
        let parameters = LeafNodeParameters::builder()
            .with_extensions(extensions)
            .with_capabilities(extension::capabilities())
            .build();
        let bundle = group
            .commit_builder()
            .leaf_node_parameters(parameters)
            .load_psks(provider.storage())
            .map_err(|_| invalid())?
            .build_with_new_signer(
                provider.rand(),
                provider.crypto(),
                &signer,
                NewSignerBundle {
                    signer: &new,
                    credential_with_key: credential,
                },
                |_| true,
            )
            .map_err(|_| invalid())?
            .stage_commit(&provider)
            .map_err(|_| invalid())?;
        Ok(bundle.into_messages().0.to_bytes()?)
    })
}

fn roots(
    vault: &mut Vault,
    gid: &[u8],
) -> Result<BTreeMap<MemberId, MemberId>> {
    vault.transaction(|conn| leaf_roots(&load(conn, gid)?))
}

#[test]
fn a_root_leaf_rekeys_to_a_bound_key_in_a_direct_chat() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (mut a2, commit) =
        device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let (commit, leaf) = rekey(&mut a, &gid, &a_key, &a_key)?;
    assert_ne!(leaf, a_key);
    for (vault, own, peer) in
        [(&mut b, &b_key, &a_key), (&mut a2.vault, &a_key, &b_key)]
    {
        let opened = vault.transaction(|conn| {
            open(conn, &gid, own, peer, &a_key, &commit)
        })?;
        assert!(opened.is_none());
    }
    let found = roots(&mut b, &gid)?;
    assert_eq!(
        found.get(&MemberId(leaf.clone())),
        Some(&MemberId(a_key.clone()))
    );
    assert!(!found.contains_key(&MemberId(a_key.clone())));
    let persons: BTreeSet<_> = found.values().collect();
    assert_eq!(persons.len(), 2);
    let packet = text(&mut a, &gid, &leaf, b"after the rekey")?;
    let (body, from) = b
        .transaction(|conn| {
            open(conn, &gid, &b_key, &a_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(body, b"after the rekey");
    assert_eq!(from, MemberId(a_key.clone()));
    // The own leaf of the rekey still opens the texts of the peer.
    let packet = text(&mut b, &gid, &b_key, b"to the new leaf")?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &packet)
    })?;
    assert_eq!(opened.expect("text").0, b"to the new leaf");
    Ok(())
}

#[test]
fn a_root_leaf_rekeys_to_a_bound_key_in_a_group() -> Result<()> {
    use group_tests::{device_of, text, trio};
    let mut t = trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = device_of(&mut t.a, &gid)?;
    for member in [&mut t.b, &mut t.c] {
        member
            .vault
            .transaction(|conn| open_group(conn, &gid, &added, true))?;
    }
    let a_key = t.a.id.0.clone();
    let (commit, leaf) = rekey(&mut t.a.vault, &gid, &a_key, &a_key)?;
    for member in [&mut t.b, &mut t.c, &mut a2] {
        let opened = member
            .vault
            .transaction(|conn| open_group(conn, &gid, &commit, true))?;
        let Opened::Commit(info) = opened else {
            panic!("expected a commit");
        };
        assert!(info.committer == t.a.id);
        assert!(info.added.is_empty() && info.removed.is_empty());
    }
    let found = roots(&mut t.b.vault, &gid)?;
    assert_eq!(
        found.get(&MemberId(leaf.clone())),
        Some(&MemberId(a_key.clone()))
    );
    assert!(!found.contains_key(&MemberId(a_key.clone())));
    t.a.id = MemberId(leaf);
    let hello = text(&mut t.a, &gid, b"after the rekey")?;
    let opened =
        t.b.vault
            .transaction(|conn| open_group(conn, &gid, &hello, true))?;
    let Opened::Text(body, from, _) = opened else {
        panic!("expected text");
    };
    assert_eq!(body, b"after the rekey");
    assert_eq!(from, MemberId(a_key));
    Ok(())
}

#[test]
fn a_rekey_to_a_foreign_root_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (_a2, commit) = device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let other = SignatureKeyPair::new(SignatureScheme::ED25519)?;
    let commit = forged_rekey(&mut a, &gid, &a_key, &other, None, &[])?;
    let before = epoch(&mut b, &gid)?;
    let opened = b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    });
    assert!(opened.is_err());
    assert_eq!(epoch(&mut b, &gid)?, before);
    Ok(())
}

#[test]
fn a_rekey_to_a_foreign_root_is_refused_in_a_group() -> Result<()> {
    let mut t = group_tests::trio()?;
    let gid = t.gid.clone();
    let other = SignatureKeyPair::new(SignatureScheme::ED25519)?;
    let a_key = t.a.id.0.clone();
    let commit =
        forged_rekey(&mut t.a.vault, &gid, &a_key, &other, None, &[])?;
    let before = epoch(&mut t.b.vault, &gid)?;
    let opened =
        t.b.vault
            .transaction(|conn| open_group(conn, &gid, &commit, true));
    assert!(opened.is_err());
    assert_eq!(epoch(&mut t.b.vault, &gid)?, before);
    Ok(())
}

#[test]
fn a_rekey_with_a_proposal_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (a2, commit) = device_of(&mut a, &a_key, &a_key, &b_key, &gid)?;
    b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    })?;
    let root = a.transaction(|conn| Ok(signer_of(conn, &a_key)))?;
    let removes = [a2.key.clone()];
    let commit =
        forged_rekey(&mut a, &gid, &a_key, &root, None, &removes)?;
    let before = epoch(&mut b, &gid)?;
    let opened = b.transaction(|conn| {
        open(conn, &gid, &b_key, &a_key, &a_key, &commit)
    });
    assert!(opened.is_err());
    assert_eq!(epoch(&mut b, &gid)?, before);
    Ok(())
}

#[test]
fn a_rekey_that_changes_the_name_is_refused() -> Result<()> {
    let mut t = group_tests::trio()?;
    let gid = t.gid.clone();
    let a_key = t.a.id.0.clone();
    let root =
        t.a.vault.transaction(|conn| Ok(signer_of(conn, &a_key)))?;
    let commit = forged_rekey(
        &mut t.a.vault,
        &gid,
        &a_key,
        &root,
        Some("new name"),
        &[],
    )?;
    let before = epoch(&mut t.b.vault, &gid)?;
    let opened =
        t.b.vault
            .transaction(|conn| open_group(conn, &gid, &commit, true));
    assert!(opened.is_err());
    assert_eq!(epoch(&mut t.b.vault, &gid)?, before);
    Ok(())
}

#[test]
fn a_rekey_makes_a_device_link_with_no_lower_number() -> Result<()> {
    use device::{sign_numbered, LinkKind, Numbered};
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let root = a.transaction(|conn| Ok(signer_of(conn, &a_key)))?;
    // the leaf comes by a return; its rekey makes a device link
    let back = Numbered { number: 9, kind: LinkKind::Return };
    let (mut a2, package) = device_package_with(|id| {
        sign_numbered(&root, &gid, id, back).map(Some)
    })?;
    let welcome = b.transaction(|conn| {
        let own = signer_of(conn, &b_key);
        let made = bring_back(conn, &gid, &own, package, usize::MAX)?;
        merge_pending(conn, &gid)?;
        Ok(made.welcome.expect("welcome"))
    })?;
    a2.vault.transaction(|conn| {
        join_device(conn, &welcome, &a2.key, &a_key, &b_key)?;
        let link = |leaf: &Token| -> Result<device::LeafLink> {
            let mut links = leaf_links(conn, &gid)?;
            Ok(links.remove(&MemberId(leaf.clone())).expect("leaf"))
        };
        assert_eq!(
            (link(&a2.key)?.number, link(&a2.key)?.returns),
            (9, true)
        );
        let own = signer_of(conn, &a2.key);
        for lower in [None, Some(8)] {
            assert!(rekey_leaf(conn, &gid, &own, &root, lower).is_err());
        }
        let (_, id) = rekey_leaf(conn, &gid, &own, &root, Some(10))?;
        merge_pending(conn, &gid)?;
        assert_eq!(
            (link(&id.0)?.number, link(&id.0)?.returns),
            (10, false)
        );
        Ok(())
    })
}

#[test]
fn a_bound_leaf_can_rekey_again() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    // The joiner is no creator, so only the rekey rule lets it in.
    let (_b2, commit) = device_of(&mut b, &b_key, &b_key, &a_key, &gid)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let (commit, first) = rekey(&mut b, &gid, &b_key, &b_key)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let (commit, second) = rekey(&mut b, &gid, &first, &b_key)?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    assert!(opened.is_none());
    let found = roots(&mut a, &gid)?;
    assert_eq!(
        found.get(&MemberId(second.clone())),
        Some(&MemberId(b_key.clone()))
    );
    assert!(!found.contains_key(&MemberId(first.clone())));
    let packet = text(&mut b, &gid, &second, b"second key")?;
    let (_, from) = a
        .transaction(|conn| {
            open(conn, &gid, &a_key, &b_key, &a_key, &packet)
        })?
        .expect("text");
    assert_eq!(from, MemberId(b_key));
    Ok(())
}

#[test]
fn a_rekey_back_to_the_root_key_is_refused() -> Result<()> {
    let Pair { directory: _d, mut a, mut b, gid, a_key, b_key } = pair()?;
    let (_b2, commit) = device_of(&mut b, &b_key, &b_key, &a_key, &gid)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let (commit, first) = rekey(&mut b, &gid, &b_key, &b_key)?;
    a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &commit)
    })?;
    let back = rekey_to_root(&mut b, &gid, &first, &b_key)?;
    let before = epoch(&mut a, &gid)?;
    let opened = a.transaction(|conn| {
        open(conn, &gid, &a_key, &b_key, &a_key, &back)
    });
    assert!(opened.is_err());
    assert_eq!(epoch(&mut a, &gid)?, before);
    Ok(())
}

#[test]
fn a_rekey_waits_for_a_pending_leave() -> Result<()> {
    let mut t = group_tests::trio()?;
    let gid = t.gid.clone();
    let (mut a2, added) = group_tests::device_of(&mut t.a, &gid)?;
    for member in [&mut t.b, &mut t.c] {
        member
            .vault
            .transaction(|conn| open_group(conn, &gid, &added, true))?;
    }
    let c_key = t.c.id.0.clone();
    let proposal = t.c.vault.transaction(|conn| {
        group::leave(conn, &gid, &signer_of(conn, &c_key))
    })?;
    for vault in [&mut t.a.vault, &mut a2.vault] {
        vault
            .transaction(|conn| open_group(conn, &gid, &proposal, true))?;
    }
    let a_key = t.a.id.0.clone();
    let before = epoch(&mut t.a.vault, &gid)?;
    assert!(rekey(&mut t.a.vault, &gid, &a_key, &a_key).is_err());
    assert_eq!(epoch(&mut t.a.vault, &gid)?, before);
    let pending = t.a.vault.transaction(|conn| {
        let group = load(conn, &gid)?;
        let pending = group.pending_proposals().count();
        Ok((pending, group.pending_commit().is_some()))
    })?;
    assert_eq!(pending, (1, false));
    Ok(())
}

mod returns;
