use super::*;
use crate::chat_crypto::{
    add_member, create_group, key_package, load, merge_pending,
};
use crate::group::self_state::self_context_extensions;
use crate::group::{load_signer, new_identity, DeviceEntry, GroupState};
use crate::vault::Vault;
use im_wire::Fixed;
use openmls_traits::OpenMlsProvider;

const PASSWORD: &[u8] = b"synthetic self group password";
const NOW: u64 = 1_800_000_000;

struct Device {
    vault: Vault,
    id: MemberId,
    _home: tempfile::TempDir,
}

/// A new vault with a leaf key and a self group key package.
fn device() -> Result<(Device, KeyPackage)> {
    let home = tempfile::tempdir()?;
    let mut vault = Vault::create(&home.path().join("d"), PASSWORD)?;
    let (id, package) = vault.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        Ok((id, self_key_package(conn, &signer, credential)?))
    })?;
    Ok((Device { vault, id, _home: home }, package))
}

fn entry(leaf: &MemberId, name: &str) -> DeviceEntry {
    let name = name.to_owned();
    DeviceEntry { leaf: leaf.clone(), name, added_at: NOW }
}

/// The first device makes the self group.
fn first() -> Result<(Device, Vec<u8>, SelfState)> {
    let home = tempfile::tempdir()?;
    let mut vault = Vault::create(&home.path().join("p"), PASSWORD)?;
    let (id, gid, state) = vault.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let state = SelfState {
            devices: vec![entry(&id, "laptop")],
            primary: id.clone(),
        };
        let gid = create_self(conn, &signer, credential, &state)?;
        Ok((id, gid, state))
    })?;
    Ok((Device { vault, id, _home: home }, gid, state))
}

/// The primary adds a new device and merges its commit. Returns the
/// device, the commit, the welcome, and the new state.
fn add(
    primary: &mut Device,
    gid: &[u8],
    state: &SelfState,
) -> Result<(Device, Vec<u8>, Vec<u8>, SelfState)> {
    let (new, package) = device()?;
    let mut next = state.clone();
    next.devices.push(entry(&new.id, "phone"));
    let (commit, welcome) = commit_add(primary, gid, package, &next)?;
    Ok((new, commit, welcome, next))
}

fn commit_add(
    primary: &mut Device,
    gid: &[u8],
    package: KeyPackage,
    next: &SelfState,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let id = primary.id.clone();
    primary.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let sent = add_self_device(conn, gid, &signer, package, next)?;
        merge_pending(conn, gid)?;
        Ok(sent)
    })
}

fn join(
    device: &mut Device,
    welcome: &[u8],
    primary: &MemberId,
) -> Result<(Vec<u8>, SelfState)> {
    let own = device.id.clone();
    device
        .vault
        .transaction(|conn| join_self(conn, welcome, &own, primary))
}

fn open(
    device: &mut Device,
    gid: &[u8],
    bytes: &[u8],
) -> Result<SelfOpened> {
    device.vault.transaction(|conn| open_self(conn, gid, bytes))
}

fn seal(device: &mut Device, gid: &[u8], body: &[u8]) -> Result<Vec<u8>> {
    let id = device.id.clone();
    device.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        seal_self(conn, gid, &signer, body)
    })
}

fn epoch(device: &mut Device, gid: &[u8]) -> Result<u64> {
    device.vault.transaction(|conn| Ok(load(conn, gid)?.epoch().as_u64()))
}

/// A commit with no rule check, as a modified client would make it.
fn unchecked(
    from: &mut Device,
    gid: &[u8],
    package: KeyPackage,
    state: &SelfState,
) -> Result<(Vec<u8>, Vec<u8>)> {
    let id = from.id.clone();
    from.vault.transaction(|conn| {
        let provider = crate::mls::Provider::new(conn);
        let signer = load_signer(conn, &id)?;
        let mut group = load(conn, gid)?;
        let bundle = group
            .commit_builder()
            .propose_adds(vec![package])
            .propose_group_context_extensions(self_context_extensions(
                state,
            )?)?
            .load_psks(provider.storage())?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)?
            .stage_commit(&provider)?;
        let (commit, welcome, _) = bundle.into_messages();
        Ok((commit.to_bytes()?, welcome.expect("welcome").to_bytes()?))
    })
}

