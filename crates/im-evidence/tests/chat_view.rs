mod common;

use anyhow::Result;
use common::{named, pump, Fault, Fixture};
use im_core::client::JoinProblem;
use im_core::vault::Vault;

#[test]
fn snapshot_exposes_message_time() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    alice.send(chat, "hello")?;
    pump(&mut alice, &mut bob)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let snapshot = bob.snapshot()?;
    let message = &snapshot.chats[0].messages[0];
    assert!(message.timestamp > now - 300 && message.timestamp <= now + 5);
    Ok(())
}

#[test]
fn rename_changes_label_and_survives_reopen() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, bob, chat, _) = fixture.pair()?;
    alice.rename(chat, "Боб Иванов")?;
    assert_eq!(alice.snapshot()?.chats[0].label, "Боб Иванов");
    assert!(bob.snapshot()?.chats[0].label.starts_with("peer "));
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert_eq!(alice.snapshot()?.chats[0].label, "Боб Иванов");
    Ok(())
}

#[test]
fn rename_refuses_empty_too_long_and_control_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    let before = alice.snapshot()?.chats[0].label.clone();
    let long = "x".repeat(65);
    let refused =
        ["", "   ", long.as_str(), "a\nb", "a\u{202e}b", "\u{1b}[31m"];
    for name in refused {
        assert!(alice.rename(chat.clone(), name).is_err(), "{name:?}");
        assert_eq!(alice.snapshot()?.chats[0].label, before);
    }
    alice.rename(chat, &"x".repeat(64))?;
    Ok(())
}

#[test]
fn incoming_messages_are_unread_until_marked() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, bob_chat) = fixture.pair()?;
    alice.send(chat.clone(), "one")?;
    alice.send(chat, "two")?;
    pump(&mut alice, &mut bob)?;
    let view = bob.snapshot()?.chats[0].clone();
    assert_eq!(view.unread, 2);
    assert_eq!(view.first_unread, Some(0));
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 2);
    bob.mark_read(bob_chat)?;
    let view = bob.snapshot()?.chats[0].clone();
    assert_eq!(view.unread, 0);
    assert_eq!(view.first_unread, None);
    drop(bob);
    let bob = fixture.reopen("b")?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 0);
    Ok(())
}

#[test]
fn deleting_unread_direct_text_updates_the_count() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, bob_chat) = fixture.pair()?;
    let message = alice.send(chat.clone(), "unread")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 1);
    alice.delete_message(chat, &message)?;
    pump(&mut alice, &mut bob)?;
    let snapshot = bob.snapshot()?;
    assert_eq!(snapshot.chats[0].unread, 0);
    assert_eq!(snapshot.chats[0].first_unread, None);
    bob.mark_read(bob_chat)?;
    assert_eq!(bob.snapshot()?.chats[0].unread, 0);
    Ok(())
}

#[test]
fn outgoing_messages_do_not_count_as_unread() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    alice.send(chat, "hello")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(alice.snapshot()?.chats[0].unread, 0);
    Ok(())
}

fn join_problem(error: anyhow::Error) -> Option<JoinProblem> {
    error.downcast_ref::<JoinProblem>().copied()
}

#[test]
fn joining_your_own_invitation_names_the_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let invitation = alice.create_contact(&named("Chat"))?;
    let error = alice.join(&invitation).unwrap_err();
    assert_eq!(join_problem(error), Some(JoinProblem::OwnInvitation));
    Ok(())
}

#[test]
fn joining_a_damaged_invitation_names_the_reason() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let invitation = alice.create_contact(&named("Chat"))?;
    for text in
        ["tnom:abc", "not a code", &invitation[..invitation.len() / 2]]
    {
        let error = bob.join(text).unwrap_err();
        assert_eq!(join_problem(error), Some(JoinProblem::Invalid));
    }
    Ok(())
}

