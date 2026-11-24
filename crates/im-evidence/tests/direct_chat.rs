mod common;

use anyhow::Result;
use common::{advance_server_clock, named, pump, Fault, Fixture};
use im_core::client::{Delivery, JoinProblem, Problem, Setup};
use im_wire::{Blob, Operation};

fn join_problem(error: anyhow::Error) -> Option<JoinProblem> {
    error.downcast_ref::<JoinProblem>().copied()
}

#[test]
fn contact_join_sync_gives_two_ready_chats() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    assert!(code.starts_with("tnom:"));
    bob.join(&code)?;
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    pump(&mut alice, &mut bob)?;
    for client in [&alice, &bob] {
        let snapshot = client.snapshot()?;
        assert_eq!(snapshot.chats.len(), 1);
        assert_eq!(snapshot.chats[0].setup, Setup::Ready);
    }
    Ok(())
}

#[test]
fn a_joiner_makes_no_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    for client in [&alice, &bob] {
        assert_eq!(client.snapshot()?.chats[0].setup, Setup::Ready);
    }
    // Only the chat log of the creator; the joiner asked for no log
    // and for no payment.
    assert_eq!(fixture.shared.count("create_log"), 1);
    assert_eq!(fixture.shared.count("post_join"), 1);
    assert_eq!(fixture.shared.count("answer"), 1);
    assert!(fixture.shared.count("fetch_answer") >= 1);
    Ok(())
}

#[test]
fn the_same_request_twice_adds_the_person_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    fixture.fault(Fault::DoubleJoin);
    bob.join(&code)?;
    fixture.fault(Fault::None);
    pump(&mut alice, &mut bob)?;
    let chat = alice.snapshot()?.chats[0].id.clone();
    alice.send(chat, "one text")?;
    pump(&mut alice, &mut bob)?;
    let messages = &bob.snapshot()?.chats[0].messages;
    assert_eq!(messages.len(), 1);
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    Ok(())
}

#[test]
fn a_used_code_fails_with_a_clear_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let error = carol.join(&code).unwrap_err();
    assert_eq!(join_problem(error), Some(JoinProblem::Used));
    assert!(carol.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn own_code_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let error = alice.join(&code).unwrap_err();
    assert_eq!(join_problem(error), Some(JoinProblem::OwnInvitation));
    Ok(())
}

#[test]
fn each_chat_has_its_own_identity() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    for number in 0..2 {
        let code =
            alice.create_contact(&named(&format!("Chat {number}")))?;
        bob.join(&code)?;
        pump(&mut alice, &mut bob)?;
    }
    for client in [&alice, &bob] {
        let chats = client.snapshot()?.chats;
        assert_eq!(chats.len(), 2);
        assert!(chats.iter().all(|chat| chat.setup == Setup::Ready));
        assert_ne!(chats[0].verification_code, chats[1].verification_code);
        assert_ne!(chats[0].label, chats[1].label);
    }
    // the creator has the chosen names, the joiner the random ones
    let labels: Vec<_> = alice
        .snapshot()?
        .chats
        .iter()
        .map(|chat| chat.label.clone())
        .collect();
    assert!(labels.contains(&"Chat 0".to_owned()));
    assert!(labels.contains(&"Chat 1".to_owned()));
    Ok(())
}

#[test]
fn verification_codes_match_on_both_sides() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, bob_chat) = fixture.pair()?;
    let left = alice.snapshot()?.chats[0].verification_code.clone();
    let right = bob.snapshot()?.chats[0].verification_code.clone();
    assert_eq!(left, right);
    assert!(!left.is_empty());
    alice.verify(alice_chat, &left)?;
    bob.verify(bob_chat, &right)?;
    Ok(())
}

#[test]
fn text_and_receipt_go_both_ways_on_the_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, bob_chat) = fixture.pair()?;
    alice.send(alice_chat, "привет")?;
    let sent = &alice.snapshot()?.chats[0].messages[0];
    assert_eq!(sent.delivery, Delivery::Queued);
    alice.sync()?;
    let sent = &alice.snapshot()?.chats[0].messages[0];
    assert_eq!(sent.delivery, Delivery::ServerAccepted);
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages[0].text, "привет");
    let sent = &alice.snapshot()?.chats[0].messages[0];
    assert_eq!(sent.delivery, Delivery::PeerReceived);
    bob.send(bob_chat, "ответ")?;
    pump(&mut alice, &mut bob)?;
    let messages = &alice.snapshot()?.chats[0].messages;
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].text, "ответ");
    assert_eq!(
        bob.snapshot()?.chats[0].messages[1].delivery,
        Delivery::PeerReceived
    );
    Ok(())
}