#[test]
fn a_self_group_starts_with_one_device() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let found = primary.vault.transaction(|conn| {
        let group = load(conn, &gid)?;
        assert_eq!(group.members().count(), 1);
        SelfState::from_extensions(group.extensions())
    })?;
    assert_eq!(found, state);
    assert_eq!(found.primary, primary.id);
    assert!(found
        .to_extension()
        .is_ok_and(|e| matches!(e, Extension::Unknown(0xF0A5, _))));
    Ok(())
}

#[test]
fn the_primary_adds_a_device_and_it_joins() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, next) = add(&mut primary, &gid, &state)?;
    let (joined, found) = join(&mut second, &welcome, &primary.id)?;
    assert_eq!(joined, gid);
    assert_eq!(found, next);
    let (_, commit, _, third) = add(&mut primary, &gid, &next)?;
    let SelfOpened::Commit(found) = open(&mut second, &gid, &commit)?
    else {
        panic!("commit expected");
    };
    assert_eq!(found, third);
    assert_eq!(epoch(&mut second, &gid)?, epoch(&mut primary, &gid)?);
    Ok(())
}

#[test]
fn a_welcome_with_another_primary_is_refused() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, _) = add(&mut primary, &gid, &state)?;
    let other = MemberId(Fixed([9; 32]));
    assert!(join(&mut second, &welcome, &other).is_err());
    let own = second.id.clone();
    assert!(join(&mut second, &welcome, &own).is_err());
    // Nothing was stored, so the right primary still joins.
    join(&mut second, &welcome, &primary.id)?;
    Ok(())
}

#[test]
fn a_sixth_device_is_refused() -> Result<()> {
    let (mut primary, gid, mut state) = first()?;
    let (mut second, _, welcome, next) = add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    state = next;
    for _ in 0..3 {
        let (_, commit, _, next) = add(&mut primary, &gid, &state)?;
        open(&mut second, &gid, &commit)?;
        state = next;
    }
    assert_eq!(state.devices.len(), 5);
    let (sixth, package) = device()?;
    let mut over = state.clone();
    over.devices.push(entry(&sixth.id, "tablet"));
    assert!(over.validate().is_err());
    assert!(
        commit_add(&mut primary, &gid, package.clone(), &over).is_err()
    );
    let (commit, _) = unchecked(&mut primary, &gid, package, &over)?;
    let before = epoch(&mut second, &gid)?;
    assert!(open(&mut second, &gid, &commit).is_err());
    assert_eq!(epoch(&mut second, &gid)?, before);
    Ok(())
}

#[test]
fn a_commit_from_a_device_that_is_not_primary_is_refused() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, next) = add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    let (third, package) = device()?;
    let mut more = next.clone();
    more.devices.push(entry(&third.id, "tablet"));
    let own = commit_add(&mut second, &gid, package.clone(), &more);
    assert!(own.is_err());
    let (commit, _) = unchecked(&mut second, &gid, package, &more)?;
    let before = epoch(&mut primary, &gid)?;
    assert!(open(&mut primary, &gid, &commit).is_err());
    assert_eq!(epoch(&mut primary, &gid)?, before);
    Ok(())
}

#[test]
fn a_list_that_differs_from_the_tree_is_refused() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, next) = add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    let (mut third, package) = device()?;
    // The list names another key in place of the new leaf.
    let mut wrong = next.clone();
    wrong.devices.push(entry(&MemberId(Fixed([9; 32])), "tablet"));
    assert!(
        commit_add(&mut primary, &gid, package.clone(), &wrong).is_err()
    );
    let (commit, welcome) =
        unchecked(&mut primary, &gid, package, &wrong)?;
    let before = epoch(&mut second, &gid)?;
    assert!(open(&mut second, &gid, &commit).is_err());
    assert_eq!(epoch(&mut second, &gid)?, before);
    assert!(join(&mut third, &welcome, &primary.id).is_err());
    Ok(())
}

