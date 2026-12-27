//! Requests that go again: after a stop, after a week, and after a
//! false answer.

use super::*;
use crate::common::Fault;
use crate::{lose_replies, records, DAY};
use im_core::client::{FalseAnswer, Problem};
use im_wire::{Blob, Operation};

pub(super) fn requests(fixture: &Fixture) -> usize {
    records(fixture, b"IMRQ").len()
}

/// `member` puts a false answer to the last request into the log.
pub(super) fn lie(
    fixture: &Fixture,
    (member, id): (&mut Client, &str),
    kind: FalseAnswer,
) -> Result<()> {
    let request = records(fixture, b"IMRQ").pop().expect("a request");
    let record = member.false_answer(id, request.data(), kind)?;
    append(fixture, (member, id), record)
}

pub(super) fn append(
    fixture: &Fixture,
    (member, id): (&mut Client, &str),
    record: Blob,
) -> Result<()> {
    let (log, write) = member.log_write(id)?;
    fixture.mailbox().request(Operation::Append {
        log,
        write,
        record,
        record_hash: None,
    })?;
    Ok(())
}

/// Alice is lost, and her new client has the file.
pub(super) fn lost(fixture: &Fixture) -> Result<(Client, Client, String)> {
    lost_of(pair(fixture)?, fixture)
}

fn lost_of(
    pair: Pair,
    fixture: &Fixture,
) -> Result<(Client, Client, String)> {
    let Pair { alice, bob, b, .. } = pair;
    let file = file_of(&alice)?;
    drop(alice);
    Ok((restored(fixture, "new", &file, &words(7))?.0, bob, b))
}

#[test]
fn a_return_goes_on_after_a_stop() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (back, mut bob, b) = lost(&fixture)?;
    // after the restore, and with a lost reply to the request
    drop(back);
    let mut back = fixture.reopen("new")?;
    lose_replies(&fixture, &mut back);
    assert_eq!(requests(&fixture), 1);
    drop(back);
    let mut back = fixture.reopen("new")?;
    back.sync()?;
    back.sync()?;
    assert_eq!(requests(&fixture), 1);
    // after the join, before the only manager changes the tokens
    bob.sync()?;
    back.stop_after_return(true);
    assert!(back.sync().is_err());
    assert!(!named_chat(&back, "Bob")?.restored);
    assert_eq!(fixture.rotations(), 0);
    drop(back);
    let mut back = fixture.reopen("new")?;
    back.sync()?;
    assert_eq!(fixture.rotations(), 1);
    // and after the whole return
    drop(back);
    let mut back = fixture.reopen("new")?;
    let id = named_chat(&back, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut back, &id))?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    Ok(())
}

