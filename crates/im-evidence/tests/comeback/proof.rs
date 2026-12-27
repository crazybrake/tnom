//! The proof that a restored client is in the real group: a record of a
//! known person that did not make the welcome.

use super::lies::{
    in_a_false_group, last_record, lost_member, three_texts, Liar,
};
use super::repeat::{append, requests};
use super::*;
use crate::common::devices::settle;
use crate::{four, records, Four};
use im_core::client::{FalseAnswer, Problem};
use im_wire::Blob;

#[test]
fn a_false_group_whose_maker_writes_first_is_found() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, liar) = in_a_false_group(&fixture, FalseAnswer::Pair)?;
    let Liar { mut bob, mut carol, mut dave, ids } = liar;
    bob.send(ids[1].clone(), "all is well")?;
    bob.push()?;
    back.sync()?;
    assert_eq!(said(&named_chat(&back, "Team")?), ["all is well"]);
    // the maker writes between the texts of the real members too
    for (text, waits) in [("x", 0), ("y", 0), ("z", 1)] {
        carol.send(ids[2].clone(), text)?;
        carol.push()?;
        bob.send(ids[1].clone(), "nothing is wrong")?;
        bob.push()?;
        back.sync()?;
        assert_eq!(back.returning()?, waits, "after {text}");
    }
    // it asks again, and the real answers are to both requests
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (2, 1));
    carol.sync()?;
    back.sync()?;
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (2, 0));
    dave.sync()?;
    dave.send(ids[3].clone(), "welcome back")?;
    sync_all(&mut [&mut dave, &mut back, &mut carol])?;
    assert_eq!(fixture.rotations(), 1);
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut dave, &ids[3]), (&mut back, &id))
}

/// Alice is back in the real group by the welcome of Carol, who wrote
/// this record.
fn after_a_text_of_the_maker(
    fixture: &Fixture,
) -> Result<(Client, Four, Blob)> {
    let (mut back, mut four) = lost_member(fixture)?;
    four.carol.sync()?;
    back.sync()?;
    four.carol.send(four.ids[2].clone(), "hello")?;
    four.carol.push()?;
    let text = last_record(fixture);
    back.sync()?;
    assert_eq!(said(&named_chat(&back, "Team")?), ["hello"]);
    Ok((back, four, text))
}

/// The client did not ask again, and the chat goes on.
fn is_in_the_group(
    fixture: &Fixture,
    back: &mut Client,
    (peer, own): (&mut Client, &str),
) -> Result<()> {
    back.sync()?;
    assert_eq!((requests(fixture), back.returning()?), (1, 0));
    let chat = named_chat(back, "Team")?;
    assert!(chat.returning.is_none() && chat.problem.is_none());
    peer.sync()?;
    both_talk((peer, own), (back, &chat.id))
}

#[test]
fn repeated_texts_are_no_sign_of_a_false_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four, text) = after_a_text_of_the_maker(&fixture)?;
    let Four { mut bob, mut carol, ids, .. } = four;
    for _ in 0..4 {
        append(&fixture, (&mut carol, &ids[2]), text.clone())?;
    }
    is_in_the_group(&fixture, &mut back, (&mut bob, &ids[1]))
}

#[test]
fn very_old_texts_are_no_sign_of_a_false_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four, _) = after_a_text_of_the_maker(&fixture)?;
    let Four { mut bob, mut carol, mut dave, ids, .. } = four;
    dave.sync()?;
    for text in ["x", "y", "z"] {
        dave.send(ids[3].clone(), text)?;
    }
    // more epochs than MLS keeps, before the texts of dave go out
    for name in ["1", "2", "3", "4", "5", "6"] {
        carol.set_own_name(ids[2].clone(), Some(name))?;
        carol.sync()?;
    }
    dave.push()?;
    back.sync()?;
    assert_eq!(said(&named_chat(&back, "Team")?), ["hello"]);
    is_in_the_group(&fixture, &mut back, (&mut bob, &ids[1]))
}

