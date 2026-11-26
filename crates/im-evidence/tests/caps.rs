mod common;

use anyhow::Result;
use common::{Fixture, Lie};
use im_core::client::{ChatView, Client, InviteOptions};
use im_core::group::{InviteKind, MemberId, Role};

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
