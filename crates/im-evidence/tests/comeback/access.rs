//! The tokens, the servers, and the own devices of a restored client.

use super::*;
use crate::common::devices::{link, only_chat, settle};
use crate::common::Fault;
use im_core::client::AccessProblem;
use im_core::group::Role;
use im_wire::Operation;

/// Alice, the owner of a group with Bob and Carol.
pub(super) struct Team {
    pub alice: Client,
    pub bob: Client,
    pub carol: Client,
    pub ids: Vec<String>,
}

pub(super) fn team(fixture: &Fixture) -> Result<Team> {
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = crate::group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    Ok(Team { alice, bob, carol, ids })
}

#[test]
fn the_only_owner_returns_and_changes_the_tokens() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    let (log, write) = alice.log_write(&ids[0])?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    // bob makes the welcome, and his texts are no proof of the group
    sync_all(&mut [&mut back, &mut bob])?;
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))?;
    assert_eq!(fixture.rotations(), 0);
    carol.sync()?;
    carol.send(ids[2].clone(), "welcome back")?;
    sync_all(&mut [&mut carol, &mut back, &mut bob])?;
    assert_eq!(fixture.rotations(), 1);
    assert!(back.chat_manage(&id)?.is_some());
    let old = fixture.mailbox().request(Operation::Append {
        log,
        write: write.clone(),
        record: im_wire::Blob::new(vec![1])?,
        record_hash: None,
    });
    assert!(old.is_err(), "the lost device cannot write");
    assert!(back.log_write(&id)?.1 != write);
    both_talk((&mut bob, &ids[1]), (&mut back, &id))?;
    both_talk((&mut carol, &ids[2]), (&mut back, &id))
}

#[test]
fn another_manager_changes_the_tokens() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
    let admin = bob.root_of_chat(&ids[1])?;
    alice.set_role(ids[0].clone(), &admin, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let before = fixture.rotations();
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    sync_all(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(fixture.rotations(), before + 1);
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut carol, &ids[2]), (&mut back, &id))
}

#[test]
fn old_tokens_ask_for_an_invitation() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, .. } = pair(&fixture)?;
    // a group that removes carol after the file, and one where alice
    // only reads
    let mut carol = fixture.client("c")?;
    let ids = crate::group_of(&mut [&mut bob, &mut alice, &mut carol])?;
    bob.send(ids[0].clone(), "old text")?;
    let read = bob.create_group("Read")?;
    let code = bob.create_invite(read.clone(), once())?;
    let own = alice.join(&code)?;
    sync_all(&mut [&mut bob, &mut alice, &mut carol])?;
    let person = alice.root_of_chat(&own)?;
    bob.set_role(read, &person, Role::Reader)?;
    sync_all(&mut [&mut bob, &mut alice, &mut carol])?;
    let file = file_of(&alice)?;
    drop(alice);
    let gone = carol.root_of_chat(&ids[2])?;
    bob.remove_member(ids[0].clone(), &gone)?;
    bob.sync()?;
    let (mut back, done) = restored(&fixture, "new", &file, &words(7))?;
    assert_eq!(done.returning, 3);
    sync_all(&mut [&mut back, &mut bob])?;
    for label in ["Team", "Read"] {
        let chat = named_chat(&back, label)?;
        assert!(chat.restored);
        let state = Some(ReturnState::NeedsInvitation);
        assert_eq!(chat.returning, state, "{label}");
    }
    assert_eq!(said(&named_chat(&back, "Team")?), ["old text"]);
    assert!(!named_chat(&back, "Bob")?.restored);
    assert_eq!(back.returning()?, 0);
    // it sends no more, and a new copy still has the chats
    let before = fixture.shared.appends.lock().unwrap().len();
    back.sync()?;
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), before);
    let file = file_of(&back)?;
    drop(back);
    let (_, done) = restored(&fixture, "third", &file, &words(7))?;
    assert_eq!((done.chats, done.returning), (3, 3));
    Ok(())
}

#[test]
fn a_new_invitation_takes_the_place_of_the_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, bob: lost, carol, ids } = team(&fixture)?;
    drop(lost);
    fixture.register("b")?;
    let mut bob = fixture.reopen("b")?;
    bob.send(ids[1].clone(), "old text")?;
    bob.sync()?;
    bob.set_recovery_key(&words(7))?;
    let file = file_of(&bob)?;
    drop(bob);
    let gone = carol.root_of_chat(&ids[2])?;
    alice.remove_member(ids[0].clone(), &gone)?;
    alice.sync()?;
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    let state = named_chat(&back, "Team")?.returning;
    assert_eq!(state, Some(ReturnState::NeedsInvitation));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let id = back.join(&code)?;
    sync_all(&mut [&mut back, &mut alice])?;
    let chat = named_chat(&back, "Team")?;
    assert!(chat.id == id && chat.returning.is_none());
    assert_eq!(said(&chat), ["old text"]);
    both_talk((&mut alice, &ids[0]), (&mut back, &id))?;
    assert_eq!(said(&named_chat(&back, "Team")?)[0], "old text");
    Ok(())
}

