mod common;

use anyhow::Result;
use common::devices::{
    contact, events, from_link, group_of, link, once, only_chat, settle,
    stock_of, sync_all, texts,
};
use common::{named, Fixture, PASSWORD};
use im_core::client::{Client, Problem, Verification};
use im_core::group::Role;
use std::time::Duration;

#[test]
fn clearing_an_own_name_does_not_restore_a_linked_leaf_name() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.set_own_name(ids[0].clone(), Some("First name"))?;
    settle(&mut [&mut alice, &mut bob])?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    alice.send(ids[0].clone(), "Before the name edit")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    alice.set_own_name(ids[0].clone(), Some("Latest name"))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(
        alice.snapshot()?.chats[0].own_name.as_deref(),
        Some("Latest name")
    );
    let peer = bob.snapshot()?;
    assert_eq!(
        peer.chats[0]
            .messages
            .iter()
            .find(|m| m.text == "Before the name edit")
            .unwrap()
            .sender_own_name
            .as_deref(),
        Some("Latest name")
    );
    alice.set_own_name(ids[0].clone(), None)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(alice.snapshot()?.chats[0].own_name, None);
    assert_eq!(phone.snapshot()?.chats[0].own_name, None);
    let peer = bob.snapshot()?;
    assert_eq!(
        peer.chats[0]
            .messages
            .iter()
            .find(|m| m.text == "Before the name edit")
            .unwrap()
            .sender_own_name,
        None
    );
    assert_eq!(
        bob.snapshot()?.chats[0]
            .members
            .iter()
            .find(|m| !m.own)
            .unwrap()
            .own_name,
        None
    );
    let p_group = only_chat(&phone)?;
    phone.set_own_name(p_group.clone(), Some("Phone name"))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(
        alice.snapshot()?.chats[0].own_name.as_deref(),
        Some("Phone name")
    );
    phone.set_own_name(p_group, None)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(alice.snapshot()?.chats[0].own_name, None);
    let mut tablet = fixture.client("a3")?;
    link(&mut alice, &mut tablet, &mut [&mut phone, &mut bob], "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(tablet.snapshot()?.chats[0].own_name, None);
    let t_group = only_chat(&tablet)?;
    tablet.set_own_name(t_group.clone(), Some("Tablet name"))?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(
        phone.snapshot()?.chats[0].own_name.as_deref(),
        Some("Tablet name")
    );
    tablet.set_own_name(t_group, None)?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats[0].own_name, None);
    Ok(())
}

#[test]
fn an_updated_reader_refreshes_cached_names_on_open() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.set_own_name(ids[0].clone(), Some("Latest name"))?;
    settle(&mut [&mut alice, &mut bob])?;
    drop(bob);
    let mut stale = serde_json::Value::Null;
    fixture.edit_state("b", |state| {
        stale = state["chats"][0]["own_names"][0].clone();
        stale[1] = "Stale cached name".into();
        state["chats"][0]["own_names"][0] = stale.clone();
    })?;
    let mut bob = fixture.reopen("b")?;
    let peer = bob.snapshot()?;
    assert_eq!(
        peer.chats[0]
            .members
            .iter()
            .find(|m| !m.own)
            .unwrap()
            .own_name
            .as_deref(),
        Some("Latest name")
    );
    alice.set_own_name(ids[0].clone(), None)?;
    settle(&mut [&mut alice, &mut bob])?;
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["own_names"] = serde_json::json!([stale]);
    })?;
    let bob = fixture.reopen("b")?;
    assert_eq!(
        bob.snapshot()?.chats[0]
            .members
            .iter()
            .find(|m| !m.own)
            .unwrap()
            .own_name,
        None
    );
    Ok(())
}