#[test]
fn a_resent_message_after_a_stop_shows_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat, "only once")?;
    fixture.fault(Fault::LoseAppendReply);
    assert!(alice.sync().is_err());
    assert_eq!(
        alice.snapshot()?.chats[0].messages[0].delivery,
        Delivery::Queued
    );
    drop(alice);
    fixture.fault(Fault::None);
    let mut alice = fixture.reopen("a")?;
    pump(&mut alice, &mut bob)?;
    let messages = &bob.snapshot()?.chats[0].messages;
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "only once");
    Ok(())
}

#[test]
fn a_bad_record_does_not_stop_later_records() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat.clone(), "first")?;
    alice.sync()?;
    let Some(Operation::Append { log, write, .. }) =
        fixture.shared.appends.lock().unwrap().last().cloned()
    else {
        panic!("expected an append");
    };
    fixture.mailbox().request(Operation::Append {
        log,
        write,
        record: Blob::new(vec![0, 1, 2, 3])?,
        record_hash: None,
    })?;
    alice.send(alice_chat, "second")?;
    pump(&mut alice, &mut bob)?;
    let texts: Vec<String> = bob.snapshot()?.chats[0]
        .messages
        .iter()
        .map(|message| message.text.clone())
        .collect();
    assert_eq!(texts, ["first", "second"]);
    Ok(())
}

#[test]
fn history_survives_reopen_with_a_cursor() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat, "kept")?;
    pump(&mut alice, &mut bob)?;
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    pump(&mut alice, &mut bob)?;
    let messages = &bob.snapshot()?.chats[0].messages;
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "kept");
    Ok(())
}

#[test]
fn missed_records_after_retention_mark_the_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat.clone(), "seen")?;
    pump(&mut alice, &mut bob)?;
    alice.send(alice_chat.clone(), "missed")?;
    alice.sync()?;
    advance_server_clock(15 * 24 * 60 * 60);
    alice.send(alice_chat, "late")?;
    alice.sync()?;
    bob.sync()?;
    let chat = &bob.snapshot()?.chats[0];
    assert_eq!(chat.problem, Some(Problem::RetentionExpired));
    Ok(())
}

#[test]
fn a_temporary_service_failure_keeps_the_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat, "kept through a fault")?;
    fixture.fault(Fault::Unavailable);
    assert!(alice.sync().is_err());
    let chat = &alice.snapshot()?.chats[0];
    assert_eq!(chat.messages[0].delivery, Delivery::Queued);
    fixture.fault(Fault::None);
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 1);
    assert_eq!(alice.snapshot()?.chats[0].problem, None);
    Ok(())
}

#[test]
fn an_expired_code_adds_nobody() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    drop(alice);
    fixture.edit_state("a", |state| {
        state["chats"][0]["stage"]["expires_at"] = 1.into();
    })?;
    let mut alice = fixture.reopen("a")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(alice.snapshot()?.chats[0].setup, Setup::Expired);
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    Ok(())
}

#[test]
fn a_refused_answer_closes_the_chat_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    fixture.fault(Fault::RejectAnswers);
    let _ = alice.sync();
    let chat = &alice.snapshot()?.chats[0];
    assert_eq!(chat.setup, Setup::Expired);
    assert!(chat.problem.is_some());
    let count = fixture.shared.count("answer");
    alice.sync()?;
    assert_eq!(fixture.shared.count("answer"), count);
    Ok(())
}

#[test]
fn a_changed_key_blocks_incoming_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, bob, alice_chat, bob_chat) = fixture.pair()?;
    let code = bob.snapshot()?.chats[0].verification_code.clone();
    let mut bob = bob;
    bob.verify(bob_chat, &code)?;
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["candidate"] =
            "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
    })?;
    let mut bob = fixture.reopen("b")?;
    alice.send(alice_chat, "after the change")?;
    pump(&mut alice, &mut bob)?;
    assert!(bob.snapshot()?.chats[0].messages.is_empty());
    Ok(())
}

#[test]
fn a_rate_limited_message_is_sent_later() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send(alice_chat.clone(), "first")?;
    alice.sync()?;
    let Some(Operation::Append { log, write, .. }) =
        fixture.shared.appends.lock().unwrap().last().cloned()
    else {
        panic!("expected an append");
    };
    let mailbox = &mut fixture.mailbox();
    for _ in 0..300 {
        let _ = mailbox.request(Operation::Append {
            log: log.clone(),
            write: write.clone(),
            record: Blob::new(vec![9])?,
            record_hash: None,
        });
    }
    alice.send(alice_chat, "later")?;
    assert!(alice.sync().is_err());
    let messages = &alice.snapshot()?.chats[0].messages;
    assert_eq!(messages[1].delivery, Delivery::Queued);
    advance_server_clock(61);
    pump(&mut alice, &mut bob)?;
    let texts: Vec<String> = bob.snapshot()?.chats[0]
        .messages
        .iter()
        .map(|message| message.text.clone())
        .collect();
    assert_eq!(texts, ["first", "later"]);
    Ok(())
}