#[test]
fn a_request_that_did_not_arrive_goes_again() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = lost(&fixture)?;
    fixture.fault(Fault::Unavailable);
    assert!(back.sync().is_err());
    drop(back);
    fixture.fault(Fault::None);
    let mut back = fixture.reopen("new")?;
    sync_all(&mut [&mut back, &mut bob])?;
    let id = named_chat(&back, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_request_comes_again_after_a_week() -> Result<()> {
    // bob reads the requests and brings nobody back
    wait(30 * DAY);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = lost(&fixture)?;
    let mut number = 0;
    let mut newer = |bob: &mut Client| -> Result<()> {
        bob.sync()?;
        let kept = bob.kept_returns(&b)?;
        assert!(kept.len() == 1 && kept[0] > number, "{kept:?}");
        number = kept[0];
        Ok(())
    };
    back.sync()?;
    newer(&mut bob)?;
    Client::advance_clock(6 * DAY);
    back.sync()?;
    assert_eq!(requests(&fixture), 1);
    Client::advance_clock(DAY);
    back.sync()?;
    back.sync()?;
    assert_eq!(requests(&fixture), 2);
    newer(&mut bob)?;
    // the clock goes back behind the last request
    Client::set_clock_at(crate::common::server_now() - DAY);
    back.sync()?;
    back.sync()?;
    assert_eq!(requests(&fixture), 3);
    newer(&mut bob)
}

#[test]
fn a_false_answer_is_asked_again() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = lost(&fixture)?;
    back.sync()?;
    let kinds = [
        FalseAnswer::Sealed,
        FalseAnswer::OtherGroup,
        FalseAnswer::UnknownPeer,
    ];
    for (done, kind) in kinds.into_iter().enumerate() {
        assert_eq!(requests(&fixture), done + 1, "{kind:?}");
        lie(&fixture, (&mut bob, &b), kind)?;
        back.sync()?;
        let chat = named_chat(&back, "Bob")?;
        assert!(chat.restored, "{kind:?}");
        assert_eq!(chat.returning, Some(ReturnState::Waiting));
    }
    // no fourth one in 24 hours
    back.sync()?;
    assert_eq!(requests(&fixture), 3);
    Client::advance_clock(DAY);
    back.sync()?;
    assert_eq!(requests(&fixture), 4);
    sync_all(&mut [&mut bob, &mut back])?;
    let id = named_chat(&back, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_good_answer_after_a_false_one_counts() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = lost(&fixture)?;
    back.sync()?;
    lie(&fixture, (&mut bob, &b), FalseAnswer::Sealed)?;
    lie(&fixture, (&mut bob, &b), FalseAnswer::UnknownPeer)?;
    bob.sync()?;
    back.sync()?;
    assert_eq!(requests(&fixture), 1);
    let id = named_chat(&back, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_group_with_no_place_for_the_person_is_no_answer() -> Result<()> {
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
    lie(&fixture, (&mut bob, &ids[1]), FalseAnswer::NoRoot)?;
    back.sync()?;
    assert_eq!(requests(&fixture), 2);
    assert_eq!(back.returning()?, 1);
    sync_all(&mut [&mut bob, &mut back])?;
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))
}

/// The new client made two requests, and bob did the return of the first
/// one. He waits `seconds` with the second one.
fn two_requests(
    fixture: &Fixture,
    seconds: u64,
    maker: bool,
) -> Result<(Client, Client, String)> {
    let made = pair_of(fixture, maker)?;
    let (mut back, mut bob, b) = lost_of(made, fixture)?;
    wait(0);
    back.sync()?;
    fixture.fault(Fault::Unavailable);
    let _ = bob.sync();
    assert!(bob.return_pending(&b)?);
    fixture.fault(Fault::None);
    wait(seconds);
    Client::advance_clock(7 * DAY);
    back.sync()?;
    assert_eq!(requests(fixture), 2);
    bob.sync()?;
    Ok((back, bob, b))
}

#[test]
fn a_request_that_is_not_needed_ends() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut back, mut bob, b) = two_requests(&fixture, DAY, true)?;
    let open = bob.kept_returns(&b)?;
    assert_eq!(open.len(), 1);
    // it joins with the first one, and its leaf gets a higher number
    back.sync()?;
    let id = named_chat(&back, "Bob")?.id;
    back.sync()?;
    assert!(back.link_numbers(&id)?[0] > open[0]);
    assert!(back.holds_root(&id)?, "it is the primary");
    // the second one is due, and it brings nobody back
    wait(0);
    Client::advance_clock(2 * DAY);
    sync_all(&mut [&mut bob, &mut back])?;
    assert!(bob.kept_returns(&b)?.is_empty());
    assert_eq!(bob.leaf_count(&b)?, 2);
    let returns = crate::lines(&bob, &b)?;
    assert_eq!(returns.len(), 1, "{returns:?}");
    both_talk((&mut bob, &b), (&mut back, &id))
}

#[test]
fn a_second_request_of_the_same_client_keeps_the_chat() -> Result<()> {
    // with bob as the maker, the first return changes the tokens
    for maker in [true, false] {
        Client::set_clock_at(crate::common::server_now());
        let fixture = Fixture::new()?;
        let (mut back, mut bob, b) = two_requests(&fixture, DAY, maker)?;
        // the second return takes the leaf of the first one, and both have
        // an answer in the log
        wait(0);
        Client::advance_clock(2 * DAY);
        bob.sync()?;
        bob.sync()?;
        assert_eq!(crate::answers(&fixture), 2);
        sync_all(&mut [&mut bob, &mut back])?;
        assert_eq!(crate::lines(&bob, &b)?.len(), 2);
        assert_eq!(back.returning()?, 0);
        let chat = named_chat(&back, "Bob")?;
        assert!(chat.problem.is_none());
        both_talk((&mut bob, &b), (&mut back, &chat.id))?;
        let chat = named_chat(&back, "Bob")?;
        assert_eq!(said(&chat)[..2], ["one", "two"]);
    }
    Ok(())
}

#[test]
fn the_old_device_shows_that_it_is_replaced() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, a, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    sync_all(&mut [&mut back, &mut bob])?;
    alice.sync()?;
    assert_eq!(view(&alice, &a)?.problem, Some(Problem::Replaced));
    Ok(())
}

#[test]
fn a_second_loss_during_the_return_loses_no_chat() -> Result<()> {
    wait(0);
    for asked in [false, true] {
        let fixture = Fixture::new()?;
        let (mut back, mut bob, b) = lost(&fixture)?;
        if asked {
            back.sync()?;
        }
        let file = file_of(&back)?;
        drop(back);
        let (mut third, done) =
            restored(&fixture, "third", &file, &words(7))?;
        assert_eq!((done.chats, done.returning), (1, 1));
        third.sync()?;
        assert_eq!(requests(&fixture), 1 + usize::from(asked));
        sync_all(&mut [&mut bob, &mut third])?;
        let chat = named_chat(&third, "Bob")?;
        assert_eq!(said(&chat), ["one", "two"]);
        both_talk((&mut bob, &b), (&mut third, &chat.id))?;
    }
    Ok(())
}