#[test]
fn a_chat_made_after_the_link_reaches_the_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    bob.send(b_chat.clone(), "to both")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to both".to_owned(), false);
    assert!(texts(&alice, &a_chat)?.contains(&got));
    assert!(texts(&phone, &p_chat)?.contains(&got));
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let sent = ("from the phone".to_owned(), true);
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    assert!(texts(&alice, &a_chat)?.contains(&sent));
    assert!(alice.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn the_primary_sees_the_caps_the_peer_named_in_a_chat_of_the_phone(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_chat = only_chat(&alice)?;
    assert!(phone.chat_has(&p_chat, "access-v1")?);
    assert!(alice.chat_has(&a_chat, "access-v1")?);
    assert!(alice.chat_has(&a_chat, "devices-v1")?);
    Ok(())
}

#[test]
fn a_group_made_after_the_link_reaches_the_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    let chat = &phone.snapshot()?.chats[0];
    assert_eq!(chat.members.len(), 2);
    bob.send(ids[1].clone(), "to all")?;
    phone.send(p_group.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to all".to_owned(), false);
    let sent = ("from the phone".to_owned(), true);
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&alice, &ids[0])?.contains(&got));
    assert!(texts(&phone, &p_group)?.contains(&got));
    assert!(texts(&alice, &ids[0])?.contains(&sent));
    assert!(texts(&bob, &ids[1])?.contains(&seen));
    Ok(())
}

#[test]
fn a_chat_made_on_the_second_device_reaches_the_primary() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_chat = only_chat(&alice)?;
    bob.send(b_chat.clone(), "from bob")?;
    phone.send(p_chat.clone(), "from phone")?;
    alice.send(a_chat.clone(), "from alice")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let by_bob = ("from bob".to_owned(), false);
    let by_phone = ("from phone".to_owned(), true);
    let by_alice = ("from alice".to_owned(), true);
    for (client, id) in [(&alice, &a_chat), (&phone, &p_chat)] {
        assert!(texts(client, id)?.contains(&by_bob));
    }
    assert!(texts(&alice, &a_chat)?.contains(&by_phone));
    assert!(texts(&alice, &a_chat)?.contains(&by_alice));
    assert!(texts(&phone, &p_chat)?.contains(&by_phone));
    assert!(texts(&phone, &p_chat)?.contains(&by_alice));
    let seen = ("from phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    assert_eq!(alice.arrivals()?, 0);
    Ok(())
}

#[test]
fn a_group_joined_on_the_second_device_reaches_the_primary() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let group = bob.create_group("Team")?;
    let code = bob.create_invite(group.clone(), once())?;
    let p_group = phone.join(&code)?;
    sync_all(&mut [&mut bob, &mut phone])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_group = only_chat(&alice)?;
    let chat = &bob.snapshot()?.chats[0];
    let person = chat.members.iter().find(|m| !m.own).unwrap();
    assert_eq!(chat.members.len(), 2);
    assert_eq!(person.devices, 2);
    phone.send(p_group.clone(), "from the phone")?;
    bob.send(group.clone(), "from bob")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let by_bob = ("from bob".to_owned(), false);
    assert!(texts(&alice, &a_group)?.contains(&by_bob));
    let sent = ("from the phone".to_owned(), true);
    assert!(texts(&alice, &a_group)?.contains(&sent));
    Ok(())
}

#[test]
fn a_third_device_gets_a_chat_of_the_second() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    let mut tablet = fixture.client("a3")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    link(&mut alice, &mut tablet, &mut [&mut phone], "Tablet")?;
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    let mut all = [&mut alice, &mut phone, &mut tablet, &mut bob];
    settle(&mut all)?;
    only_chat(&tablet)?;
    only_chat(&alice)?;
    // The primary offered the chat to the tablet only: the phone
    // made it.
    assert_eq!(alice.transfer_count()?, 1);
    assert_eq!(phone.arrivals()?, 0);
    Ok(())
}

#[test]
fn a_root_waits_for_an_offline_primary() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    phone.send(p_chat.clone(), "while alone")?;
    sync_all(&mut [&mut phone, &mut bob])?;
    bob.send(b_chat.clone(), "bob alone")?;
    sync_all(&mut [&mut phone, &mut bob])?;
    assert!(alice.snapshot()?.chats.is_empty());
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_chat = only_chat(&alice)?;
    bob.send(b_chat.clone(), "after the join")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("after the join".to_owned(), false);
    assert!(texts(&alice, &a_chat)?.contains(&got));
    assert!(texts(&phone, &p_chat)?.contains(&got));
    Ok(())
}

