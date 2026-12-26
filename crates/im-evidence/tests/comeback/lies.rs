//! Records that the new leaf cannot open: the ones of an old epoch, and
//! the ones of a group that is not the one of a false answer.

use super::access::{team, Team};
use super::repeat::{append, lie, requests};
use super::*;
use crate::common::devices::{link, settle};
use crate::common::{Fault, PASSWORD};
use crate::{four, records, Four, DAY};
use im_core::client::FalseAnswer;
use im_wire::{Blob, Operation};

/// The last record that a client put into a log.
fn last_record(fixture: &Fixture) -> Blob {
    let appends = fixture.shared.appends.lock().unwrap();
    let last = appends.iter().rev().find_map(|one| match one {
        Operation::Append { record, .. } => Some(record.clone()),
        _ => None,
    });
    last.expect("a record")
}

/// Bob owns the group, and Alice is lost. Her new client wrote its
/// request.
fn lost_member(fixture: &Fixture) -> Result<(Client, Four)> {
    let Four { alice: bob, bob: alice, carol, dave, mut ids } =
        four(fixture)?;
    drop(alice);
    fixture.register("b")?;
    let mut alice = fixture.reopen("b")?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    let (mut back, _) = restored(fixture, "new", &file, &words(7))?;
    back.sync()?;
    ids.swap(0, 1);
    Ok((back, Four { alice, bob, carol, dave, ids }))
}

#[test]
fn old_texts_and_new_tokens_do_not_end_the_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, mut dave, ids, .. } = four;
    carol.sync()?;
    // dave did not read the commit of the return
    for text in ["x", "y", "z"] {
        dave.send(ids[3].clone(), text)?;
    }
    dave.push()?;
    bob.sync()?;
    bob.sync()?;
    assert_eq!(fixture.rotations(), 1);
    back.sync()?;
    back.sync()?;
    let chat = named_chat(&back, "Team")?;
    assert!(!chat.restored && chat.returning.is_none());
    assert!(chat.problem.is_none(), "{:?}", chat.problem);
    assert_eq!(requests(&fixture), 1);
    both_talk((&mut bob, &ids[1]), (&mut back, &chat.id))?;
    both_talk((&mut dave, &ids[3]), (&mut back, &chat.id))
}

#[test]
fn losing_commits_do_not_end_the_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, mut dave, ids, .. } = four;
    fixture.fault(Fault::Unavailable);
    for (client, at) in [(&mut carol, 2), (&mut dave, 3)] {
        let _ = client.sync();
        assert!(client.return_pending(&ids[at])?);
    }
    fixture.fault(Fault::None);
    carol.sync()?;
    let _ = dave.sync();
    let lost = last_record(&fixture);
    assert!(lost.data().starts_with(&[0, 1]));
    for _ in 0..3 {
        append(&fixture, (&mut carol, &ids[2]), lost.clone())?;
    }
    back.sync()?;
    let chat = named_chat(&back, "Team")?;
    assert!(chat.returning.is_none() && chat.problem.is_none());
    sync_all(&mut [&mut bob, &mut dave, &mut back])?;
    assert_eq!(requests(&fixture), 1);
    both_talk((&mut bob, &ids[1]), (&mut back, &chat.id))
}

#[test]
fn junk_does_not_end_the_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = super::repeat::lost(&fixture)?;
    back.sync()?;
    bob.sync()?;
    let junk = [vec![0, 1, 2, 3], vec![0, 1, 0, 2, 0, 1], vec![9; 99]];
    for bytes in junk {
        append(&fixture, (&mut bob, &b), Blob::new(bytes)?)?;
    }
    back.sync()?;
    back.sync()?;
    let chat = named_chat(&back, "Bob")?;
    assert!(chat.returning.is_none() && chat.problem.is_none());
    assert_eq!(requests(&fixture), 1);
    both_talk((&mut bob, &b), (&mut back, &chat.id))
}

