//! Two restores of one file: the last one is the client of the person,
//! and the first one stops.

use super::access::{team, Team};
use super::*;
use crate::common::devices::{link, settle};
use im_core::client::{ClientProblem, Delivery, Problem};

/// The problem that a refused action names.
pub(super) fn problem_of<T>(result: Result<T>) -> Option<Problem> {
    let error = result.err()?;
    error.downcast_ref::<ClientProblem>().map(|problem| problem.0)
}

/// The laptop and the phone each wrote a request, and `peers` answered
/// both. No one of the two read an answer.
fn two_restores(
    fixture: &Fixture,
    file: &[u8],
    peers: &mut [&mut Client],
) -> Result<(Client, Client)> {
    let (mut laptop, _) = restored(fixture, "laptop", file, &words(7))?;
    laptop.sync()?;
    for peer in peers.iter_mut() {
        peer.sync()?;
    }
    Client::advance_clock(60);
    let (mut phone, _) = restored(fixture, "phone", file, &words(7))?;
    phone.sync()?;
    for peer in peers.iter_mut() {
        peer.sync()?;
    }
    assert_eq!(crate::answers(fixture), 2);
    Ok((laptop, phone))
}

/// The laptop is replaced, sends nothing, and stays so after a start.
/// The phone has the tokens, and it talks with each peer.
fn the_phone_wins(
    fixture: &Fixture,
    label: &str,
    (mut laptop, mut phone): (Client, Client),
    peers: &mut [(&mut Client, &str)],
) -> Result<()> {
    laptop.sync()?;
    let replaced = |client: &Client| -> Result<()> {
        let chat = named_chat(client, label)?;
        assert_eq!(chat.problem, Some(Problem::Replaced));
        assert!(chat.returning.is_none());
        Ok(())
    };
    replaced(&laptop)?;
    assert_eq!(fixture.rotations(), 0);
    let id = named_chat(&phone, label)?.id;
    for round in 0..3 {
        phone.sync()?;
        for (peer, own) in peers.iter_mut() {
            peer.send((*own).to_owned(), &format!("round {round}"))?;
            peer.sync()?;
        }
        laptop.sync()?;
        replaced(&laptop)?;
    }
    drop(laptop);
    let mut laptop = fixture.reopen("laptop")?;
    laptop.sync()?;
    replaced(&laptop)?;
    let own = named_chat(&laptop, label)?.id;
    let refused = problem_of(laptop.send(own.clone(), "no"));
    assert_eq!(refused, Some(Problem::Replaced));
    phone.sync()?;
    assert_eq!(fixture.rotations(), 1, "only the phone changed them");
    let id = if phone.snapshot()?.chats.iter().any(|c| c.id == id) {
        id
    } else {
        named_chat(&phone, label)?.id
    };
    for (peer, own) in peers.iter_mut() {
        both_talk((&mut **peer, *own), (&mut phone, &id))?;
        assert!(peer.log_write(own)?.1 == phone.log_write(&id)?.1);
    }
    assert!(phone.chat_manage(&id)?.is_some());
    // the laptop can delete the chat, and the log stays
    laptop.leave(own)?;
    laptop.sync()?;
    assert!(laptop.snapshot()?.chats.iter().all(|c| c.label != label));
    for (peer, own) in peers.iter_mut() {
        both_talk((&mut **peer, *own), (&mut phone, &id))?;
    }
    Ok(())
}

#[test]
fn the_last_restore_keeps_a_direct_chat() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let both = two_restores(&fixture, &file, &mut [&mut bob])?;
    the_phone_wins(&fixture, "Bob", both, &mut [(&mut bob, &b)])
}

#[test]
fn the_last_restore_keeps_an_owned_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    drop(alice);
    let peers = &mut [&mut bob, &mut carol];
    let both = two_restores(&fixture, &file, peers)?;
    let peers = &mut [(&mut bob, &ids[1][..]), (&mut carol, &ids[2][..])];
    the_phone_wins(&fixture, "Team", both, peers)
}

#[test]
fn a_replaced_client_drops_what_waits() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let (mut laptop, _) = restored(&fixture, "laptop", &file, &words(7))?;
    sync_all(&mut [&mut laptop, &mut bob])?;
    let id = named_chat(&laptop, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut laptop, &id))?;
    let file = file_of(&laptop)?;
    Client::advance_clock(60);
    let (mut phone, _) = restored(&fixture, "phone", &file, &words(7))?;
    sync_all(&mut [&mut phone, &mut bob])?;
    let rotations = fixture.rotations();
    laptop.send(id.clone(), "too late")?;
    laptop.sync()?;
    laptop.sync()?;
    let chat = view(&laptop, &id)?;
    assert_eq!(chat.problem, Some(Problem::Replaced));
    let late = chat.messages.iter().find(|m| m.text == "too late");
    assert_eq!(late.map(|m| m.delivery), Some(Delivery::Failed));
    assert_eq!(fixture.rotations(), rotations);
    let id = named_chat(&phone, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut phone, &id))?;
    assert!(!said(&named_chat(&phone, "Bob")?).contains(&"too late"));
    Ok(())
}

#[test]
fn a_replaced_group_goes_from_each_old_device() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Team { mut alice, mut bob, mut carol, ids } = team(&fixture)?;
    alice.set_link_pause(std::time::Duration::ZERO);
    let mut phone = fixture.client("phone")?;
    let others = &mut [&mut bob, &mut carol];
    link(&mut alice, &mut phone, others, "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    alice.set_recovery_key(&words(7))?;
    let file = file_of(&alice)?;
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    sync_all(&mut [&mut back, &mut bob])?;
    settle(&mut [&mut alice, &mut phone])?;
    let old = named_chat(&phone, "Team")?;
    assert_eq!(old.problem, Some(Problem::Replaced));
    alice.leave(ids[0].clone())?;
    settle(&mut [&mut alice, &mut phone])?;
    drop(phone);
    // it is deleted, not hidden, and nothing goes into the log
    let state = fixture.read_state("phone")?;
    assert_eq!(state["chats"].as_array().unwrap().len(), 0);
    let id = named_chat(&back, "Team")?.id;
    both_talk((&mut bob, &ids[1]), (&mut back, &id))?;
    assert_eq!(bob.leaf_count(&ids[1])?, 3);
    Ok(())
}