#[test]
fn a_root_from_the_primary_is_ignored() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let before = phone.snapshot()?.chats.len();
    alice.forge_root_events()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats.len(), before);
    assert_eq!(phone.adopts()?, 0);
    assert_eq!(phone.arrivals()?, 0);
    Ok(())
}

fn device_lines(client: &Client, id: &str) -> Result<usize> {
    Ok(events(client, id)?.iter().filter(|l| l.contains("device")).count())
}

#[test]
fn the_maker_erases_the_root_after_the_confirm() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    assert!(phone.holds_root(&p_chat)?);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_chat = only_chat(&alice)?;
    assert!(!phone.holds_root(&p_chat)?);
    assert!(alice.holds_root(&a_chat)?);
    bob.send(b_chat.clone(), "from bob")?;
    phone.send(p_chat.clone(), "from phone")?;
    alice.send(a_chat.clone(), "from alice")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let by_bob = ("from bob".to_owned(), false);
    let by_phone = ("from phone".to_owned(), true);
    let by_alice = ("from alice".to_owned(), true);
    for (client, id) in [(&alice, &a_chat), (&phone, &p_chat)] {
        assert!(texts(client, id)?.contains(&by_bob));
    }
    assert!(texts(&alice, &a_chat)?.contains(&by_phone));
    assert!(texts(&alice, &a_chat)?.contains(&by_alice));
    assert!(texts(&phone, &p_chat)?.contains(&by_phone));
    assert!(texts(&phone, &p_chat)?.contains(&by_alice));
    let seen = ("from phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    let seen = ("from alice".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    // The rekey is no device change: one add line on bob, no more.
    assert_eq!(device_lines(&bob, &b_chat)?, 1);
    assert_eq!(device_lines(&phone, &p_chat)?, 1);
    assert_eq!(device_lines(&alice, &a_chat)?, 0);
    Ok(())
}

#[test]
fn a_lost_rekey_is_made_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let ids = group_of(&mut [&mut bob, &mut phone])?;
    phone.hold_rekey(true);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    assert!(phone.holds_root(&p_group)?);
    // Bob commits in the epoch of the rekey before phone makes it.
    bob.set_title(ids[0].clone(), "Renamed")?;
    bob.sync()?;
    phone.hold_rekey(false);
    // The rekey of this sync meets the commit of bob: it is lost.
    phone.sync()?;
    assert!(phone.holds_root(&p_group)?);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(!phone.holds_root(&p_group)?);
    let title = phone.snapshot()?.chats[0].label.clone();
    assert_eq!(title, "Renamed");
    phone.send(p_group.clone(), "after the race")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let seen = ("after the race".to_owned(), false);
    assert!(texts(&bob, &ids[0])?.contains(&seen));
    Ok(())
}

#[test]
fn a_restart_before_the_rekey_merge_keeps_the_root() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    phone.stop_after_rekey_append(true);
    let mut stopped = false;
    for _ in 0..8 {
        alice.sync()?;
        bob.sync()?;
        if phone.sync().is_err() {
            stopped = true;
            break;
        }
    }
    assert!(stopped);
    assert!(phone.holds_root(&p_chat)?);
    drop(phone);
    let mut phone = fixture.reopen("a2")?;
    assert!(phone.holds_root(&p_chat)?);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(!phone.holds_root(&p_chat)?);
    bob.send(b_chat.clone(), "after the restart")?;
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("after the restart".to_owned(), false);
    assert!(texts(&phone, &p_chat)?.contains(&got));
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    Ok(())
}

