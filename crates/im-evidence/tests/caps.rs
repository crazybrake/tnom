mod common;

use anyhow::Result;
use common::devices::{contact, group_of, link, only_chat, settle};
use common::{Fixture, Lie, PASSWORD};
use im_core::client::{
    ChatView, Client, InviteOptions, TransferProgress, TransferState,
};
use im_core::group::{InviteKind, MemberId, Role};
use std::time::Duration;

fn once() -> InviteOptions {
    InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    }
}

fn sync_all(clients: &mut [&mut Client]) -> Result<()> {
    for _ in 0..4 {
        for client in clients.iter_mut() {
            client.sync()?;
        }
    }
    Ok(())
}

fn appends(fixture: &Fixture) -> usize {
    fixture.shared.appends.lock().unwrap().len()
}

#[test]
fn a_ready_chat_sends_caps_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a, b) = fixture.pair()?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.caps_state(&a)?.0);
    assert!(bob.caps_state(&b)?.0);
    let before = appends(&fixture);
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(appends(&fixture), before);
    Ok(())
}

#[test]
fn caps_from_the_peer_make_devices_ready() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a, b) = fixture.pair()?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.caps_state(&a)?.1);
    assert!(bob.caps_state(&b)?.1);
    Ok(())
}

#[test]
fn a_group_is_ready_only_when_each_member_sent_caps() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.caps_state(&group)?.1);
    let code = alice.create_invite(group.clone(), once())?;
    let carol_group = carol.join(&code)?;
    // Alice adds Carol, but Carol has not sent caps yet.
    alice.sync()?;
    assert!(!alice.caps_state(&group)?.1);
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert!(alice.caps_state(&group)?.1);
    assert!(bob.caps_state(&bob_group)?.1);
    assert!(carol.caps_state(&carol_group)?.1);
    Ok(())
}

#[test]
fn a_stored_leave_proposal_does_not_stop_a_sync() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(group.clone(), once())?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.leave(bob_group)?;
    let proposal = fixture.last_record();
    // Carol has sent no caps, and she reads the proposal only after
    // her commit step, so it stays in her proposal store.
    drop(carol);
    fixture.edit_state("c", |state| {
        for chat in state["chats"].as_array_mut().unwrap() {
            chat["caps_sent"] = false.into();
        }
    })?;
    let mut carol = fixture.reopen_lying("c", Lie::HideOnce(proposal))?;
    // A pass reads a group log a second time only after a write of its
    // own, so the hidden proposal may come in the first or the second
    // pass; either way the sync goes on and the caps go.
    carol.sync()?;
    carol.sync()?;
    assert!(carol.caps_state(&carol_group)?.0);
    Ok(())
}

#[test]
fn a_lost_own_commit_in_a_direct_chat_is_made_again() -> Result<()> {
    let fixture = Fixture::new()?;
    Client::make_old_leaves(true);
    let made = fixture.pair();
    Client::make_old_leaves(false);
    // Both update in the epoch of the add. The first commit in the log
    // wins, so the other client makes its update again.
    let (mut alice, mut bob, a, b) = made?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.leaves_ready(&a)?);
    assert!(bob.leaves_ready(&b)?);
    assert!(alice.caps_state(&a)?.1);
    assert!(bob.caps_state(&b)?.1);
    alice.send(a.clone(), "after the updates")?;
    bob.send(b.clone(), "back")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&bob, &b), ["after the updates"]);
    assert_eq!(incoming(&alice, &a), ["back"]);
    Ok(())
}

#[test]
fn a_reader_with_an_old_leaf_blocks_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    Client::make_old_leaves(true);
    let joined = bob.join(&code);
    Client::make_old_leaves(false);
    let bob_group = joined?;
    alice.sync()?;
    let bob_id = others(&alice, &group).remove(0);
    alice.set_role(group.clone(), &bob_id, Role::Reader)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    // A reader sends no caps and no update, so its old leaf blocks.
    assert!(!bob.caps_state(&bob_group)?.0);
    assert!(!alice.leaves_ready(&group)?);
    assert!(!alice.caps_state(&group)?.1);
    alice.set_role(group.clone(), &bob_id, Role::Member)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.leaves_ready(&group)?);
    assert!(alice.caps_state(&group)?.1);
    Ok(())
}

