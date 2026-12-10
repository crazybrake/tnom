//! Saved messages: notes to self, the same on each own device.
mod common;
use anyhow::Result;
use common::devices::{contact, link, settle};
use common::{Fault, Fixture};
use im_core::client::{ChatView, Client};
use std::time::Duration;

fn saved(client: &Client) -> Result<ChatView> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.saved).cloned();
    chat.ok_or_else(|| anyhow::anyhow!("no saved chat"))
}

fn notes(client: &Client) -> Result<Vec<String>> {
    let chat = saved(client)?;
    let texts = chat.messages.iter().map(|m| m.text.clone());
    Ok(texts.filter(|text| !text.is_empty()).collect())
}

/// Alice with a linked phone and a contact bob.
fn linked(fixture: &Fixture) -> Result<(Client, Client, Client)> {
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(fixture, &mut alice, "b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Ok((alice, phone, bob))
}

#[test]
fn a_note_shows_on_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    alice.send(chat, "buy milk")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(notes(&phone)?, vec!["buy milk".to_owned()]);
    let note = &saved(&phone)?.messages[0];
    assert!(note.outgoing);
    Ok(())
}

#[test]
fn notes_of_two_devices_show_on_both() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let a_saved = alice.saved_chat()?;
    let p_saved = phone.saved_chat()?;
    alice.send(a_saved, "from alice")?;
    phone.send(p_saved, "from phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let mut a = notes(&alice)?;
    let mut p = notes(&phone)?;
    a.sort();
    p.sort();
    assert_eq!(a, vec!["from alice".to_owned(), "from phone".to_owned()]);
    assert_eq!(a, p);
    Ok(())
}

#[test]
fn a_deleted_note_goes_on_both() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    let id = alice.send(chat.clone(), "secret note")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    alice.delete_message(chat, &id)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(notes(&alice)?.is_empty());
    assert!(notes(&phone)?.is_empty());
    Ok(())
}

#[test]
fn the_saved_chat_is_first_and_has_no_peer() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _phone, _bob) = linked(&fixture)?;
    let id = alice.saved_chat()?;
    alice.send(id.clone(), "note")?;
    let snapshot = alice.snapshot()?;
    let first = &snapshot.chats[0];
    assert!(first.saved);
    assert_eq!(first.id, id);
    assert_eq!(first.label, "Saved messages");
    assert_eq!(first.unread, 0);
    assert!(first.members.is_empty());
    assert!(first.verification_code.is_empty());
    assert_eq!(snapshot.chats.iter().filter(|c| c.saved).count(), 1);
    Ok(())
}

#[test]
fn a_profile_with_no_self_group_makes_it_at_the_first_note() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    assert!(!alice.snapshot()?.has_self);
    let chat = alice.saved_chat()?;
    alice.send(chat, "first")?;
    assert!(alice.snapshot()?.has_self);
    assert_eq!(notes(&alice)?, vec!["first".to_owned()]);
    Ok(())
}

#[test]
fn a_note_waits_for_the_network() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    fixture.fault(Fault::LoseAppendReply);
    let _ = alice.send(chat, "later");
    fixture.fault(Fault::None);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(notes(&phone)?, vec!["later".to_owned()]);
    assert_eq!(notes(&alice)?, vec!["later".to_owned()]);
    Ok(())
}

#[test]
fn the_saved_chat_is_not_offered() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let chat = alice.saved_chat()?;
    alice.send(chat, "before the link")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    // the phone has the chat with bob, and a saved chat only when a note
    // or the history brings it, never by an offer
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.iter().filter(|c| !c.saved).count(), 1);
    assert!(chats.iter().filter(|c| c.saved).count() <= 1);
    Ok(())
}

#[test]
fn a_profile_has_no_saved_chat_before_its_first_use() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, phone, _bob) = linked(&fixture)?;
    assert!(alice.snapshot()?.chats.iter().all(|c| !c.saved));
    assert!(phone.snapshot()?.chats.iter().all(|c| !c.saved));
    Ok(())
}

fn numbered(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("note {n}")).collect()
}

#[test]
fn a_new_device_gets_the_saved_messages() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let chat = alice.saved_chat()?;
    for text in numbered(20) {
        alice.send(chat.clone(), &text)?;
    }
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    assert_eq!(notes(&phone)?, numbered(20));
    Ok(())
}

#[test]
fn get_older_messages_brings_missed_notes() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    for text in numbered(5) {
        alice.send(chat.clone(), &text)?;
    }
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(notes(&phone)?, numbered(5));
    // the self log kept them no more when the phone was away
    phone.drop_saved_notes(3)?;
    assert_eq!(notes(&phone)?.len(), 2);
    phone.ask_history()?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    assert_eq!(notes(&phone)?, numbered(5));
    Ok(())
}

#[test]
fn a_note_too_large_for_a_record_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    let over = "a".repeat(im_wire::MAX_TEXT + 1);
    assert!(alice.send(chat.clone(), &over).is_err());
    // control characters grow six times in JSON: the largest text of
    // them still fits a record of the self group
    let largest = "\u{1}".repeat(im_wire::MAX_TEXT);
    alice.send(chat.clone(), &largest)?;
    alice.send(chat, "after")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(notes(&phone)?, vec![largest, "after".to_owned()]);
    Ok(())
}

#[test]
fn the_saved_chat_needs_no_verification() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.saved_chat()?;
    let chat = saved(&alice)?;
    assert_eq!(chat.verification, im_core::client::Verification::Verified);
    Ok(())
}

#[test]
fn a_note_deleted_before_it_went_never_leaves() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = linked(&fixture)?;
    let chat = alice.saved_chat()?;
    fixture.fault(Fault::Down);
    let id = alice.send(chat.clone(), "typed offline")?;
    alice.delete_message(chat, &id)?;
    // only the delete waits; the note itself is gone from the outbox
    assert_eq!(alice.self_outbox_len()?, 1);
    fixture.fault(Fault::None);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    // the phone never got the note, so it has no saved chat at all
    assert!(phone.snapshot()?.chats.iter().all(|c| !c.saved));
    Ok(())
}

#[test]
fn the_saved_chat_cannot_be_left_deleted_or_renamed() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let chat = alice.saved_chat()?;
    alice.send(chat.clone(), "keep me")?;
    assert!(alice.leave(chat.clone()).is_err());
    assert!(alice.delete_here(chat.clone()).is_err());
    assert!(alice.rename(chat, "x").is_err());
    assert_eq!(notes(&alice)?, vec!["keep me".to_owned()]);
    Ok(())
}