#[test]
fn the_rekey_of_an_adopt_keeps_the_direct_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    phone.hold_rekey(true);
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(phone.holds_root(&p_chat)?);
    let a_chat = only_chat(&alice)?;
    let write = phone.log_write(&p_chat)?;
    let manage = phone.chat_manage(&p_chat)?;
    assert!(manage.is_some());
    phone.hold_rekey(false);
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    assert!(!phone.holds_root(&p_chat)?);
    // the rekey removes no device: no device rotates the tokens
    assert_eq!(phone.chat_manage(&p_chat)?, manage);
    assert_eq!(alice.chat_manage(&a_chat)?, manage);
    assert_eq!(phone.log_write(&p_chat)?, write);
    assert_eq!(alice.log_write(&a_chat)?, write);
    assert_eq!(bob.log_write(&b_chat)?, write);
    Ok(())
}

#[test]
fn the_verification_code_stays_after_the_rekey() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    let code = bob.snapshot()?.chats[0].verification_code.clone();
    bob.verify(b_chat.clone(), &code)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(!phone.holds_root(&p_chat)?);
    let after = bob.snapshot()?.chats[0].clone();
    assert_eq!(after.verification, Verification::Verified);
    assert_eq!(after.verification_code, code);
    Ok(())
}

/// Alice with a phone, in the group of bob; all have settled.
fn shared_group(
    fixture: &Fixture,
) -> Result<(Client, Client, Client, String, String, String)> {
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let group = bob.create_group("Team")?;
    let code = bob.create_invite(group.clone(), once())?;
    let a_group = alice.join(&code)?;
    sync_all(&mut [&mut bob, &mut alice])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    Ok((alice, bob, phone, group, a_group, p_group))
}

fn lines_with(client: &Client, id: &str, word: &str) -> Result<usize> {
    Ok(events(client, id)?.iter().filter(|l| l.contains(word)).count())
}

#[test]
fn a_group_leave_on_one_device_leaves_on_all() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, _, p_group) =
        shared_group(&fixture)?;
    phone.leave(p_group)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(lines_with(&bob, &group, "left")?, 1);
    assert_eq!(lines_with(&bob, &group, "removed a device")?, 0);
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    // The left chat is not offered to the devices again.
    assert_eq!(phone.arrivals()?, 0);
    assert_eq!(alice.transfer_count()?, 0);
    Ok(())
}

#[test]
fn a_departing_chat_is_hidden_and_sends_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, a_group, p_group) =
        shared_group(&fixture)?;
    // Bob does not commit, so the chat of alice stays departing.
    // A commit of alice waits in MLS when the leave arrives.
    let snapshot = alice.snapshot()?;
    let me = snapshot.chats[0].members.iter().find(|m| m.own);
    let me = me.unwrap().id.clone();
    bob.set_role(group.clone(), &me, Role::Admin)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    alice.set_title(a_group.clone(), "Waiting")?;
    phone.leave(p_group)?;
    alice.sync()?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(alice.send(a_group, "late").is_err());
    // The departing chat appends no commit and no caps record, so bob
    // sees only the proposals and no device line.
    alice.sync()?;
    alice.sync()?;
    bob.sync()?;
    assert_eq!(texts(&bob, &group)?.len(), 0);
    // One device line comes from the setup.
    assert_eq!(lines_with(&bob, &group, "device")?, 1);
    // The leave still goes on: bob drops the leaf of the person.
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_maker_root_goes_when_the_primary_leaves_the_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let ids = group_of(&mut [&mut bob, &mut phone])?;
    // The phone keeps the root: it did not rekey.
    phone.hold_rekey(true);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    let root = phone.root_of_chat(&p_group)?;
    assert!(phone.holds_root_key(&root)?);
    let a_group = only_chat(&alice)?;
    alice.leave(a_group)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(phone.snapshot()?.chats.is_empty());
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(!phone.holds_root_key(&root)?);
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert_eq!(lines_with(&bob, &ids[0], "left")?, 1);
    Ok(())
}

#[test]
fn a_lost_epoch_does_not_keep_a_leaf_of_the_person() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, _, p_group) =
        shared_group(&fixture)?;
    phone.leave(p_group)?;
    // Bob commits in the epoch of the proposals, so they are lost.
    bob.set_title(group.clone(), "Renamed")?;
    bob.sync()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    Ok(())
}