#[test]
fn two_persons_change_the_tokens_at_once() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.client("b")?;
    let ids = crate::group_of(&mut [&mut alice, &mut bob])?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    bob.sync()?;
    assert_eq!(fixture.rotations(), 0);
    back.sync()?;
    assert_eq!(fixture.rotations(), 1);
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))
}

#[test]
fn a_live_chat_keeps_its_leaf_when_the_old_history_goes() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    bob.sync()?;
    let old = named_chat(&back, "Bob")?.id;
    // the join is done, and the history is still in its own place
    back.comeback_at(crate::common::server_now())?;
    back.remove_restored(&old)?;
    let id = only_chat(&back)?;
    both_talk((&mut bob, &b), (&mut back, &id))?;
    assert_eq!(back.returning()?, 0);
    let root = back.root_of_chat(&id)?;
    assert!(back.holds_root_key(&root)?);
    Ok(())
}

#[test]
fn a_log_that_is_gone_ends_the_return() -> Result<()> {
    let fixture = Fixture::new()?;
    let Pair { mut alice, bob, a, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    let (log, _) = alice.log_write(&a)?;
    let manage = alice.chat_manage(&a)?.unwrap();
    drop((alice, bob));
    let (blinded, _) = im_token::blind(&mut rand::rngs::OsRng)?;
    fixture.mailbox().request(Operation::DeleteLog {
        log,
        manage,
        blinded,
    })?;
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    let chat = named_chat(&back, "Bob")?;
    assert_eq!(chat.returning, Some(ReturnState::Gone));
    assert_eq!(said(&chat), ["one", "two"]);
    assert_eq!(back.returning()?, 0);
    let logs: usize =
        back.watch_plan()?.targets.iter().map(|t| t.logs.len()).sum();
    assert_eq!(logs, 1, "only the own devices");
    Ok(())
}

#[test]
fn a_dead_server_stops_no_other_chat() -> Result<()> {
    wait(0);
    for first_is_dead in [true, false] {
        let fixture = Fixture::new()?;
        let second = fixture.second()?;
        let Pair { mut alice, mut bob, b, .. } = pair(&fixture)?;
        let other = alice.redeem(&second.voucher())?;
        let team = alice.create_group_on(other, "Team")?;
        let code = alice.create_invite(team, once())?;
        let t = bob.join(&code)?;
        sync_all(&mut [&mut alice, &mut bob])?;
        let file = file_of(&alice)?;
        drop(alice);
        let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
        let (dead, live, late) = if first_is_dead {
            (&fixture.shared, "Team", "Bob")
        } else {
            (&second.shared, "Bob", "Team")
        };
        dead.fault(Fault::Down);
        for _ in 0..3 {
            assert!(back.sync().is_err());
            let _ = bob.sync();
        }
        assert!(!named_chat(&back, live)?.restored);
        let waits = named_chat(&back, late)?;
        assert_eq!(waits.returning, Some(ReturnState::Waiting));
        dead.fault(Fault::None);
        sync_all(&mut [&mut back, &mut bob])?;
        for (label, id) in [("Bob", &b), ("Team", &t)] {
            let own = named_chat(&back, label)?.id;
            both_talk((&mut bob, id), (&mut back, &own))?;
        }
    }
    Ok(())
}

#[test]
fn a_return_wakes_by_the_watch() -> Result<()> {
    let fixture = Fixture::new()?;
    let Pair { alice, bob, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop((alice, bob));
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    back.sync()?;
    let plan = back.watch_plan()?;
    assert!(!plan.polled && !plan.down);
    // the chat, and the own devices
    assert_eq!(plan.targets[0].logs.len(), 2);
    let chat = &plan.targets[0].logs[0];
    assert!(chat.after > 0, "it starts at the request");
    // a quiet pass does not write
    let requests = fixture.shared.requests();
    back.sync()?;
    assert!(fixture.shared.requests() - requests <= 3);
    Ok(())
}

#[test]
fn the_restored_profile_has_a_self_group_and_keys() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.set_link_pause(std::time::Duration::ZERO);
    sync_all(&mut [&mut back, &mut bob])?;
    let devices = back.snapshot()?.devices;
    assert!(devices.len() == 1 && devices[0].primary);
    let keys = back.backup_keys()?.expect("the keys");
    assert!(keys.roots.is_some());
    let backup = back.backup_view()?;
    assert!(backup.offer && backup.stale);
    let id = named_chat(&back, "Bob")?.id;
    let mut phone = fixture.client("phone")?;
    link(&mut back, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut back, &mut phone, &mut bob])?;
    let own = only_chat(&phone)?;
    both_talk((&mut bob, &b), (&mut phone, &own))?;
    both_talk((&mut bob, &b), (&mut back, &id))?;
    assert_eq!(bob.leaf_count(&b)?, 3);
    Ok(())
}

