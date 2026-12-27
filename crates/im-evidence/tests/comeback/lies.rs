//! Records that the new leaf cannot open: the ones of an old epoch, and
//! the ones of a group that is not the one of a false answer.

use super::access::{team, Team};
use super::repeat::{append, lie, requests};
use super::*;
use crate::common::devices::{link, once, settle};
use crate::common::{Fault, PASSWORD};
use crate::{four, records, Four, DAY};
use im_core::client::{FalseAnswer, TransferProgress, TransferState};
use im_wire::{Blob, Operation};
use std::time::Duration;

/// The last record that a client put into a log.
pub(super) fn last_record(fixture: &Fixture) -> Blob {
    let appends = fixture.shared.appends.lock().unwrap();
    let last = appends.iter().rev().find_map(|one| match one {
        Operation::Append { record, .. } => Some(record.clone()),
        _ => None,
    });
    last.expect("a record")
}

/// Bob owns the group, and Alice is lost. Her new client wrote its
/// request.
pub(super) fn lost_member(fixture: &Fixture) -> Result<(Client, Four)> {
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
    // dave would read the log first; this commit comes after the read
    let lost = dave.waiting_commit(&ids[3])?;
    carol.sync()?;
    assert!(lost.data().starts_with(&[0, 1]));
    for _ in 0..4 {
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
    the_maker_changes_a_device(false)
}

#[test]
fn a_new_own_device_changes_no_token_in_a_false_group() -> Result<()> {
    the_maker_changes_a_device(true)
}

/// Bob makes a false group for Alice, takes a second device into it, and
/// out again. With `tablet` Alice links a device before that.
fn the_maker_changes_a_device(tablet: bool) -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { alice, bob, mut carol, ids } = team(&fixture)?;
    drop(bob);
    fixture.register("b")?;
    let mut bob = fixture.reopen("b")?;
    bob.set_link_pause(Duration::ZERO);
    let mut back = lost_owner(&fixture, alice)?;
    let request = records(&fixture, b"IMRQ").pop().expect("a request");
    let lie = bob.go_into_false_group(
        &ids[1],
        request.data(),
        FalseAnswer::Pair,
    )?;
    append(&fixture, (&mut bob, &ids[1]), lie)?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    let write = back.log_write(&id)?.1;
    // the caps of the maker
    settle(&mut [&mut bob, &mut back])?;
    let mut own = fixture.client("tablet")?;
    if tablet {
        back.set_link_pause(Duration::ZERO);
        link(&mut back, &mut own, &mut [&mut bob], "Tablet")?;
        settle(&mut [&mut back, &mut own, &mut bob])?;
    }
    let mut phone = fixture.client("phone")?;
    link(&mut bob, &mut phone, &mut [&mut back], "Phone")?;
    settle(&mut [&mut bob, &mut phone, &mut back])?;
    own.sync()?;
    let devices = bob.snapshot()?.devices;
    let gone = devices.iter().find(|one| !one.primary).unwrap();
    bob.remove_device(&gone.leaf, PASSWORD)?;
    settle(&mut [&mut bob, &mut own, &mut back])?;
    assert_eq!(fixture.rotations(), 1, "of the self log of bob");
    // the log still takes a record of a real member
    let junk = Blob::new(vec![9])?;
    append(&fixture, (&mut carol, &ids[2]), junk)?;
    assert!(back.log_write(&id)?.1 == write);
    assert_eq!(back.leaf_count(&id)?, 2);
    assert!(own.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn an_own_device_gets_the_chat_after_the_proof() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { alice, mut bob, mut carol, ids } = team(&fixture)?;
    let mut back = lost_owner(&fixture, alice)?;
    back.set_link_pause(Duration::ZERO);
    settle(&mut [&mut bob, &mut back])?;
    let id = named_chat(&back, "Team")?.id;
    let mut tablet = fixture.client("tablet")?;
    link(&mut back, &mut tablet, &mut [&mut bob], "Tablet")?;
    settle(&mut [&mut back, &mut tablet, &mut bob])?;
    assert!(tablet.snapshot()?.chats.is_empty());
    let waits = back.snapshot()?.transfers;
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].state, TransferState::Unproved);
    assert!(!back.watch_plan()?.polled, "it can wait for days");
    carol.sync()?;
    carol.send(ids[2].clone(), "welcome back")?;
    carol.sync()?;
    back.sync()?;
    // the proof wakes the transfer, with no other news
    assert!(back.watch_plan()?.polled);
    let all = &mut [&mut back, &mut tablet, &mut bob, &mut carol];
    settle(all)?;
    assert!(back.snapshot()?.transfers.is_empty());
    assert_eq!(fixture.rotations(), 1);
    let own = named_chat(&tablet, "Team")?.id;
    assert_eq!(bob.leaf_count(&ids[1])?, 4);
    both_talk((&mut carol, &ids[2]), (&mut tablet, &own))?;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))
}