/// The phone leaves, and bob makes the proposals of the phone void, so
/// alice must propose the leave. Her first append fails; with `lost`
/// the server keeps it and only the reply is lost.
fn a_failed_departure_append(lost: bool) -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, _, p_group) =
        shared_group(&fixture)?;
    phone.leave(p_group)?;
    bob.set_title(group.clone(), "Renamed")?;
    bob.sync()?;
    alice.fail_next_departure(lost);
    let _ = alice.sync();
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert_eq!(lines_with(&bob, &group, "left")?, 1);
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_failed_departure_append_is_sent_again() -> Result<()> {
    a_failed_departure_append(false)
}

#[test]
fn a_departure_append_with_a_lost_reply_ends() -> Result<()> {
    a_failed_departure_append(true)
}

#[test]
fn a_direct_delete_on_one_device_deletes_on_all() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    alice.leave(a_chat)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(lines_with(&bob, &b_chat, "left")?, 1);
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_partial_leave_commit_ends_with_the_person_gone() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, _, p_group) =
        shared_group(&fixture)?;
    Client::commit_only_first_leave(true);
    phone.leave(p_group)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Client::commit_only_first_leave(false);
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    assert_eq!(lines_with(&bob, &group, "left")?, 1);
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_partial_leave_commit_marks_no_chat_lost() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, group, _, p_group) =
        shared_group(&fixture)?;
    let mut laptop = fixture.client("a3")?;
    link(&mut alice, &mut laptop, &mut [&mut phone, &mut bob], "Laptop")?;
    for _ in 0..2 {
        settle(&mut [&mut alice, &mut phone, &mut laptop, &mut bob])?;
    }
    assert_eq!(bob.leaf_count(&group)?, 4);
    // each commit takes one leaf, so a departing device sees its leaf
    // go while another own leaf keeps the person in the group
    Client::commit_only_first_leave(true);
    phone.leave(p_group)?;
    for _ in 0..24 {
        for client in [&mut alice, &mut phone, &mut laptop, &mut bob] {
            client.sync()?;
            let chats = client.snapshot()?.chats;
            assert!(chats.iter().all(|c| !matches!(
                c.problem,
                Some(Problem::Lost | Problem::LostPrimary)
            )));
            assert_eq!(client.self_outbox_lost()?, 0);
        }
    }
    Client::commit_only_first_leave(false);
    // no `lost` record reached the primary
    assert_eq!(alice.lost_taken()?, 0);
    assert_eq!(bob.snapshot()?.chats[0].members.len(), 1);
    for client in [&alice, &phone, &laptop] {
        assert!(client.snapshot()?.chats.is_empty());
    }
    Ok(())
}

#[test]
fn a_chat_left_before_the_adopt_ends_the_adopt() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    let p_chat = only_chat(&phone)?;
    let root = phone.root_of_chat(&p_chat)?;
    // Alice takes the root and waits for the add of the phone.
    alice.sync()?;
    assert!(alice.holds_root_key(&root)?);
    assert_eq!(alice.arrivals()?, 1);
    phone.leave(p_chat)?;
    // The maker needs no root for a chat that it deleted.
    assert!(!phone.holds_root_key(&root)?);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(alice.arrivals()?, 0);
    assert_eq!(phone.adopts()?, 0);
    assert!(!alice.holds_root_key(&root)?);
    Ok(())
}

/// Links a profile made from the code to `first` and settles.
fn linked(
    fixture: &Fixture,
    first: &mut Client,
    name: &str,
) -> Result<Client> {
    let code = first.link_device(PASSWORD)?;
    let (mut device, _) = from_link(fixture, name, &code)?;
    first.sync()?;
    first.confirm_link(true)?;
    sync_all(&mut [first, &mut device])?;
    Ok(device)
}