#[test]
fn an_event_opens_with_its_sender_leaf() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, _) = add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    let note = seal(&mut second, &gid, b"note")?;
    let SelfOpened::Event(body, from) = open(&mut primary, &gid, &note)?
    else {
        panic!("event expected");
    };
    assert_eq!((body.as_slice(), &from), (&b"note"[..], &second.id));
    let back = seal(&mut primary, &gid, b"back")?;
    let SelfOpened::Event(body, from) = open(&mut second, &gid, &back)?
    else {
        panic!("event expected");
    };
    assert_eq!((body.as_slice(), &from), (&b"back"[..], &primary.id));
    Ok(())
}

#[test]
fn a_chat_welcome_does_not_join_as_a_self_group() -> Result<()> {
    let home = tempfile::tempdir()?;
    let mut peer = Vault::create(&home.path().join("b"), PASSWORD)?;
    let mut own = Vault::create(&home.path().join("a"), PASSWORD)?;
    let (peer_id, package) = peer.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let none = Extensions::empty();
        Ok((id, key_package(conn, &signer, credential, none)?))
    })?;
    let (own_id, welcome) = own.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let (log, read, write) =
            (Fixed([1; 32]), Fixed([2; 32]), Fixed([3; 32]));
        let state = GroupState::direct(log, read, write);
        let gid = create_group(conn, &signer, credential, &state)?;
        let (_, welcome) = add_member(conn, &gid, &signer, &package)?;
        Ok((id, welcome))
    })?;
    let refused = peer
        .transaction(|conn| join_self(conn, &welcome, &peer_id, &own_id));
    assert!(refused.is_err());
    Ok(())
}

/// `from` removes `leaf` and merges its commit.
fn remove(
    from: &mut Device,
    gid: &[u8],
    leaf: &MemberId,
) -> Result<Vec<u8>> {
    let id = from.id.clone();
    from.vault.transaction(|conn| {
        let signer = load_signer(conn, &id)?;
        let commit = remove_self_device(conn, gid, &signer, leaf)?;
        merge_pending(conn, gid)?;
        Ok(commit)
    })
}

/// A primary and two more devices, each in the self group.
fn three() -> Result<(Device, Device, Device, Vec<u8>, SelfState)> {
    let (mut primary, gid, state) = first()?;
    let (mut second, commit, welcome, next) =
        add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    drop(commit);
    let (mut third, package) = device()?;
    let mut more = next.clone();
    more.devices.push(entry(&third.id, "tablet"));
    let (commit, welcome) =
        commit_add(&mut primary, &gid, package, &more)?;
    open(&mut second, &gid, &commit)?;
    join(&mut third, &welcome, &primary.id)?;
    Ok((primary, second, third, gid, more))
}

fn listed(opened: SelfOpened) -> SelfState {
    match opened {
        SelfOpened::Commit(state) => state,
        SelfOpened::Event(..) => panic!("an event, not a commit"),
    }
}

#[test]
fn a_device_removes_another_in_the_self_group() -> Result<()> {
    let (mut primary, mut second, third, gid, _) = three()?;
    let commit = remove(&mut second, &gid, &third.id)?;
    let new = listed(open(&mut primary, &gid, &commit)?);
    assert!(new.leaves().iter().all(|leaf| *leaf != third.id));
    assert_eq!(new.devices.len(), 2);
    assert_eq!(new.primary, primary.id);
    Ok(())
}

#[test]
fn the_removal_of_the_primary_makes_the_remover_primary() -> Result<()> {
    let (primary, mut second, mut third, gid, _) = three()?;
    let commit = remove(&mut second, &gid, &primary.id)?;
    let new = listed(open(&mut third, &gid, &commit)?);
    assert_eq!(new.primary, second.id);
    assert_eq!(new.devices.len(), 2);
    Ok(())
}

