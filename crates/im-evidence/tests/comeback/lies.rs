//! Records that the new leaf cannot open: the ones of an old epoch, and
//! the ones of a group that is not the one of a false answer.

use super::access::{team, Team};
use super::repeat::{append, lie, requests};
use super::*;
use crate::common::Fault;
use crate::{four, Four, DAY};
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