#[test]
fn a_false_group_changes_no_token() -> Result<()> {
    for kind in [FalseAnswer::Fork, FalseAnswer::Pair] {
        wait(0);
        let fixture = Fixture::new()?;
        let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
        alice.set_recovery_key(&words(7))?;
        let file = file_of(&alice)?;
        drop(alice);
        let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
        back.sync()?;
        lie(&fixture, (&mut bob, &ids[1]), kind)?;
        for _ in 0..3 {
            back.sync()?;
        }
        assert_eq!(back.returning()?, 0, "it looks right: {kind:?}");
        // the real members still write, and one of them answers too
        carol.sync()?;
        carol.send(ids[2].clone(), "x")?;
        carol.send(ids[2].clone(), "y")?;
        carol.sync()?;
        assert_eq!(fixture.rotations(), 0, "{kind:?}");
        for _ in 0..3 {
            back.sync()?;
        }
        // the real answer is to the same request
        assert_eq!((requests(&fixture), back.returning()?), (1, 0));
        let id = named_chat(&back, "Team")?.id;
        both_talk((&mut carol, &ids[2]), (&mut back, &id))?;
        assert_eq!(fixture.rotations(), 0, "carol made the welcome");
        bob.sync()?;
        both_talk((&mut bob, &ids[1]), (&mut back, &id))?;
        sync_all(&mut [&mut back, &mut carol])?;
        assert_eq!(fixture.rotations(), 1);
        both_talk((&mut carol, &ids[2]), (&mut back, &id))?;
    }
    Ok(())
}

#[test]
fn a_real_answer_after_a_false_group_is_found() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    // bob holds the manage token
    let Pair { alice, mut bob, b, .. } = pair_of(&fixture, false)?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.sync()?;
    lie(&fixture, (&mut bob, &b), FalseAnswer::Fork)?;
    back.sync()?;
    assert_eq!(back.returning()?, 0, "it looks right");
    bob.sync()?;
    bob.sync()?;
    for text in ["x", "y", "z"] {
        bob.send(b.clone(), text)?;
    }
    bob.sync()?;
    back.sync()?;
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    let id = named_chat(&back, "Bob")?.id;
    let chat = named_chat(&back, "Bob")?;
    assert_eq!(said(&chat), ["one", "two", "x", "y", "z"]);
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_chat_that_opens_nothing_asks_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, dave, ids, .. } = four;
    // nobody brings alice back, and the tokens of her copy end
    wait(30 * DAY);
    let gone = dave.root_of_chat(&ids[3])?;
    drop(dave);
    bob.remove_member(ids[1].clone(), &gone)?;
    sync_all(&mut [&mut bob, &mut carol])?;
    assert_eq!(fixture.rotations(), 1);
    lie(&fixture, (&mut carol, &ids[2]), FalseAnswer::Fork)?;
    back.sync()?;
    assert_eq!(back.returning()?, 0, "it looks right");
    for (sent, text) in ["x", "y", "z"].into_iter().enumerate() {
        assert_eq!((requests(&fixture), back.returning()?), (1, 0));
        bob.send(ids[1].clone(), text)?;
        bob.push()?;
        back.sync()?;
        assert_eq!(back.returning()?, usize::from(sent == 2));
    }
    // a copy of this moment keeps the new tokens
    let file = file_of(&back)?;
    // the log refuses the token of the copy, not the one of the answer
    back.sync()?;
    assert_eq!(requests(&fixture), 3, "the second one goes two times");
    let chat = named_chat(&back, "Team")?;
    assert_eq!(chat.returning, Some(ReturnState::Waiting));
    assert!(chat.problem.is_none());
    let (mut third, _) = restored(&fixture, "third", &file, &words(7))?;
    third.sync()?;
    assert_eq!(requests(&fixture), 4);
    let waits = named_chat(&third, "Team")?.returning;
    assert_eq!(waits, Some(ReturnState::Waiting));
    drop(third);
    Client::advance_clock(8 * DAY);
    back.sync()?;
    assert_eq!(requests(&fixture), 5);
    wait(0);
    sync_all(&mut [&mut carol, &mut bob, &mut back])?;
    assert_eq!(back.returning()?, 0);
    both_talk((&mut bob, &ids[1]), (&mut back, &chat.id))
}

/// Alice, the only manager, is lost, and her new client wrote its
/// request.
fn lost_owner(fixture: &Fixture, mut alice: Client) -> Result<Client> {
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(fixture, "new", &file, &words(7))?;
    back.sync()?;
    Ok(back)
}