#[test]
fn a_device_cannot_remove_itself() -> Result<()> {
    let (_primary, mut second, _third, gid, _) = three()?;
    let own = second.id.clone();
    assert!(remove(&mut second, &gid, &own).is_err());
    Ok(())
}

#[test]
fn a_removal_with_an_add_is_refused() -> Result<()> {
    let (mut primary, mut second, third, gid, state) = three()?;
    let (fourth, package) = device()?;
    let mut next = state.clone();
    next.devices.retain(|entry| entry.leaf != third.id);
    next.devices.push(entry(&fourth.id, "watch"));
    let id = second.id.clone();
    let target = third.id.clone();
    let commit = second.vault.transaction(|conn| {
        let provider = crate::mls::Provider::new(conn);
        let signer = load_signer(conn, &id)?;
        let mut group = load(conn, &gid)?;
        let index = group
            .members()
            .find(|member| member_id(member).ok() == Some(target.clone()))
            .map(|member| member.index)
            .expect("the leaf");
        let bundle = group
            .commit_builder()
            .propose_adds(vec![package])
            .propose_removals(vec![index])
            .propose_group_context_extensions(self_context_extensions(
                &next,
            )?)?
            .load_psks(provider.storage())?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)?
            .stage_commit(&provider)?;
        let (commit, _, _) = bundle.into_messages();
        Ok(commit.to_bytes()?)
    })?;
    let before = epoch(&mut primary, &gid)?;
    assert!(open(&mut primary, &gid, &commit).is_err());
    assert_eq!(epoch(&mut primary, &gid)?, before);
    Ok(())
}

/// A removal commit of `target` by `from` with the list `next`, made
/// with no rule check.
fn forged_removal(
    from: &mut Device,
    gid: &[u8],
    target: &MemberId,
    next: &SelfState,
) -> Result<Vec<u8>> {
    let id = from.id.clone();
    from.vault.transaction(|conn| {
        let provider = crate::mls::Provider::new(conn);
        let signer = load_signer(conn, &id)?;
        let mut group = load(conn, gid)?;
        let index = group
            .members()
            .find(|member| member_id(member).ok().as_ref() == Some(target))
            .map(|member| member.index)
            .expect("the leaf");
        let bundle = group
            .commit_builder()
            .propose_removals(vec![index])
            .propose_group_context_extensions(self_context_extensions(
                next,
            )?)?
            .load_psks(provider.storage())?
            .build(provider.rand(), provider.crypto(), &signer, |_| true)?
            .stage_commit(&provider)?;
        let (commit, _, _) = bundle.into_messages();
        Ok(commit.to_bytes()?)
    })
}

#[test]
fn an_add_that_renames_a_staying_device_is_refused() -> Result<()> {
    let (mut primary, gid, state) = first()?;
    let (mut second, _, welcome, next) = add(&mut primary, &gid, &state)?;
    join(&mut second, &welcome, &primary.id)?;
    let (third, package) = device()?;
    for change in 0..2 {
        let mut forged = next.clone();
        forged.devices.push(entry(&third.id, "tablet"));
        if change == 0 {
            forged.devices[1].name = "renamed".to_owned();
        } else {
            forged.devices[1].added_at += 1;
        }
        let (commit, _) =
            unchecked(&mut primary, &gid, package.clone(), &forged)?;
        let before = epoch(&mut second, &gid)?;
        assert!(open(&mut second, &gid, &commit).is_err());
        assert_eq!(epoch(&mut second, &gid)?, before);
    }
    Ok(())
}

#[test]
fn a_removal_that_changes_a_staying_device_is_refused() -> Result<()> {
    let (mut primary, mut second, third, gid, state) = three()?;
    let mut next = state.clone();
    next.devices.retain(|entry| entry.leaf != third.id);
    next.devices[0].name = "renamed".to_owned();
    let commit = forged_removal(&mut second, &gid, &third.id, &next)?;
    let before = epoch(&mut primary, &gid)?;
    assert!(open(&mut primary, &gid, &commit).is_err());
    assert_eq!(epoch(&mut primary, &gid)?, before);
    Ok(())
}