/// Bob, who is in a false group, and the others, with the chat IDs.
pub(super) struct Liar {
    pub bob: Client,
    pub carol: Client,
    pub dave: Client,
    pub ids: Vec<String>,
}

/// Alice, the only manager, came back into a false group of Bob. The
/// others did not read her request yet.
pub(super) fn in_a_false_group(
    fixture: &Fixture,
    kind: FalseAnswer,
) -> Result<(Client, Liar)> {
    let Four { alice, mut bob, carol, dave, ids } = four(fixture)?;
    drop(alice);
    fixture.register("a")?;
    let alice = fixture.reopen("a")?;
    let mut back = lost_owner(fixture, alice)?;
    let request = records(fixture, b"IMRQ").pop().expect("a request");
    let lie = bob.go_into_false_group(&ids[1], request.data(), kind)?;
    append(fixture, (&mut bob, &ids[1]), lie)?;
    back.sync()?;
    settle(&mut [&mut bob, &mut back])?;
    assert_eq!(back.returning()?, 0, "it looks right");
    Ok((back, Liar { bob, carol, dave, ids }))
}

/// Three texts of a real member that read nothing new.
pub(super) fn three_texts(member: &mut Client, id: &str) -> Result<()> {
    for text in ["x", "y", "z"] {
        member.send(id.to_owned(), text)?;
    }
    member.push()
}

#[test]
fn a_chat_of_a_false_group_goes_to_no_own_device() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, liar) = in_a_false_group(&fixture, FalseAnswer::Pair)?;
    let Liar { mut bob, mut carol, mut dave, ids } = liar;
    back.set_link_pause(Duration::ZERO);
    let mut tablet = fixture.client("tablet")?;
    link(&mut back, &mut tablet, &mut [&mut bob], "Tablet")?;
    settle(&mut [&mut back, &mut tablet, &mut bob])?;
    three_texts(&mut carol, &ids[2])?;
    settle(&mut [&mut back, &mut tablet])?;
    assert_eq!(back.returning()?, 1, "the group is false");
    let waits = back.snapshot()?.transfers;
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].state, TransferState::Unproved);
    assert_eq!(waits[0].progress, TransferProgress::Waiting);
    assert_eq!(tablet.arrivals()?, 0);
    assert!(!back.watch_plan()?.polled && !tablet.watch_plan()?.polled);
    // the real answer, and then the proof
    carol.sync()?;
    settle(&mut [&mut back, &mut tablet])?;
    assert_eq!(back.returning()?, 0);
    assert_eq!(tablet.arrivals()?, 0);
    dave.sync()?;
    dave.send(ids[3].clone(), "welcome back")?;
    settle(&mut [&mut dave, &mut back, &mut tablet, &mut carol])?;
    assert!(back.snapshot()?.transfers.is_empty());
    assert_eq!(fixture.rotations(), 1);
    let own = named_chat(&tablet, "Team")?.id;
    both_talk((&mut dave, &ids[3]), (&mut tablet, &own))
}