#[test]
fn a_chat_on_the_second_gateway_moves_to_a_new_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let b = fixture.second()?;
    // alice has A and the enrollment of B; bob lives on B
    drop(fixture.client("a")?);
    fixture.edit_state("a", |state| b.add_to(state, 1, true))?;
    let mut alice = fixture.reopen("a")?;
    alice.set_link_pause(Duration::ZERO);
    let mut bob = fixture.client_on("b", &b)?;
    let code = bob.create_contact(&named("Chat"))?;
    let a_chat = alice.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let b_chat = only_chat(&bob)?;
    let mut phone = linked(&fixture, &mut alice, "a2")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    let snapshot = phone.snapshot()?;
    assert_eq!(snapshot.gateways.len(), 2);
    assert_eq!(snapshot.chats[0].gateway, b.name());
    // D2 reads and writes the chat through gateway B
    bob.send(b_chat.clone(), "to both")?;
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to both".to_owned(), false);
    assert!(texts(&phone, &p_chat)?.contains(&got));
    assert!(texts(&alice, &a_chat)?.contains(&got));
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    // Only B holds the log of this chat, so the texts above prove that
    // the phone read and wrote it through gateway B.
    Ok(())
}

#[test]
fn a_redeem_on_one_device_reaches_the_other() -> Result<()> {
    let fixture = Fixture::new()?;
    let b = fixture.second()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut phone = linked(&fixture, &mut alice, "a2")?;
    assert_eq!(phone.snapshot()?.gateways.len(), 1);
    assert_eq!(alice.redeem(&b.voucher())?, 1);
    settle(&mut [&mut alice, &mut phone])?;
    let seen = phone.snapshot()?.gateways;
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].endpoint, b.connection.endpoint);
    assert!(seen[1].registered);
    // no token travels: the stock of the other device is empty
    assert_eq!(seen[1].chat_tokens, 0);
    drop((alice, phone));
    let (one, two) = (fixture.read_state("a")?, fixture.read_state("a2")?);
    assert!(one["gateways"][1]["registration"].is_string());
    assert_eq!(
        one["gateways"][1]["registration"],
        two["gateways"][1]["registration"]
    );
    assert!(stock_of(&fixture, "a2", 1).is_empty());
    Ok(())
}

const MOVED: &str = "Earlier messages are on your other devices";
/// The moved line while the history comes from the primary.
const COMING: &str = "Older messages are coming from device 1";

fn first_line(client: &Client, id: &str) -> Result<Option<String>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    Ok(chat.messages.first().and_then(|m| m.event.clone()))
}

#[test]
fn a_moved_chat_says_where_its_older_messages_are() -> Result<()> {
    // The line stays while the history has not moved yet, and names the
    // device that sends it.
    Client::set_parts_per_pass(0);
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_chat, _) = fixture.pair()?;
    alice.send(a_chat, "before the link")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    assert_eq!(first_line(&phone, &p_chat)?.as_deref(), Some(COMING));
    let lines = events(&phone, &p_chat)?;
    assert_eq!(lines.iter().filter(|l| *l == COMING).count(), 1);
    // the device that had the chat shows no such line
    for chat in alice.snapshot()?.chats {
        let lines = events(&alice, &chat.id)?;
        assert!(!lines.iter().any(|l| l == MOVED || l == COMING));
    }
    Ok(())
}

#[test]
fn a_moved_group_says_where_its_older_messages_are() -> Result<()> {
    // The line stays while the history has not moved yet, and names the
    // device that sends it.
    Client::set_parts_per_pass(0);
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group, once())?;
    bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    assert_eq!(first_line(&phone, &p_group)?.as_deref(), Some(COMING));
    Ok(())
}

#[test]
fn a_chat_made_on_the_other_device_has_no_moved_line() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let a_chat = only_chat(&alice)?;
    assert!(!events(&alice, &a_chat)?.iter().any(|l| l == MOVED));
    let p_chat = only_chat(&phone)?;
    assert!(!events(&phone, &p_chat)?.iter().any(|l| l == MOVED));
    Ok(())
}

fn view(client: &Client, id: &str) -> Result<im_core::client::ChatView> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id);
    chat.cloned().ok_or_else(|| anyhow::anyhow!("no chat {id}"))
}