#[test]
fn a_removal_by_the_maker_ends_the_chat() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, mut dave, ids, .. } = four;
    bob.sync()?;
    back.sync()?;
    let id = named_chat(&back, "Team")?.id;
    let gone = back.root_of_chat(&id)?;
    bob.send(ids[1].clone(), "hello")?;
    bob.sync()?;
    bob.remove_member(ids[1].clone(), &gone)?;
    sync_all(&mut [&mut bob, &mut carol, &mut dave])?;
    // the texts are of an epoch that alice never sees
    carol.set_own_name(ids[2].clone(), Some("Carol"))?;
    sync_all(&mut [&mut bob, &mut carol, &mut dave])?;
    three_texts(&mut carol, &ids[2])?;
    three_texts(&mut dave, &ids[3])?;
    back.sync()?;
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    let chat = view(&back, &id)?;
    assert_eq!(chat.problem, Some(Problem::Removed));
    assert!(chat.returning.is_none());
    Ok(())
}

/// The maker takes the person out of its false group. The chat ends with
/// no new request, as an honest manager can do the same.
#[test]
fn a_removal_in_a_false_group_keeps_the_way_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, four) = lost_member(&fixture)?;
    let Four { mut bob, mut carol, mut dave, ids, .. } = four;
    let request = records(&fixture, b"IMRQ").pop().expect("a request");
    let kind = FalseAnswer::Pair;
    let lie = bob.go_into_false_group(&ids[1], request.data(), kind)?;
    append(&fixture, (&mut bob, &ids[1]), lie)?;
    settle(&mut [&mut back, &mut bob])?;
    let team = named_chat(&back, "Team")?;
    let maker = team.unproved.clone();
    assert!(maker.is_some());
    let gone = back.root_of_chat(&team.id)?;
    let commit = bob.removal_in_false_group(&ids[1], &gone)?;
    append(&fixture, (&mut bob, &ids[1]), commit)?;
    settle(&mut [&mut back])?;
    three_texts(&mut carol, &ids[2])?;
    settle(&mut [&mut back])?;
    drop(back);
    let mut back = fixture.reopen("new")?;
    back.sync()?;
    assert_eq!((requests(&fixture), back.returning()?), (1, 0));
    let chat = view(&back, &team.id)?;
    assert_eq!(chat.problem, Some(Problem::Removed));
    assert_eq!(chat.unproved, maker, "it names the maker");
    let file = file_of(&back)?;
    drop(back);
    let (mut third, done) = restored(&fixture, "third", &file, &words(7))?;
    assert_eq!(done.returning, 1);
    third.sync()?;
    carol.sync()?;
    settle(&mut [&mut third])?;
    let id = named_chat(&third, "Team")?.id;
    dave.sync()?;
    dave.send(ids[3].clone(), "welcome back")?;
    settle(&mut [&mut dave, &mut third, &mut carol])?;
    assert_eq!(third.returning()?, 0);
    assert_eq!(named_chat(&third, "Team")?.unproved, None);
    both_talk((&mut dave, &ids[3]), (&mut third, &id))
}

#[test]
fn a_new_file_keeps_the_manage_token_of_an_unproved_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, liar) =
        in_a_false_group(&fixture, FalseAnswer::Demoted)?;
    let Liar { mut carol, mut dave, ids, .. } = liar;
    let id = named_chat(&back, "Team")?.id;
    assert!(back.chat_manage(&id)?.is_none());
    let file = file_of(&back)?;
    drop(back);
    let (mut third, _) = restored(&fixture, "third", &file, &words(7))?;
    third.sync()?;
    carol.sync()?;
    third.sync()?;
    let id = named_chat(&third, "Team")?.id;
    assert!(third.chat_manage(&id)?.is_some());
    dave.sync()?;
    dave.send(ids[3].clone(), "welcome back")?;
    sync_all(&mut [&mut dave, &mut third, &mut carol])?;
    assert_eq!(fixture.rotations(), 1);
    both_talk((&mut dave, &ids[3]), (&mut third, &id))
}