#[test]
fn the_file_of_a_second_device_is_enough() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, b, .. } = pair(&fixture)?;
    alice.set_link_pause(std::time::Duration::ZERO);
    let mut phone = fixture.client("phone")?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let file = file_of(&phone)?;
    drop((alice, phone));
    let (mut back, done) = restored(&fixture, "new", &file, &words(7))?;
    assert_eq!(done.returning, 1);
    sync_all(&mut [&mut back, &mut bob])?;
    let id = named_chat(&back, "Bob")?.id;
    assert_eq!(bob.leaf_count(&b)?, 2, "both old devices are gone");
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_profile_with_no_registration_returns_with_no_self_group() -> Result<()>
{
    wait(0);
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, b) = fixture.pair()?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, done) = restored(&fixture, "new", &file, &words(7))?;
    assert_eq!(done.returning, 1);
    sync_all(&mut [&mut back, &mut bob])?;
    let id = only_chat(&back)?;
    both_talk((&mut bob, &b), (&mut back, &id))?;
    assert!(back.snapshot()?.devices.is_empty());
    let error = back.create_contact(&named("New")).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&AccessProblem::NoAccess));
    Ok(())
}

#[test]
fn a_removed_chat_does_not_come_back() -> Result<()> {
    wait(0);
    for open in [false, true] {
        let fixture = Fixture::new()?;
        let Pair { alice, mut bob, a, .. } = pair(&fixture)?;
        let root = alice.root_of_chat(&a)?;
        let file = file_of(&alice)?;
        drop(alice);
        let mut vault = new_vault(&fixture, "new")?;
        restore(&mut vault, &file[..], &words(7))?;
        let chats = im_core::client::restored_views(&vault)?;
        if !open {
            im_core::client::delete_restored(&mut vault, &chats[0].id)?;
        }
        let mut back = Client::open(vault, fixture.connector())?;
        if open {
            back.sync()?;
            back.remove_restored(&chats[0].id)?;
        }
        sync_all(&mut [&mut back, &mut bob])?;
        assert!(back.snapshot()?.chats.is_empty());
        assert_eq!(back.returning()?, 0);
        assert!(!back.holds_root_key(&root)?);
    }
    Ok(())
}

#[test]
fn a_server_with_a_waiting_chat_stays() -> Result<()> {
    let fixture = Fixture::new()?;
    let second = fixture.second()?;
    let Pair { mut alice, .. } = pair(&fixture)?;
    let other = alice.redeem(&second.voucher())?;
    alice.create_group_on(other, "Team")?;
    alice.sync()?;
    let file = file_of(&alice)?;
    drop(alice);
    let (back, _) = restored(&fixture, "new", &file, &words(7))?;
    let servers = back.snapshot()?.gateways;
    assert_eq!(servers.len(), 2);
    assert!(servers.iter().all(|one| one.remove_problem.is_some()));
    Ok(())
}

#[test]
fn a_large_group_comes_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, ids, .. } = team(&fixture)?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    Client::test_tree_inline(Some(0));
    bob.sync()?;
    Client::test_tree_inline(None);
    // the tree is not here now: the answer stays a good one
    fixture.fault(Fault::Down);
    assert!(back.sync().is_err());
    fixture.fault(Fault::None);
    back.sync()?;
    assert_eq!(crate::records(&fixture, b"IMRQ").len(), 1);
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))
}

#[test]
fn a_removed_chat_leaves_the_history_of_the_others() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, .. } = pair(&fixture)?;
    // nobody is online in the second group
    alice.create_group("Alone")?;
    alice.sync()?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    sync_all(&mut [&mut back, &mut bob])?;
    let alone = named_chat(&back, "Alone")?;
    assert_eq!(alone.returning, Some(ReturnState::Waiting));
    back.remove_restored(&alone.id)?;
    assert_eq!(said(&named_chat(&back, "Bob")?), ["one", "two"]);
    drop(back);
    let back = fixture.reopen("new")?;
    assert_eq!(said(&named_chat(&back, "Bob")?), ["one", "two"]);
    assert_eq!((back.returning()?, back.snapshot()?.chats.len()), (0, 1));
    Ok(())
}