/// The tablet is offline after the offer, and the direct chat is lost
/// and comes back. With `leaf` the tablet read the offer before that.
fn a_loss_after_the_offer(leaf: bool) -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair_of(&fixture, false)?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    back.set_link_pause(Duration::ZERO);
    back.sync()?;
    lie(&fixture, (&mut bob, &b), FalseAnswer::Fork)?;
    settle(&mut [&mut back])?;
    assert_eq!(back.returning()?, 0, "it looks right");
    let mut tablet = fixture.client("tablet")?;
    let code = back.link_device(PASSWORD)?;
    tablet.join_device(&code, "Tablet")?;
    back.sync()?;
    back.confirm_link(true)?;
    let step = |back: &Client| -> Result<TransferProgress> {
        let waits = back.snapshot()?.transfers;
        assert_eq!(waits.len(), 1);
        Ok(waits[0].progress)
    };
    settle(&mut [&mut back])?;
    assert_eq!(step(&back)?, TransferProgress::Offered);
    while leaf && tablet.arrivals()? == 0 {
        tablet.sync()?;
    }
    if leaf {
        back.sync()?;
        assert_eq!(step(&back)?, TransferProgress::Linked);
    }
    three_texts(&mut bob, &b)?;
    settle(&mut [&mut back])?;
    assert_eq!(back.returning()?, 1, "the group is false");
    // the package comes while the chat is lost
    settle(&mut [&mut tablet, &mut back])?;
    assert_eq!(tablet.arrivals()?, 1);
    assert_eq!(step(&back)?, TransferProgress::Waiting);
    assert!(!back.watch_plan()?.polled);
    settle(&mut [&mut bob, &mut back, &mut tablet])?;
    assert_eq!((back.returning()?, tablet.arrivals()?), (0, 0));
    assert!(back.snapshot()?.transfers.is_empty());
    assert!(!back.watch_plan()?.polled && !tablet.watch_plan()?.polled);
    let own = named_chat(&tablet, "Bob")?;
    // the three texts are of an epoch before the return
    assert_eq!(said(&own), ["one", "two"]);
    assert_eq!(said(&own), said(&named_chat(&back, "Bob")?));
    both_talk((&mut bob, &b), (&mut tablet, &own.id))
}

#[test]
fn a_loss_before_the_package_ends_the_transfer() -> Result<()> {
    a_loss_after_the_offer(true)
}

#[test]
fn a_loss_before_the_leaf_ends_the_transfer() -> Result<()> {
    a_loss_after_the_offer(false)
}

#[test]
fn a_false_group_that_hides_the_manager_stays_unproved() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, liar) =
        in_a_false_group(&fixture, FalseAnswer::Demoted)?;
    let Liar { mut bob, ids, .. } = liar;
    back.set_link_pause(Duration::ZERO);
    let id = named_chat(&back, "Team")?.id;
    assert!(back.chat_manage(&id)?.is_none());
    bob.send(ids[1].clone(), "all is well")?;
    settle(&mut [&mut bob, &mut back])?;
    assert_eq!(said(&named_chat(&back, "Team")?), ["all is well"]);
    let mut tablet = fixture.client("tablet")?;
    link(&mut back, &mut tablet, &mut [&mut bob], "Tablet")?;
    for days in [0, 15] {
        Client::advance_clock(days * DAY);
        settle(&mut [&mut back, &mut tablet, &mut bob])?;
        let waits = back.snapshot()?.transfers;
        assert_eq!(waits.len(), 1);
        assert_eq!(waits[0].state, TransferState::Unproved);
        assert!(tablet.snapshot()?.chats.is_empty());
        assert_eq!(fixture.rotations(), 0);
    }
    Ok(())
}

#[test]
fn a_departing_chat_makes_no_new_request() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, ids, .. } = four;
    lie(&fixture, (&mut carol, &ids[2]), FalseAnswer::Fork)?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    back.note_departing(&id)?;
    three_texts(&mut bob, &ids[1])?;
    for day in [0, 8, 5] {
        Client::advance_clock(day * DAY);
        back.sync()?;
        back.sync()?;
        assert_eq!((requests(&fixture), back.returning()?), (1, 1));
        assert!(back.log_write(&id).is_ok());
    }
    // no member can answer any more
    Client::advance_clock(DAY);
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    assert!(back.log_write(&id).is_err(), "the chat is gone");
    Ok(())
}