/// The pin names the gateway: a code with another endpoint of a known
/// pin joins on that gateway and adds none.
#[test]
fn a_code_with_a_known_pin_uses_that_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let vault =
        Vault::create(&fixture.root.path().join("b"), common::PASSWORD)?;
    let mut connection = fixture.connection();
    connection.endpoint = "localhost:1".into();
    let mut bob = im_core::client::Client::initialize(
        vault,
        im_core::client::single(fixture.mailbox()),
        connection,
        fixture.enrollment.clone(),
    )?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    let seen = bob.snapshot()?;
    assert_eq!(seen.gateways.len(), 1);
    assert_eq!(seen.chats[0].gateway, "localhost");
    Ok(())
}

#[test]
fn the_last_chat_stays_in_the_encrypted_profile() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    assert_eq!(alice.snapshot()?.last_chat, None);
    alice.set_last_chat(Some(chat.clone()))?;
    drop(alice);
    let alice = fixture.reopen("a")?;
    let last = alice.snapshot()?.last_chat;
    assert_eq!(last.as_deref(), Some(chat.as_str()));
    drop(alice);
    // the chat ID is in no profile file as plain text.
    for entry in std::fs::read_dir(fixture.root.path().join("a"))? {
        let bytes = std::fs::read(entry?.path())?;
        let plain =
            bytes.windows(chat.len()).any(|w| w == chat.as_bytes());
        assert!(!plain, "the chat ID is in a profile file");
    }
    let mut alice = fixture.reopen("a")?;
    alice.set_last_chat(None)?;
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert_eq!(alice.snapshot()?.last_chat, None);
    assert!(alice.snapshot()?.chats.iter().any(|view| view.id == chat));
    Ok(())
}

#[test]
fn deleting_a_direct_chat_tells_the_peer() -> Result<()> {
    use im_core::client::{Problem, Setup};
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, bob_chat) = fixture.pair()?;
    alice.send(chat.clone(), "bye")?;
    pump(&mut alice, &mut bob)?;
    bob.mark_read(bob_chat.clone())?;
    bob.set_draft(bob_chat.clone(), "unfinished")?;
    assert_eq!(alice.stored_groups()?, 1);
    alice.leave(chat)?;
    assert!(alice.snapshot()?.chats.is_empty());
    // The keys and the log tokens go with the chat.
    assert_eq!(alice.stored_groups()?, 0);
    pump(&mut alice, &mut bob)?;
    let seen = bob.snapshot()?.chats.remove(0);
    let lines: Vec<String> =
        seen.messages.iter().filter_map(|m| m.event.clone()).collect();
    assert_eq!(lines, ["The other person left the chat"]);
    // The history stays until bob deletes the chat too.
    assert_eq!(seen.messages[0].text, "bye");
    assert_eq!(seen.setup, Setup::Expired);
    assert_eq!(seen.problem, Some(Problem::PeerLeft));
    assert_eq!(seen.unread, 0);
    assert_eq!(seen.draft, "unfinished");
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    assert_eq!(bob.snapshot()?.chats[0].draft, "unfinished");
    assert!(bob.send(bob_chat.clone(), "anyone?").is_err());
    let before = fixture.shared.appends.lock().unwrap().len();
    bob.leave(bob_chat)?;
    assert!(bob.snapshot()?.chats.is_empty());
    assert_eq!(bob.stored_groups()?, 0);
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), before);
    Ok(())
}

#[test]
fn a_direct_chat_on_a_server_that_is_off_is_deleted_here() -> Result<()> {
    use im_core::client::ChatServerDown;
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, _) = fixture.pair()?;
    pump(&mut alice, &mut bob)?;
    fixture.fault(Fault::Down);
    let error = alice.leave(chat.clone()).unwrap_err();
    assert!(error.downcast_ref::<ChatServerDown>().is_some(), "{error:#}");
    assert_eq!(
        alice.snapshot()?.chats.len(),
        1,
        "a failed leave keeps it"
    );
    alice.delete_here(chat)?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(alice.stored_groups()?, 0);
    drop(alice);
    fixture.fault(Fault::None);
    let alice = fixture.reopen("a")?;
    assert!(alice.snapshot()?.chats.is_empty(), "the delete is saved");
    Ok(())
}
