//! The proof that a restored client is in the real group: a record of a
//! known person that did not make the welcome.

use super::lies::{
    in_a_false_group, last_record, lost_member, three_texts, Liar,
};
use super::repeat::{append, requests};
use super::*;
use crate::Four;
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