fn incoming(client: &Client, id: &str) -> Vec<String> {
    chat(client, id)
        .messages
        .into_iter()
        .filter(|message| !message.outgoing && message.event.is_none())
        .map(|message| message.text)
        .collect()
}

fn others(client: &Client, id: &str) -> Vec<MemberId> {
    chat(client, id)
        .members
        .into_iter()
        .filter(|member| !member.own)
        .map(|member| member.id)
        .collect()
}

fn chat(client: &Client, id: &str) -> ChatView {
    client
        .snapshot()
        .unwrap()
        .chats
        .into_iter()
        .find(|chat| chat.id == id)
        .expect("chat")
}

#[test]
fn access_needs_the_caps_of_the_peer() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a, _) = fixture.pair()?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(alice.chat_has(&a, "access-v1")?);
    assert!(alice.chat_has(&a, "devices-v1")?);
    drop(alice);
    // The peer named devices only, as an older client of this stage.
    fixture.edit_state("a", |state| {
        for pair in state["chats"][0]["caps"].as_array_mut().unwrap() {
            pair[1] = serde_json::json!(["devices-v1"]);
        }
    })?;
    let mut alice = fixture.reopen("a")?;
    assert!(!alice.chat_has(&a, "access-v1")?);
    assert!(alice.chat_has(&a, "devices-v1")?);
    Ok(())
}

/// The chat of `a` in which the peer has the caps of a client of before
/// `return-v1`.
fn with_an_old_peer(fixture: &Fixture, alice: Client) -> Result<Client> {
    drop(alice);
    fixture.edit_state("a", |state| {
        for pair in state["chats"][0]["caps"].as_array_mut().unwrap() {
            pair[1] = serde_json::json!([
                "devices-v1",
                "access-v1",
                "direct-access-v1"
            ]);
        }
    })?;
    let mut alice = fixture.reopen("a")?;
    alice.set_link_pause(Duration::ZERO);
    Ok(alice)
}

#[test]
fn a_chat_with_an_old_client_gets_old_links() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a, b) = fixture.pair()?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let mut alice = with_an_old_peer(&fixture, alice)?;
    assert!(!alice.chat_has(&a, "return-v1")?);
    let mut phone = fixture.client("a2")?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(alice.link_numbers(&a)?, [0, 0]);

    // bob updates and sends the caps of this build
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["caps_names"] =
            serde_json::json!(["devices-v1"]);
    })?;
    let mut bob = fixture.reopen("b")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(alice.chat_has(&a, "return-v1")?);
    let mut tablet = fixture.client("a3")?;
    let others = &mut [&mut phone, &mut bob];
    link(&mut alice, &mut tablet, others, "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    let numbers = alice.link_numbers(&a)?;
    assert_eq!(numbers.len(), 3);
    assert_eq!(numbers[..2], [0, 0], "the old links stay");
    assert!(numbers[2] > 0);
    // each client reads the chat on with both versions in it
    let chat = only_chat(&tablet)?;
    assert_eq!(tablet.link_numbers(&chat)?, numbers);
    tablet.send(chat, "from the tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(incoming(&bob, &b), ["from the tablet"]);
    Ok(())
}

/// The clock of this machine, a day early.
fn a_day_ago() -> Result<u64> {
    let now = std::time::SystemTime::now();
    let now = now.duration_since(std::time::UNIX_EPOCH)?.as_secs();
    Ok(now - 24 * 3600)
}

#[test]
fn a_rekey_gets_a_number() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("a2")?;
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    // the phone makes the chat; the primary joins, then the phone rekeys
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let chat = only_chat(&phone)?;
    assert!(!phone.holds_root(&chat)?, "the phone changed its key");
    let numbers = phone.link_numbers(&chat)?;
    assert_eq!(numbers.len(), 2);
    // the primary made its link before it knew a caps record
    assert_eq!(numbers[0], 0);
    assert!(numbers[1] > 0);
    // a clock that went back gives no lower number
    Client::set_clock_at(a_day_ago()?);
    let mut tablet = fixture.client("a3")?;
    let others = &mut [&mut phone, &mut bob];
    link(&mut alice, &mut tablet, others, "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    let last = numbers[1];
    assert_eq!(phone.link_numbers(&chat)?, [0, last, last + 1]);
    Ok(())
}

/// Runs `work` with clients of before `return-v1`.
fn as_old<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    Client::make_old_links(true);
    let done = work();
    Client::make_old_links(false);
    done
}