#[test]
fn a_group_is_unproved_until_a_second_person_writes() -> Result<()> {
    wait(0);
    // alice is a plain member, or the only manager
    for manages in [false, true] {
        let fixture = Fixture::new()?;
        let four = four(&fixture)?;
        let Four { alice, mut bob, mut carol, dave, mut ids } = four;
        let (lost, mut maker, name) = if manages {
            (alice, bob, "a")
        } else {
            ids.swap(0, 1);
            bob.sync()?;
            (bob, alice, "b")
        };
        drop((lost, dave));
        fixture.register(name)?;
        let mut lost = fixture.reopen(name)?;
        lost.set_recovery_key(&words(7))?;
        let file = file_of(&lost)?;
        let id = view(&lost, &ids[0])?.id;
        let mine = lost.root_of_chat(&id)?;
        drop(lost);
        maker.set_own_name(ids[1].clone(), Some("Maker"))?;
        sync_all(&mut [&mut maker, &mut carol])?;
        let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
        assert_eq!(named_chat(&back, "Team")?.unproved, None, "waits");
        back.sync()?;
        maker.sync()?;
        back.sync()?;
        let shown = |client: &Client| -> Result<Option<String>> {
            Ok(named_chat(client, "Team")?.unproved)
        };
        let of_maker = {
            let chat = named_chat(&back, "Team")?;
            let mut all = chat.members.iter();
            let maker =
                all.find(|one| one.own_name.as_deref() == Some("Maker"));
            maker.expect("the maker").name.clone()
        };
        let maker_name = Some(of_maker);
        assert_eq!(shown(&back)?, maker_name);
        maker.send(ids[1].clone(), "all is well")?;
        maker.sync()?;
        back.sync()?;
        assert_eq!(said(&named_chat(&back, "Team")?), ["all is well"]);
        assert_eq!(shown(&back)?, maker_name);
        drop(back);
        let mut back = fixture.reopen("new")?;
        assert_eq!(shown(&back)?, maker_name);
        carol.sync()?;
        carol.send(ids[2].clone(), "welcome back")?;
        carol.sync()?;
        back.sync()?;
        assert_eq!(shown(&back)?, None);
        drop(back);
        let mut back = fixture.reopen("new")?;
        assert_eq!(shown(&back)?, None);
        // nobody else sees something of it
        sync_all(&mut [&mut back, &mut maker, &mut carol])?;
        assert_eq!(view(&carol, &ids[2])?.unproved, None);
        assert!(view(&maker, &ids[1])?.unproved.is_none());
        assert!(
            back.root_of_chat(&named_chat(&back, "Team")?.id)? == mine
        );
    }
    Ok(())
}

#[test]
fn a_false_group_that_is_lost_shows_no_maker() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (mut back, liar) = in_a_false_group(&fixture, FalseAnswer::Pair)?;
    let Liar { mut carol, ids, .. } = liar;
    assert!(named_chat(&back, "Team")?.unproved.is_some());
    three_texts(&mut carol, &ids[2])?;
    back.sync()?;
    let chat = named_chat(&back, "Team")?;
    assert_eq!(chat.returning, Some(ReturnState::Waiting));
    assert_eq!(chat.unproved, None, "it says that it comes back");
    Ok(())
}

#[test]
fn a_chat_of_two_persons_needs_no_proof() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, .. } = pair(&fixture)?;
    crate::group_of(&mut [&mut alice, &mut bob])?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    sync_all(&mut [&mut back, &mut bob])?;
    assert_eq!(back.returning()?, 0);
    for label in ["Bob", "Team"] {
        assert_eq!(named_chat(&back, label)?.unproved, None, "{label}");
    }
    Ok(())
}