#[test]
fn a_device_change_in_a_false_group_changes_no_token() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { alice, bob, mut carol, ids } = team(&fixture)?;
    drop(bob);
    fixture.register("b")?;
    let mut bob = fixture.reopen("b")?;
    bob.set_link_pause(std::time::Duration::ZERO);
    let mut back = lost_owner(&fixture, alice)?;
    let request = records(&fixture, b"IMRQ").pop().expect("a request");
    let lie = bob.go_into_false_group(&ids[1], request.data())?;
    append(&fixture, (&mut bob, &ids[1]), lie)?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    let write = back.log_write(&id)?.1;
    // the maker takes a second device into its group, and out again
    let mut phone = fixture.client("phone")?;
    link(&mut bob, &mut phone, &mut [&mut back], "Phone")?;
    settle(&mut [&mut bob, &mut phone, &mut back])?;
    assert_eq!(back.leaf_count(&id)?, 3);
    let devices = bob.snapshot()?.devices;
    let gone = devices.iter().find(|one| !one.primary).unwrap();
    bob.remove_device(&gone.leaf, PASSWORD)?;
    settle(&mut [&mut bob, &mut back])?;
    assert_eq!(back.leaf_count(&id)?, 2);
    assert!(back.log_write(&id)?.1 == write);
    // the log still takes a record of a real member
    let junk = Blob::new(vec![9])?;
    append(&fixture, (&mut carol, &ids[2]), junk)
}

#[test]
fn a_return_by_the_maker_changes_no_token() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, bob, carol, dave, ids } = four(&fixture)?;
    drop(alice);
    fixture.register("a")?;
    let alice = fixture.reopen("a")?;
    let (mut bob, mut carol) = (bob, carol);
    let mut back = lost_owner(&fixture, alice)?;
    bob.sync()?;
    back.sync()?;
    // bob made the welcome, and he brings dave back too. alice cannot
    // tell this from a false group
    let mut other = crate::ask_back(&fixture, &dave, &ids[3], "other")?;
    settle(&mut [&mut bob, &mut back])?;
    let id = named_chat(&back, "Team")?.id;
    assert_eq!(crate::lines(&back, &id)?.len(), 1);
    assert_eq!(fixture.rotations(), 0);
    // carol proves the group: one change of the tokens for all
    carol.sync()?;
    carol.send(ids[2].clone(), "welcome back")?;
    carol.sync()?;
    settle(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(fixture.rotations(), 1);
    let own = other.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))?;
    both_talk((&mut carol, &ids[2]), (&mut other.client, &own))
}

#[test]
fn a_refused_joiner_waits_for_the_proof() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, mut bob, mut carol, dave, ids } = four(&fixture)?;
    drop(alice);
    fixture.register("a")?;
    let alice = fixture.reopen("a")?;
    let mut back = lost_owner(&fixture, alice)?;
    bob.sync()?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    // the removal of dave changes the tokens, and no person asks for it
    back.note_refused_joiner(&id, &dave.root_of_chat(&ids[3])?)?;
    settle(&mut [&mut back, &mut bob])?;
    assert_eq!(fixture.rotations(), 0);
    assert_eq!(view(&back, &id)?.members.len(), 4);
    carol.sync()?;
    carol.send(ids[2].clone(), "welcome back")?;
    carol.sync()?;
    settle(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(view(&back, &id)?.members.len(), 3);
    assert!(fixture.rotations() > 0);
    both_talk((&mut carol, &ids[2]), (&mut back, &id))
}

#[test]
fn the_tokens_of_a_false_group_stay_known() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = super::repeat::lost(&fixture)?;
    back.sync()?;
    // the real answer is after the false one, with the old tokens
    lie(&fixture, (&mut bob, &b), FalseAnswer::Fork)?;
    bob.sync()?;
    bob.send(b.clone(), "x")?;
    bob.push()?;
    let text = last_record(&fixture);
    // a direct chat changes the tokens at once, in the false group too
    settle(&mut [&mut back])?;
    assert_eq!((fixture.rotations(), back.returning()?), (1, 0));
    let id = named_chat(&back, "Bob")?.id;
    for _ in 0..3 {
        append(&fixture, (&mut back, &id), text.clone())?;
    }
    settle(&mut [&mut back, &mut bob])?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    assert_eq!(fixture.rotations(), 2);
    both_talk((&mut bob, &b), (&mut back, &id))?;
    assert!(bob.log_write(&b)?.1 == back.log_write(&id)?.1);
    Ok(())
}