#[test]
fn a_departing_chat_waits_for_the_proof() -> Result<()> {
    for proved in [true, false] {
        wait(0);
        let fixture = Fixture::new()?;
        let (mut back, four) = lost_member(&fixture)?;
        let Four { mut bob, mut carol, mut dave, ids, .. } = four;
        carol.sync()?;
        back.sync()?;
        let id = named_chat(&back, "Team")?.id;
        back.note_departing(&id)?;
        let log = back.log_write(&id)?.0;
        let sent = || {
            let appends = fixture.shared.appends.lock().unwrap();
            let of_chat = |one: &&Operation| {
                matches!(one, Operation::Append { log: at, .. }
                    if *at == log)
            };
            appends.iter().filter(of_chat).count()
        };
        let before = sent();
        back.sync()?;
        back.sync()?;
        assert_eq!(sent(), before, "no leave into a false group");
        if proved {
            bob.sync()?;
            bob.send(ids[1].clone(), "welcome back")?;
            bob.sync()?;
        } else {
            Client::advance_clock(14 * DAY);
            back.sync()?;
            assert!(sent() > before);
        }
        settle(&mut [&mut back, &mut bob, &mut carol, &mut dave])?;
        assert!(back.log_write(&id).is_err(), "the chat is gone");
        assert_eq!(view(&bob, &ids[1])?.members.len(), 3);
        assert_eq!(bob.leaf_count(&ids[1])?, 3);
    }
    Ok(())
}

#[test]
fn other_history_moves_while_a_group_has_no_proof() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
    let work = alice.create_group("Work")?;
    let mut others = Vec::new();
    for member in [&mut bob, &mut carol] {
        let code = alice.create_invite(work.clone(), once())?;
        others.push(member.join(&code)?);
        sync_all(&mut [&mut alice, member])?;
    }
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.push_history(&ids[0], 40, 0)?;
    alice.push_history(&work, 40, 0)?;
    let mut back = lost_owner(&fixture, alice)?;
    back.set_link_pause(Duration::ZERO);
    settle(&mut [&mut bob, &mut back])?;
    // carol proves one of the two groups
    carol.sync()?;
    carol.send(others[1].clone(), "welcome back")?;
    settle(&mut [&mut carol, &mut back, &mut bob])?;
    let mut tablet = fixture.client("tablet")?;
    link(&mut back, &mut tablet, &mut [], "Tablet")?;
    settle(&mut [&mut back, &mut tablet])?;
    let waits = back.snapshot()?.transfers;
    assert_eq!(waits.len(), 1);
    assert_eq!(waits[0].state, TransferState::Unproved);
    assert_eq!(tablet.snapshot()?.chats.len(), 1);
    same_history((&back, &tablet), "Work")?;
    assert!(!back.watch_plan()?.polled && !tablet.watch_plan()?.polled);
    carol.send(ids[2].clone(), "welcome back")?;
    settle(&mut [&mut carol, &mut back, &mut tablet, &mut bob])?;
    assert!(back.snapshot()?.transfers.is_empty());
    for label in ["Work", "Team"] {
        same_history((&back, &tablet), label)?;
    }
    assert_eq!((back.history_outs()?, tablet.history_ins()?), (0, 0));
    Ok(())
}

/// Both devices show the same texts, each of the old ones one time.
fn same_history(
    (back, tablet): (&Client, &Client),
    label: &str,
) -> Result<()> {
    let (here, there) =
        (named_chat(tablet, label)?, named_chat(back, label)?);
    assert_eq!(said(&here), said(&there), "{label}");
    let old: Vec<String> = (0..40).map(|n| format!("t{n}")).collect();
    let mut texts = said(&here);
    texts.retain(|text| old.iter().any(|one| one == text));
    assert_eq!(texts, old, "{label}");
    Ok(())
}

#[test]
fn a_departing_chat_leaves_the_real_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, ids, .. } = four;
    lie(&fixture, (&mut carol, &ids[2]), FalseAnswer::Fork)?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    back.note_departing(&id)?;
    for text in ["x", "y", "z"] {
        bob.send(ids[1].clone(), text)?;
    }
    bob.push()?;
    back.sync()?;
    assert_eq!(back.returning()?, 1, "it is not over");
    settle(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(bob.leaf_count(&ids[1])?, 4, "bob made the welcome");
    carol.send(ids[2].clone(), "welcome back")?;
    settle(&mut [&mut carol, &mut back, &mut bob])?;
    assert!(back.log_write(&id).is_err(), "the chat is gone");
    assert_eq!(back.returning()?, 0);
    assert_eq!(view(&bob, &ids[1])?.members.len(), 3);
    assert_eq!(bob.leaf_count(&ids[1])?, 3);
    Ok(())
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