#[test]
fn a_rekey_gets_no_number_with_an_old_client() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("a2")?;
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b) = as_old(|| contact(&fixture, &mut phone, "b"))?;
    for _ in 0..8 {
        sync_all(&mut [&mut alice, &mut phone])?;
        as_old(|| bob.sync())?;
    }
    let chat = only_chat(&phone)?;
    assert!(!phone.holds_root(&chat)?, "the phone changed its key");
    assert_eq!(phone.link_numbers(&chat)?, [0, 0]);
    phone.send(chat, "after the rekey")?;
    phone.sync()?;
    as_old(|| bob.sync())?;
    assert_eq!(incoming(&bob, &b), ["after the rekey"]);
    Ok(())
}

#[test]
fn an_old_client_that_joins_after_the_link_stops_the_add() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(Duration::ZERO);
    let mut bob = fixture.client("b")?;
    let group = group_of(&mut [&mut alice, &mut bob])?.remove(0);
    let mut phone = fixture.client("a2")?;
    let code = alice.link_device(PASSWORD)?;
    phone.join_device(&code, "Phone")?;
    alice.sync()?;
    alice.confirm_link(true)?;
    let progress = |alice: &Client| -> Result<Option<TransferProgress>> {
        let transfers = alice.snapshot()?.transfers;
        Ok(transfers.first().map(|transfer| transfer.progress))
    };
    for _ in 0..8 {
        alice.sync()?;
        if progress(&alice)? == Some(TransferProgress::Linked) {
            break;
        }
        phone.sync()?;
    }
    assert_eq!(progress(&alice)?, Some(TransferProgress::Linked));

    // the root signed version 2; now carol joins with an old client
    let mut carol = fixture.client("c")?;
    let code = alice.create_invite(group.clone(), once())?;
    let c_group = as_old(|| carol.join(&code))?;
    let rounds = |alice: &mut Client,
                  phone: &mut Client,
                  bob: &mut Client,
                  carol: &mut Client| {
        for _ in 0..8 {
            sync_all(&mut [&mut *alice, &mut *phone, &mut *bob])?;
            as_old(|| carol.sync())?;
        }
        anyhow::Ok(())
    };
    rounds(&mut alice, &mut phone, &mut bob, &mut carol)?;
    assert!(alice.chat_has(&group, "devices-v1")?);
    assert!(!alice.chat_has(&group, "return-v1")?);
    alice.send(group.clone(), "to all")?;
    rounds(&mut alice, &mut phone, &mut bob, &mut carol)?;
    assert_eq!(incoming(&carol, &c_group), ["to all"]);
    assert_eq!(alice.link_numbers(&group)?, [0]);
    let transfers = alice.snapshot()?.transfers;
    let carol_id = carol.root_of_chat(&c_group)?;
    let members = chat(&alice, &group).members;
    let member = members.iter().find(|one| one.id == carol_id).unwrap();
    assert_eq!(
        transfers[0].state,
        TransferState::OldPeer(member.name.clone())
    );

    // carol updates: its caps record goes again, and the add goes on
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert!(alice.chat_has(&group, "return-v1")?);
    assert!(alice.snapshot()?.transfers.is_empty());
    assert_eq!(alice.link_numbers(&group)?.len(), 2);
    phone.send(only_chat(&phone)?, "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let texts = incoming(&carol, &c_group);
    assert_eq!(texts, ["to all", "from the phone"]);
    Ok(())
}