fn other_member(
    client: &Client,
    id: &str,
) -> Result<im_core::client::MemberView> {
    let chat = view(client, id)?;
    let member = chat.members.into_iter().find(|member| !member.own);
    member.ok_or_else(|| anyhow::anyhow!("no other member"))
}

#[test]
fn an_alias_and_a_label_reach_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, _, a_group, p_group) =
        shared_group(&fixture)?;
    let bob_id = other_member(&alice, &a_group)?.id;
    alice.set_alias(a_group.clone(), &bob_id, Some("Bobby"))?;
    alice.rename(a_group.clone(), "Our team")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let seen = other_member(&phone, &p_group)?;
    assert_eq!(seen.alias.as_deref(), Some("Bobby"));
    assert_eq!(view(&phone, &p_group)?.label, "Our team");
    alice.set_alias(a_group.clone(), &bob_id, None)?;
    alice.clear_label(a_group.clone())?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(other_member(&phone, &p_group)?.alias.is_none());
    assert_ne!(view(&phone, &p_group)?.label, "Our team");
    Ok(())
}

#[test]
fn a_verify_reaches_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    let code = view(&alice, &a_chat)?.verification_code;
    assert_eq!(view(&phone, &p_chat)?.verification_code, code);
    alice.verify(a_chat.clone(), &code)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let seen = view(&phone, &p_chat)?.verification;
    assert_eq!(seen, Verification::Verified);
    Ok(())
}

#[test]
fn a_group_check_reaches_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, _, a_group, p_group) =
        shared_group(&fixture)?;
    let member = other_member(&alice, &a_group)?;
    alice.verify_member(a_group.clone(), &member.id, &member.code)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(other_member(&phone, &p_group)?.verified);
    Ok(())
}

#[test]
fn two_names_end_as_the_later_one() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, _, a_group, p_group) =
        shared_group(&fixture)?;
    alice.rename(a_group.clone(), "from alice")?;
    phone.rename(p_group.clone(), "from phone")?;
    // alice appends first, so the record of the phone is the later one.
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(view(&alice, &a_group)?.label, "from phone");
    assert_eq!(view(&phone, &p_group)?.label, "from phone");
    Ok(())
}

#[test]
fn a_profile_with_one_device_queues_no_data() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (_bob, _) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    alice.rename(a_chat, "Bob")?;
    assert_eq!(alice.self_outbox_len()?, 0);
    Ok(())
}

/// Alice with a phone and a direct chat with bob; bob sent `count`
/// texts, and all have settled.
fn read_setup(
    fixture: &Fixture,
    count: usize,
) -> Result<(Client, Client, Client, String, String, String)> {
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    for number in 0..count {
        bob.send(b_chat.clone(), &format!("text {number}"))?;
    }
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Ok((alice, phone, bob, a_chat, p_chat, b_chat))
}

#[test]
fn deleted_unread_text_updates_each_own_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, a_chat, p_chat, b_chat) =
        read_setup(&fixture, 2)?;
    let message = view(&bob, &b_chat)?
        .messages
        .into_iter()
        .find(|message| message.text == "text 0")
        .expect("first text")
        .id;
    bob.delete_message(b_chat.clone(), &message)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(view(&alice, &a_chat)?.unread, 1);
    assert_eq!(view(&phone, &p_chat)?.unread, 1);
    alice.mark_read(a_chat.clone())?;
    alice.flush_reads()?;
    phone.sync()?;
    assert_eq!(view(&phone, &p_chat)?.unread, 0);
    bob.send(b_chat, "after deletion")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(view(&alice, &a_chat)?.unread, 1);
    assert_eq!(view(&phone, &p_chat)?.unread, 1);
    Ok(())
}

#[test]
fn a_read_reaches_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, a_chat, p_chat, _) =
        read_setup(&fixture, 3)?;
    assert_eq!(view(&phone, &p_chat)?.unread, 3);
    alice.mark_read(a_chat.clone())?;
    Client::advance_clock(3);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(view(&phone, &p_chat)?.unread, 0);
    Ok(())
}