#[test]
fn a_peer_deletes_an_own_direct_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, bob_chat) = fixture.pair()?;
    alice.send(alice_chat.clone(), "regret")?;
    pump(&mut alice, &mut bob)?;
    let chat = bob.snapshot()?.chats.remove(0);
    assert_eq!(chat.messages[0].text, "regret");
    assert!(!chat.messages[0].can_delete);
    let own = alice.snapshot()?.chats.remove(0).messages.remove(0);
    alice.delete_message(alice_chat, &own.id)?;
    pump(&mut alice, &mut bob)?;
    let message = bob.snapshot()?.chats.remove(0).messages.remove(0);
    assert!(message.deleted);
    assert!(message.text.is_empty());
    let _ = bob_chat;
    Ok(())
}

#[test]
fn a_peer_cannot_delete_the_other_peers_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, bob_chat) = fixture.pair()?;
    alice.send(alice_chat, "mine")?;
    pump(&mut alice, &mut bob)?;
    let message = bob.snapshot()?.chats.remove(0).messages.remove(0);
    assert!(bob.delete_message(bob_chat.clone(), &message.id).is_err());
    bob.delete_message_unchecked(bob_chat, &message.id)?;
    pump(&mut alice, &mut bob)?;
    let own = alice.snapshot()?.chats.remove(0).messages.remove(0);
    assert_eq!(own.text, "mine");
    assert!(!own.deleted);
    Ok(())
}

#[test]
fn events_a_record_of_an_unknown_kind_gives_a_newer_line() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = fixture.pair()?;
    alice.send_raw_app(alice_chat, br#"{"kind":"poll","version":1}"#)?;
    pump(&mut alice, &mut bob)?;
    let messages = &bob.snapshot()?.chats[0].messages;
    assert_eq!(messages.len(), 1);
    let line = messages[0].event.as_deref().unwrap_or_default();
    assert!(line
        .ends_with("sent a message from a newer version; update the app"));
    Ok(())
}

fn noted(name: &str, note: &str) -> im_core::client::NewDirect {
    im_core::client::NewDirect {
        name: name.to_owned(),
        note: Some(note.to_owned()),
    }
}

#[test]
fn a_new_direct_chat_has_the_name_of_its_creator() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("  Bob from work  "))?;
    // the creator sees the name at once, also before the join
    assert_eq!(alice.snapshot()?.chats[0].label, "Bob from work");
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(alice.snapshot()?.chats[0].label, "Bob from work");
    // an empty, blank, or bad name fails before anything is made
    let logs = fixture.shared.count("create_log");
    for bad in ["", "   ", "a\nb", &"x".repeat(100)] {
        assert!(alice.create_contact(&named(bad)).is_err(), "{bad:?}");
        assert!(alice.create_invitation(&named(bad)).is_err());
    }
    assert!(alice.create_contact(&noted("Ann", "a\nb")).is_err());
    assert_eq!(fixture.shared.count("create_log"), logs);
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    Ok(())
}

#[test]
fn the_receiver_sees_the_note_before_it_joins() -> Result<()> {
    use im_core::client::{preview_code, CodePreview};
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&noted("Bob", "Ann from the club"))?;
    assert_eq!(
        preview_code(&code),
        Ok(CodePreview::Direct {
            note: Some("Ann from the club".into()),
            access: false
        })
    );
    // the note is not the name
    assert_ne!(alice.snapshot()?.chats[0].label, "Ann from the club");
    Ok(())
}

#[test]
fn the_receiver_chat_is_named_by_the_note() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&noted("Bob", "Ann from the club"))?;
    bob.join(&code)?;
    // the chat has the note as its name at once, and keeps it
    assert_eq!(bob.snapshot()?.chats[0].label, "Ann from the club");
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].label, "Ann from the club");
    assert_eq!(alice.snapshot()?.chats[0].label, "Bob");
    // the receiver can rename it
    let id = bob.snapshot()?.chats[0].id.clone();
    bob.rename(id, "Ann")?;
    assert_eq!(bob.snapshot()?.chats[0].label, "Ann");
    Ok(())
}

#[test]
fn a_code_with_no_note_gives_a_random_name() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Bob"))?;
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    // no label is set; the local name is the one that the client
    // makes, never the old fallback text of a chat with no name.
    let label = bob.snapshot()?.chats[0].label.clone();
    assert!(label.starts_with("peer "), "{label}");
    assert_ne!(label, "new chat");
    assert_ne!(alice.snapshot()?.chats[0].label, "new chat");
    Ok(())
}