#[test]
fn reads_in_a_row_wait_for_a_quiet_time() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, a_chat, p_chat, b_chat) =
        read_setup(&fixture, 1)?;
    for number in 0..4 {
        alice.mark_read(a_chat.clone())?;
        bob.send(b_chat.clone(), &format!("more {number}"))?;
        bob.sync()?;
        alice.sync()?;
    }
    alice.mark_read(a_chat.clone())?;
    alice.sync()?;
    phone.sync()?;
    assert_eq!(alice.self_outbox_len()?, 0);
    assert_eq!(view(&phone, &p_chat)?.unread, 5);
    Client::advance_clock(3);
    alice.sync()?;
    phone.sync()?;
    assert_eq!(view(&phone, &p_chat)?.unread, 0);
    Ok(())
}

#[test]
fn an_older_read_does_not_move_the_marker_back() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, a_chat, p_chat, b_chat) =
        read_setup(&fixture, 1)?;
    alice.mark_read(a_chat.clone())?;
    bob.send(b_chat.clone(), "second")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    phone.mark_read(p_chat.clone())?;
    phone.flush_reads()?;
    alice.flush_reads()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(view(&phone, &p_chat)?.unread, 0);
    assert_eq!(view(&alice, &a_chat)?.unread, 0);
    Ok(())
}

#[test]
fn a_read_before_quit_reaches_the_other_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, a_chat, p_chat, _) =
        read_setup(&fixture, 2)?;
    alice.mark_read(a_chat.clone())?;
    alice.flush_reads()?;
    phone.sync()?;
    assert_eq!(view(&phone, &p_chat)?.unread, 0);
    Ok(())
}

#[test]
fn a_new_device_gets_the_data_of_each_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut phone, _, a_group, _) =
        shared_group(&fixture)?;
    let member = other_member(&alice, &a_group)?;
    alice.set_alias(a_group.clone(), &member.id, Some("Bobby"))?;
    alice.verify_member(a_group.clone(), &member.id, &member.code)?;
    alice.rename(a_group.clone(), "Our team")?;
    bob.send(only_chat(&bob)?, "hello")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    alice.mark_read(a_group.clone())?;
    alice.flush_reads()?;
    let mut tablet = fixture.client("a3")?;
    link(&mut alice, &mut tablet, &mut [&mut bob, &mut phone], "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut tablet])?;
    let t_group = only_chat(&tablet)?;
    let seen = view(&tablet, &t_group)?;
    assert_eq!(seen.label, "Our team");
    let bob_seen = other_member(&tablet, &t_group)?;
    assert_eq!(bob_seen.alias.as_deref(), Some("Bobby"));
    assert!(bob_seen.verified);
    assert_eq!(seen.unread, 0);
    Ok(())
}

#[test]
fn the_first_sync_keeps_the_data_of_both_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let a_bob = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_bob = only_chat(&phone)?;
    // Data of before stage 3b: set with no sync, as an old build did.
    alice.rename_unsynced(&a_bob, "Bob B")?;
    let code = view(&phone, &p_bob)?.verification_code;
    phone.verify_unsynced(&p_bob, &code)?;
    alice.forget_data_sent()?;
    phone.forget_data_sent()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    for (client, id) in [(&alice, &a_bob), (&phone, &p_bob)] {
        let chat = view(client, id)?;
        assert_eq!(chat.label, "Bob B");
        assert_eq!(chat.verification, Verification::Verified);
    }
    Ok(())
}

#[test]
fn data_set_on_a_new_chat_of_the_other_device_arrives() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut dave, _) = contact(&fixture, &mut phone, "d")?;
    let p_chat = only_chat(&phone)?;
    phone.rename(p_chat, "Dave D")?;
    settle(&mut [&mut alice, &mut phone, &mut dave])?;
    let a_chat = only_chat(&alice)?;
    assert_eq!(view(&alice, &a_chat)?.label, "Dave D");
    Ok(())
}
