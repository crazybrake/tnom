mod common;

use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use common::devices::{
    contact, events, from_link, group_of, link, once, only_chat,
    request_of, settle, stock_of, sync_all, texts,
};
use common::{advance_server_clock, named, Fault, Fixture, PASSWORD};
use im_core::client::{
    Client, ClientProblem, DeviceProblem, DeviceView, Problem, Setup,
    TransferState, TransferView, Verification,
};
use im_core::group::link_code::{LinkCode, LINK_LIFETIME};
use im_core::group::{MemberId, Role};
use im_core::mailbox::ServiceError;
use im_core::vault::Vault;
use im_wire::{Blob, Code, Fixed, Operation, Reply};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn problem(error: &anyhow::Error) -> Option<DeviceProblem> {
    error.downcast_ref::<DeviceProblem>().copied()
}

fn names(devices: &[DeviceView]) -> Vec<(String, bool, bool)> {
    devices
        .iter()
        .map(|device| (device.name.clone(), device.this, device.primary))
        .collect()
}

#[test]
fn a_device_links_with_the_same_sas_on_both() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    // A second call while the code is open gives the same code.
    assert_eq!(first.link_device(PASSWORD)?, code);
    let link = first.snapshot()?.link.unwrap();
    assert_eq!(link.code.as_deref().map(String::as_str), Some(&*code));
    assert!(link.request.is_none());
    let sas = second.join_device(&code, "Phone")?;
    assert_eq!(second.snapshot()?.link_sas.as_deref(), Some(&*sas));
    first.sync()?;
    let link = first.snapshot()?.link.unwrap();
    assert_eq!(link.request, Some(("Phone".to_owned(), sas.clone())));
    // The box is closed, so the code is not shown again.
    assert!(link.code.is_none());
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert!(first.snapshot()?.link.is_none());
    assert!(second.snapshot()?.link_sas.is_none());
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_wrong_password_makes_no_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let error =
        first.link_device(b"not the profile password").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::WrongPassword));
    let snapshot = first.snapshot()?;
    assert!(snapshot.link.is_none());
    assert!(snapshot.devices.is_empty());
    Ok(())
}

#[test]
fn a_second_post_to_a_link_box_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let mut third = fixture.client("d3")?;
    let code = first.link_device(PASSWORD)?;
    second.join_device(&code, "Phone")?;
    first.sync()?;
    let error = third.join_device(&code, "Laptop").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Used));
    assert!(third.snapshot()?.link_sas.is_none());
    Ok(())
}

#[test]
fn an_expired_link_closes_its_box() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let read = LinkCode::decode(&code, now)?;
    advance_server_clock(LINK_LIFETIME + 1);
    Client::advance_clock(LINK_LIFETIME + 1);
    first.sync()?;
    assert!(first.snapshot()?.link.is_none());
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Expired));
    // A changed client that skips the expiry finds the box closed.
    let posted = fixture.mailbox().request(Operation::PostJoin {
        join_box: read.join_box.clone(),
        write: read.write.clone(),
        request: Blob::new(vec![1; 64])?,
        answer_hash: Fixed([7; 32]),
    });
    let error = posted.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Closed))
    ));
    // A new code is a new box.
    assert_ne!(first.link_device(PASSWORD)?, code);
    Ok(())
}

#[test]
fn a_rejected_request_adds_no_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    second.join_device(&code, "Phone")?;
    first.sync()?;
    assert!(request_of(&first).is_some());
    first.confirm_link(false)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert!(first.snapshot()?.link.is_none());
    assert_eq!(first.snapshot()?.devices.len(), 1);
    assert!(second.snapshot()?.devices.is_empty());
    assert!(first.confirm_link(true).is_err());
    // The waiting device can try again with a new code.
    let code = first.link_device(PASSWORD)?;
    let sas = second.join_device(&code, "Phone")?;
    assert_eq!(second.snapshot()?.link_sas.as_deref(), Some(&*sas));
    first.sync()?;
    assert_eq!(request_of(&first), Some(("Phone".to_owned(), sas)));
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert_eq!(first.snapshot()?.devices.len(), 2);
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_profile_with_chats_cannot_join_as_a_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, mut bob, _, _) = fixture.pair()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let error = bob.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    // A waiting device cannot post to the same code again.
    let mut second = fixture.client("d2")?;
    second.join_device(&code, "Phone")?;
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Busy));
    // A linked device cannot join a second time.
    first.sync()?;
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert_eq!(second.snapshot()?.devices.len(), 2);
    let code = first.link_device(PASSWORD)?;
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    let error = first.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    Ok(())
}

#[test]
fn the_sixth_device_gets_no_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut linked: Vec<Client> = Vec::new();
    for number in 2..=5 {
        let mut new = fixture.client(&format!("d{number}"))?;
        let mut others: Vec<&mut Client> = linked.iter_mut().collect();
        link(
            &mut first,
            &mut new,
            &mut others,
            &format!("device {number}"),
        )?;
        linked.push(new);
    }
    assert_eq!(first.snapshot()?.devices.len(), 5);
    for client in &linked {
        assert_eq!(client.snapshot()?.devices.len(), 5);
    }
    let error = first.link_device(PASSWORD).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Limit));
    assert!(first.snapshot()?.link.is_none());
    Ok(())
}

#[test]
fn both_devices_list_two_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    link(&mut first, &mut second, &mut [], "Phone")?;
    assert_eq!(
        names(&first.snapshot()?.devices),
        vec![
            ("device 1".to_owned(), true, true),
            ("Phone".to_owned(), false, false),
        ]
    );
    assert_eq!(
        names(&second.snapshot()?.devices),
        vec![
            ("device 1".to_owned(), false, true),
            ("Phone".to_owned(), true, false),
        ]
    );
    // A reopened profile keeps the list.
    drop(second);
    let second = fixture.reopen("d2")?;
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_device_that_is_not_primary_gets_no_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    link(&mut first, &mut second, &mut [], "Phone")?;
    let error = second.link_device(PASSWORD).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotPrimary));
    Ok(())
}

#[test]
fn the_new_device_joins_a_direct_chat_and_sends() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_chat, b_chat) = fixture.pair()?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.len(), 1);
    assert!(alice.snapshot()?.transfers.is_empty());
    let p_chat = chats[0].id.clone();
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let sent = ("from the phone".to_owned(), true);
    let got = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&got));
    assert!(texts(&alice, &a_chat)?.contains(&sent));
    assert!(texts(&phone, &p_chat)?.contains(&sent));
    bob.send(b_chat.clone(), "to both")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to both".to_owned(), false);
    assert!(texts(&alice, &a_chat)?.contains(&got));
    assert!(texts(&phone, &p_chat)?.contains(&got));
    // Each side shows the add once.
    let count = |lines: Vec<String>| {
        lines.iter().filter(|l| l.ends_with("a new device")).count()
    };
    let new = "you have a new device".to_owned();
    assert!(events(&alice, &a_chat)?.contains(&new));
    assert_eq!(count(events(&alice, &a_chat)?), 1);
    assert_eq!(count(events(&bob, &b_chat)?), 1);
    assert!(count(events(&phone, &p_chat)?) <= 1);
    Ok(())
}

#[test]
fn the_adds_wait_for_the_pause() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, _) = fixture.pair()?;
    let (mut carol, _) = contact(&fixture, &mut alice, "c")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause_fixed(Duration::from_secs(60));
    link(&mut alice, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    let mut all = [&mut alice, &mut phone, &mut bob, &mut carol];
    settle(&mut all)?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    let waiting = alice.snapshot()?.transfers;
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].state, TransferState::Soon);
    Client::advance_clock(61);
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert_eq!(phone.snapshot()?.chats.len(), 2);
    assert!(alice.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_peer_with_an_old_client_keeps_the_chat_waiting() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, bob, a_chat, _) = fixture.pair()?;
    // An old client of bob sent no caps.
    drop(alice);
    fixture.edit_state("a", |state| {
        state["chats"][0]["caps"] = serde_json::json!([]);
    })?;
    let mut alice = fixture.reopen("a")?;
    let mut bob = bob;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(phone.snapshot()?.chats.is_empty());
    let label = alice.snapshot()?.chats[0].label.clone();
    assert_eq!(
        alice.snapshot()?.transfers,
        vec![TransferView {
            device: alice
                .snapshot()?
                .devices
                .into_iter()
                .find(|d| !d.this && d.name == "Phone")
                .unwrap()
                .leaf,
            progress: im_core::client::TransferProgress::Waiting,
            chat: a_chat.clone(),
            state: TransferState::OldPeer(label),
        }]
    );
    let history = alice.snapshot()?.history.expect("history waits");
    assert_eq!(
        history.phase,
        im_core::client::HistoryPhase::WaitingChats(1)
    );
    assert_eq!(history.waiting_chats, vec![a_chat]);
    // After the update, bob sends caps and the device joins.
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["caps_sent"] = false.into();
    })?;
    let mut bob = fixture.reopen("b")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    assert!(alice.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_group_waits_for_the_member_with_an_old_leaf() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_chat = bob.join(&code)?;
    alice.sync()?;
    // Carol joins with the leaf of an old client and stays there.
    let code = alice.create_invite(group.clone(), once())?;
    Client::make_old_leaves(true);
    let joined = carol.join(&code);
    Client::make_old_leaves(false);
    joined?;
    alice.sync()?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(phone.snapshot()?.chats.is_empty());
    let snapshot = alice.snapshot()?;
    sync_all(&mut [&mut bob])?;
    let bob_id = own_id(&bob, &bob_chat)?;
    let carol_name = snapshot.chats[0]
        .members
        .iter()
        .find(|member| !member.own && member.id != bob_id)
        .map(|member| member.name.clone())
        .unwrap();
    assert_eq!(
        snapshot.transfers,
        vec![TransferView {
            device: alice
                .snapshot()?
                .devices
                .into_iter()
                .find(|d| !d.this && d.name == "Phone")
                .unwrap()
                .leaf,
            progress: im_core::client::TransferProgress::Waiting,
            chat: group.clone(),
            state: TransferState::OldPeer(carol_name),
        }]
    );
    Ok(())
}

#[test]
fn a_refused_add_does_not_block_other_transfers() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, _) = fixture.pair()?;
    let (mut carol, _) = contact(&fixture, &mut alice, "c")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    // The service refuses the first device add for good.
    alice.refuse_next_append(Code::Invalid);
    link(&mut alice, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    assert!(alice
        .snapshot()?
        .transfers
        .iter()
        .all(|t| t.state != TransferState::Soon));
    Ok(())
}

#[test]
fn a_device_add_with_a_lost_reply_merges_after_a_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let who = own_id(&carol, &ids[2])?;
    let mut phone = fixture.client("b2")?;
    bob.set_link_pause(Duration::ZERO);
    let code = bob.link_device(PASSWORD)?;
    phone.join_device(&code, "Phone")?;
    bob.sync()?;
    bob.confirm_link(true)?;
    // the add waits in the state of bob
    bob.refuse_next_append(Code::Unavailable);
    let made = (0..10).any(|_| {
        let failed = bob.sync().is_err();
        phone.sync().unwrap();
        failed
    });
    assert!(made, "an add");
    fixture.fault(Fault::LoseAppendReply);
    assert!(bob.sync().is_err());
    fixture.fault(Fault::None);
    // the owner merges the add and changes the tokens
    alice.sync()?;
    assert_eq!(alice.leaf_count(&ids[0])?, 4);
    let before = fixture.rotations();
    alice.remove_member(ids[0].clone(), &who)?;
    sync_all(&mut [&mut alice])?;
    assert!(fixture.rotations() > before);
    settle(&mut [&mut bob, &mut phone, &mut alice])?;
    assert_eq!(bob.leaf_count(&ids[1])?, 3);
    let chat = only_chat(&phone)?;
    phone.send(chat, "from the phone")?;
    sync_all(&mut [&mut phone, &mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &ids[0])?, ["from the phone"]);
    Ok(())
}

#[test]
fn a_closed_chat_ends_its_transfer() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, mut bob, a_chat, b_chat) = fixture.pair()?;
    // An old client of bob sent no caps.
    drop(alice);
    fixture.edit_state("a", |state| {
        state["chats"][0]["caps"] = serde_json::json!([]);
    })?;
    let mut alice = fixture.reopen("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(alice.snapshot()?.transfers.len(), 1);
    bob.leave(b_chat)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(alice.snapshot()?.transfers.is_empty());
    assert!(phone.snapshot()?.chats.is_empty());
    let _ = a_chat;
    Ok(())
}

#[test]
fn a_transfer_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, b_chat) = fixture.pair()?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    let code = alice.link_device(PASSWORD)?;
    phone.join_device(&code, "Phone")?;
    alice.sync()?;
    alice.confirm_link(true)?;
    // The offer goes out, and the phone answers with its leaf.
    alice.sync()?;
    phone.sync()?;
    assert_eq!(alice.snapshot()?.transfers.len(), 1);
    assert!(phone.snapshot()?.chats.is_empty());
    drop(alice);
    drop(phone);
    let mut alice = fixture.reopen("a")?;
    let mut phone = fixture.reopen("a2")?;
    alice.set_link_pause(Duration::ZERO);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.len(), 1);
    phone.send(chats[0].id.clone(), "after the restart")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("after the restart".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&got));
    Ok(())
}

#[test]
fn only_the_primary_sends_offers() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, _) = fixture.pair()?;
    let mut phone = fixture.client("a2")?;
    let mut tablet = fixture.client("a3")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    link(&mut alice, &mut tablet, &mut [&mut phone, &mut bob], "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    assert_eq!(tablet.snapshot()?.chats.len(), 1);
    assert!(phone.snapshot()?.transfers.is_empty());
    assert!(tablet.snapshot()?.transfers.is_empty());
    assert!(alice.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_device_skips_primary_events_from_another_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, _) = fixture.pair()?;
    let mut phone = fixture.client("a2")?;
    let mut tablet = fixture.client("a3")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(phone.snapshot()?.chats.len(), 1);
    // The primary now sees bob as old, so it offers nothing more.
    drop(alice);
    fixture.edit_state("a", |state| {
        state["chats"][0]["caps"] = serde_json::json!([]);
    })?;
    let mut alice = fixture.reopen("a")?;
    link(&mut alice, &mut tablet, &mut [&mut phone, &mut bob], "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    let before = alice.snapshot()?.transfers;
    // The phone sends offers and welcomes as only the primary may.
    phone.forge_self_events()?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(tablet.arrivals()?, 0);
    assert!(tablet.snapshot()?.chats.is_empty());
    assert_eq!(alice.arrivals()?, 0);
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    assert_eq!(alice.snapshot()?.transfers, before);
    // The same events from the primary are taken.
    alice.forge_self_events()?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(tablet.arrivals()?, 1);
    Ok(())
}

#[test]
fn the_verification_code_stays_after_a_device_joins() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_chat, b_chat) = fixture.pair()?;
    let code = alice.snapshot()?.chats[0].verification_code.clone();
    alice.verify(a_chat, &code)?;
    bob.verify(b_chat, &code)?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    for client in [&alice, &bob] {
        let chat = client.snapshot()?.chats[0].clone();
        assert_eq!(chat.verification, Verification::Verified);
        assert_eq!(chat.verification_code, code);
    }
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].verification_code, code);
    Ok(())
}

fn own_id(client: &Client, id: &str) -> Result<MemberId> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    Ok(chat.members.iter().find(|m| m.own).unwrap().id.clone())
}

fn incoming(client: &Client, id: &str) -> Result<Vec<String>> {
    Ok(texts(client, id)?
        .into_iter()
        .filter(|(_, outgoing)| !outgoing)
        .map(|(text, _)| text)
        .collect())
}

#[test]
fn the_new_device_joins_a_group_and_sends() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut bob, &mut alice, &mut carol])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let p_group = only_chat(&phone)?;
    assert!(alice.snapshot()?.transfers.is_empty());
    assert_eq!(own_id(&phone, &p_group)?, own_id(&alice, &ids[1])?);
    phone.send(p_group.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let sent = ("from the phone".to_owned(), true);
    assert!(incoming(&bob, &ids[0])?.contains(&"from the phone".into()));
    assert!(incoming(&carol, &ids[2])?.contains(&"from the phone".into()));
    assert!(texts(&alice, &ids[1])?.contains(&sent));
    assert!(texts(&phone, &p_group)?.contains(&sent));
    bob.send(ids[0].clone(), "to all")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert!(incoming(&alice, &ids[1])?.contains(&"to all".into()));
    assert!(incoming(&phone, &p_group)?.contains(&"to all".into()));
    let new = "you have a new device".to_owned();
    assert!(events(&alice, &ids[1])?.contains(&new));
    assert_eq!(fixture.unauthorized_appends(), 0);
    Ok(())
}

#[test]
fn a_new_device_takes_the_group_tree_from_the_server() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut bob, &mut alice, &mut carol])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    Client::test_tree_inline(Some(0));
    link(&mut alice, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    Client::test_tree_inline(None);
    let p_group = only_chat(&phone)?;
    phone.send(p_group, "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert!(incoming(&bob, &ids[0])?.contains(&"from the phone".into()));
    assert!(incoming(&carol, &ids[2])?.contains(&"from the phone".into()));
    Ok(())
}

#[test]
fn a_device_add_into_a_full_group_leaves_it_unchanged() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let ids = group_of(&mut [&mut bob, &mut alice])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    // any add commit of the group is larger than 100 bytes
    Client::test_add_limits(Some((usize::MAX, 100)));
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Client::test_add_limits(None);
    assert!(phone.snapshot()?.chats.is_empty());
    let seen = alice
        .snapshot()?
        .chats
        .into_iter()
        .find(|chat| chat.id == ids[1])
        .expect("the group of alice");
    assert_eq!(seen.problem, Some(Problem::GroupFull));
    alice.send(ids[1].clone(), "still here")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(incoming(&bob, &ids[0])?.contains(&"still here".into()));
    Ok(())
}

#[test]
fn a_reader_group_waits_and_joins_after_promotion() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let ids = group_of(&mut [&mut bob, &mut alice])?;
    let alice_id = own_id(&alice, &ids[1])?;
    bob.set_role(ids[0].clone(), &alice_id, Role::Reader)?;
    sync_all(&mut [&mut bob, &mut alice])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    // A reader gets no offer.
    assert!(phone.snapshot()?.chats.is_empty());
    assert_eq!(phone.arrivals()?, 0);
    assert_eq!(
        alice.snapshot()?.transfers,
        vec![TransferView {
            device: alice
                .snapshot()?
                .devices
                .into_iter()
                .find(|d| !d.this && d.name == "Phone")
                .unwrap()
                .leaf,
            progress: im_core::client::TransferProgress::Waiting,
            chat: ids[1].clone(),
            state: TransferState::ReadOnly,
        }]
    );
    bob.set_role(ids[0].clone(), &alice_id, Role::Member)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    assert!(alice.snapshot()?.transfers.is_empty());
    phone.send(p_group, "promoted")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(incoming(&bob, &ids[0])?.contains(&"promoted".into()));
    Ok(())
}

#[test]
fn a_rotation_reaches_the_new_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let mut dave = fixture.client("d")?;
    let ids =
        group_of(&mut [&mut alice, &mut bob, &mut carol, &mut dave])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    let mut others = [&mut bob, &mut carol, &mut dave];
    link(&mut alice, &mut phone, &mut others, "Phone")?;
    let mut all =
        [&mut alice, &mut phone, &mut bob, &mut carol, &mut dave];
    settle(&mut all)?;
    let p_group = only_chat(&phone)?;
    // The root leaf of the owner rotates the tokens.
    let carol_id = own_id(&carol, &ids[2])?;
    alice.remove_member(ids[0].clone(), &carol_id)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    phone.send(p_group.clone(), "after the first rotation")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    let first = "after the first rotation".to_owned();
    assert!(incoming(&bob, &ids[1])?.contains(&first));
    // Another role holder rotates the tokens.
    let bob_id = own_id(&bob, &ids[1])?;
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    let dave_id = own_id(&dave, &ids[3])?;
    bob.remove_member(ids[1].clone(), &dave_id)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    phone.send(p_group, "after the second rotation")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let second = "after the second rotation".to_owned();
    assert!(incoming(&bob, &ids[1])?.contains(&second));
    assert_eq!(fixture.unauthorized_appends(), 0);
    Ok(())
}

#[test]
fn a_member_removal_removes_both_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut bob, &mut alice, &mut carol])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let p_group = only_chat(&phone)?;
    let alice_id = own_id(&alice, &ids[1])?;
    bob.remove_member(ids[0].clone(), &alice_id)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let gone = |client: &Client, id: &str| -> Result<bool> {
        let snapshot = client.snapshot()?;
        let chat = snapshot.chats.iter().find(|c| c.id == id).unwrap();
        Ok(chat.setup == Setup::Expired)
    };
    assert!(gone(&alice, &ids[1])?);
    assert!(gone(&phone, &p_group)?);
    let members = |client: &Client, id: &str| -> Result<usize> {
        let snapshot = client.snapshot()?;
        let chat = snapshot.chats.iter().find(|c| c.id == id).unwrap();
        Ok(chat.members.len())
    };
    assert_eq!(members(&bob, &ids[0])?, 2);
    bob.send(ids[0].clone(), "after the removal")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    let text = "after the removal".to_owned();
    assert!(incoming(&carol, &ids[2])?.contains(&text));
    assert!(!incoming(&alice, &ids[1])?.contains(&text));
    assert!(!incoming(&phone, &p_group)?.contains(&text));
    Ok(())
}

#[test]
fn the_new_device_gets_the_tokens_of_the_add() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut alice = fixture.client("a")?;
    let ids = group_of(&mut [&mut bob, &mut alice])?;
    let alice_id = own_id(&alice, &ids[1])?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    let code = alice.link_device(PASSWORD)?;
    phone.join_device(&code, "Phone")?;
    alice.sync()?;
    alice.confirm_link(true)?;
    // The offer goes out with the write token of this moment.
    alice.sync()?;
    assert_eq!(
        alice.snapshot()?.transfers,
        vec![TransferView {
            device: alice
                .snapshot()?
                .devices
                .into_iter()
                .find(|d| !d.this && d.name == "Phone")
                .unwrap()
                .leaf,
            progress: im_core::client::TransferProgress::Offered,
            chat: ids[1].clone(),
            state: TransferState::Soon,
        }]
    );
    // The demotion rotates the write token.
    bob.set_role(ids[0].clone(), &alice_id, Role::Reader)?;
    settle(&mut [&mut bob, &mut alice, &mut phone])?;
    assert!(phone.snapshot()?.chats.is_empty());
    assert_eq!(
        alice.snapshot()?.transfers[0].state,
        TransferState::ReadOnly
    );
    bob.set_role(ids[0].clone(), &alice_id, Role::Member)?;
    settle(&mut [&mut bob, &mut alice, &mut phone])?;
    let p_group = only_chat(&phone)?;
    phone.send(p_group, "with the new token")?;
    settle(&mut [&mut bob, &mut alice, &mut phone])?;
    let text = "with the new token".to_owned();
    assert!(incoming(&bob, &ids[0])?.contains(&text));
    Ok(())
}

#[test]
fn a_waiting_device_with_a_chat_does_not_join() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut phone = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    phone.join_device(&code, "Phone")?;
    // While it waits, the new device makes a chat of its own.
    let (mut bob, _) = contact(&fixture, &mut phone, "b")?;
    let chat = only_chat(&phone)?;
    first.sync()?;
    first.confirm_link(true)?;
    settle(&mut [&mut first, &mut phone, &mut bob])?;
    // It stays a profile with its own chats: no self group.
    let snapshot = phone.snapshot()?;
    assert!(snapshot.link_sas.is_none());
    assert_eq!(snapshot.devices.len(), 0);
    assert_eq!(snapshot.chats.len(), 1);
    assert_eq!(snapshot.chats[0].id, chat);
    Ok(())
}

#[test]
fn a_device_links_without_an_enrollment() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_chat, b_chat) = fixture.pair()?;
    alice.set_link_pause(Duration::ZERO);
    let code = alice.link_device(PASSWORD)?;
    assert_eq!(
        Client::link_connection(&code)?.endpoint,
        fixture.connection().endpoint
    );
    let (mut phone, sas) = from_link(&fixture, "a2", &code)?;
    assert_eq!(phone.snapshot()?.link_sas.as_deref(), Some(&*sas));
    // Before the reply, no action that makes a log can run.
    let error = phone.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotLinked));
    let error = phone.create_group("Club").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotLinked));
    alice.sync()?;
    assert_eq!(request_of(&alice), Some(("Phone".to_owned(), sas)));
    alice.confirm_link(true)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.len(), 1);
    let p_chat = chats[0].id.clone();
    // The enrollment of the reply makes new logs work.
    phone.create_contact(&named("Chat"))?;
    phone.create_group("Club")?;
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&got));
    let sent = ("from the phone".to_owned(), true);
    assert!(texts(&alice, &a_chat)?.contains(&sent));
    Ok(())
}

#[test]
fn a_device_with_no_reply_stays_unlinked_and_can_retry() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let (mut phone, _) = from_link(&fixture, "d2", &code)?;
    advance_server_clock(LINK_LIFETIME + 25 * 60 * 60);
    Client::advance_clock(LINK_LIFETIME + 25 * 60 * 60);
    phone.sync()?;
    let snapshot = phone.snapshot()?;
    assert!(snapshot.link_sas.is_none());
    let error = phone.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotLinked));
    // A new code works on the same profile.
    let code = first.link_device(PASSWORD)?;
    let sas = phone.join_device(&code, "Phone")?;
    first.sync()?;
    assert_eq!(request_of(&first), Some(("Phone".to_owned(), sas)));
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut phone])?;
    phone.create_contact(&named("Chat"))?;
    Ok(())
}

#[test]
fn a_damaged_link_code_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    // One changed character in the envelope: the tag fails.
    let mut chars: Vec<char> = code.chars().collect();
    let at = chars.len() / 2;
    chars[at] = if chars[at] == 'A' { 'B' } else { 'A' };
    let damaged: String = chars.into_iter().collect();
    let vault = Vault::create(&fixture.root.path().join("x"), PASSWORD)?;
    let Err(error) = Client::initialize_from_link(
        vault,
        im_core::client::single(fixture.mailbox()),
        &damaged,
        "Phone",
    ) else {
        panic!("a damaged link code must fail");
    };
    assert_eq!(problem(&error), None);
    assert_eq!(error.to_string(), "invalid link code");
    Ok(())
}

#[test]
fn a_newer_link_code_says_newer_version() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    // Make the magic IMLNK009 with the same bytes after it.
    let mut bytes = im_wire::envelope::open(&code).unwrap().to_vec();
    bytes[..8].copy_from_slice(b"IMLNK009");
    let newer = im_wire::envelope::seal(&bytes)?.to_string();
    let error = second.join_device(&newer, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Newer));
    assert_eq!(
        DeviceProblem::Newer.description(),
        "This code is from a newer version; update the app"
    );
    Ok(())
}

#[test]
fn a_link_code_makes_no_reply_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut phone = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    // Only the self log of D1 exists: the code made no other log.
    let logs = fixture.shared.count("create_log");
    assert_eq!(logs, 1);
    phone.join_device(&code, "Phone")?;
    first.sync()?;
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut phone])?;
    assert_eq!(phone.snapshot()?.devices.len(), 2);
    assert_eq!(fixture.shared.count("create_log"), logs);
    Ok(())
}

#[test]
fn an_old_link_code_says_older_version() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    // The body of today in the plain form before the envelope, and an
    // older magic in the envelope.
    let mut bytes = im_wire::envelope::open(&code).unwrap().to_vec();
    bytes[..8].copy_from_slice(b"IMLNK004");
    let plain = format!("tnom:{}", URL_SAFE_NO_PAD.encode(&bytes));
    let sealed = im_wire::envelope::seal(&bytes)?.to_string();
    for old in [plain, sealed] {
        let error = second.join_device(&old, "Phone").unwrap_err();
        assert_eq!(problem(&error), Some(DeviceProblem::Older));
    }
    assert_eq!(
        DeviceProblem::Older.description(),
        "This code is from an older version; ask for a new code"
    );
    Ok(())
}

#[test]
fn a_code_holder_cannot_read_the_reply() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut phone = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let seen = LinkCode::decode(&code, now)?;
    phone.join_device(&code, "Phone")?;
    first.sync()?;
    first.confirm_link(true)?;
    // D1 writes the reply to the slot; D2 has not read it yet.
    first.sync()?;
    let (number, read) = phone.link_answer().unwrap();
    assert!(number > 0);
    let fetch = |read: Fixed<32>| {
        fixture.mailbox().request(Operation::FetchAnswer {
            join_box: seen.join_box.clone(),
            number,
            read,
        })
    };
    // The code holds no read token; the pin and the write token are the
    // values of it that a holder could try.
    for guess in [seen.pin.clone(), seen.write.clone()] {
        let error = fetch(guess).err().unwrap();
        assert!(matches!(
            error.downcast_ref::<ServiceError>(),
            Some(ServiceError(Code::Unauthorized))
        ));
    }
    // The read token of D2 gets the answer.
    let Reply::Answer { answer } = fetch(read)? else {
        panic!("expected an answer");
    };
    assert!(answer.is_some());
    sync_all(&mut [&mut first, &mut phone])?;
    assert_eq!(phone.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_lost_post_reply_on_a_link_posts_again_and_links() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let vault = Vault::create(&fixture.root.path().join("d2"), PASSWORD)?;
    fixture.fault(Fault::LosePostReply);
    let failed = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    );
    assert!(failed.is_err());
    fixture.fault(Fault::None);
    // The attempt stays: the next start posts the same request again and
    // gets the first number back.
    let mut phone = fixture.reopen("d2")?;
    phone.sync()?;
    let sas = phone.snapshot()?.link_sas.unwrap();
    first.sync()?;
    assert_eq!(request_of(&first), Some(("Phone".to_owned(), sas)));
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut phone])?;
    assert_eq!(phone.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_failed_first_link_resumes_setup_instead_of_an_empty_client(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let path = fixture.root.path().join("d2");
    let vault = Vault::create(&path, PASSWORD)?;
    fixture.fault(Fault::PostUnavailable);
    let failed = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    );
    let error = failed.err().unwrap();
    assert_eq!(
        im_core::client::Problem::from_error(&error),
        Some(im_core::client::Problem::Unavailable)
    );
    fixture.fault(Fault::None);
    // The setup form shows again: the state has no connection.
    let vault = Vault::open(&path, PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    let (mut phone, sas) = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    first.sync()?;
    assert_eq!(request_of(&first), Some(("Phone".to_owned(), sas)));
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut phone])?;
    assert_eq!(phone.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_waiting_link_keeps_its_connection_after_reopen() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let (phone, _) = from_link(&fixture, "d2", &code)?;
    drop(phone);
    let vault = Vault::open(&fixture.root.path().join("d2"), PASSWORD)?;
    assert_eq!(
        Client::connection(&vault)?.map(|c| c.endpoint),
        Some(fixture.connection().endpoint)
    );
    Ok(())
}

#[test]
fn a_profile_with_only_a_registration_keeps_its_connection() -> Result<()>
{
    let fixture = Fixture::new()?;
    let client = fixture.client("a")?;
    drop(client);
    fixture.edit_state("a", |state| {
        let gateway = &mut state["gateways"][0];
        gateway["registration"] = gateway["enrollment"].take();
        state["own"] = serde_json::Value::Null;
    })?;
    let vault = Vault::open(&fixture.root.path().join("a"), PASSWORD)?;
    assert!(Client::connection(&vault)?.is_some());
    Ok(())
}

#[test]
fn a_linked_device_pays_with_its_own_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.link_device(PASSWORD)?;
    let (mut phone, _) = from_link(&fixture, "a2", &code)?;
    alice.sync()?;
    alice.confirm_link(true)?;
    sync_all(&mut [&mut alice, &mut phone])?;
    // the reply gives the registration and no token
    let view = phone.snapshot()?.gateways[0].clone();
    assert!(view.registered);
    assert_eq!(view.chat_tokens, 0);
    drop(alice);
    let first = stock_of(&fixture, "a", 0);
    assert!(!first.is_empty());
    let issued = fixture.shared.count("issue");
    phone.create_contact(&named("Chat"))?;
    assert_eq!(fixture.shared.count("issue"), issued + 1);
    drop(phone);
    let second = stock_of(&fixture, "a2", 0);
    assert!(!second.is_empty());
    assert_eq!(stock_of(&fixture, "a", 0), first);
    assert!(second.iter().all(|token| !first.contains(token)));
    Ok(())
}

#[test]
fn a_linked_device_holds_both_secrets_of_a_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    // a profile from `ims1:` makes a group that its enrollment paid
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(Duration::ZERO);
    alice.create_group("Club")?;
    // then it redeems a voucher, so that it holds both secrets
    alice.redeem(&fixture.voucher())?;
    let code = alice.link_device(PASSWORD)?;
    let (mut phone, _) = from_link(&fixture, "a2", &code)?;
    alice.sync()?;
    alice.confirm_link(true)?;
    settle(&mut [&mut alice, &mut phone])?;
    let chat = only_chat(&phone)?;
    drop(phone);
    let state = fixture.read_state("a2")?;
    assert!(state["gateways"][0]["registration"].is_string());
    assert!(state["gateways"][0]["enrollment"].is_string());
    // the log of the group is paid by the enrollment: the join box
    // of an invitation needs the enrollment too
    let mut phone = fixture.reopen("a2")?;
    assert!(!phone.create_invite(chat, once())?.is_empty());
    Ok(())
}

/// A primary with two more linked devices.
fn three_devices(fixture: &Fixture) -> Result<(Client, Client, Client)> {
    let mut first = fixture.client("d1")?;
    first.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [], "Phone")?;
    let mut laptop = fixture.client("d3")?;
    link(&mut first, &mut laptop, &mut [&mut phone], "Laptop")?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    Ok((first, phone, laptop))
}

#[test]
fn each_device_gets_the_manage_token_of_the_self_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    let (_, write, manage) = first.self_tokens()?;
    assert!(manage.is_some());
    for device in [&mut phone, &mut laptop] {
        assert_eq!(device.self_tokens()?.1, write);
        assert_eq!(device.self_tokens()?.2, manage);
    }
    Ok(())
}

fn leaf_of(client: &Client, name: &str) -> Result<MemberId> {
    Ok(client
        .snapshot()?
        .devices
        .into_iter()
        .find(|device| device.name == name)
        .expect("the device")
        .leaf)
}

fn primary_leaf(client: &Client) -> Result<MemberId> {
    Ok(client
        .snapshot()?
        .devices
        .into_iter()
        .find(|device| device.primary)
        .expect("a primary")
        .leaf)
}

#[test]
fn a_wrong_password_removes_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    let error =
        phone.remove_device(&leaf, b"not the password").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::WrongPassword));
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    assert_eq!(first.snapshot()?.devices.len(), 3);
    Ok(())
}

#[test]
fn a_device_cannot_remove_itself() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_first, mut phone, _laptop) = three_devices(&fixture)?;
    let own = leaf_of(&phone, "Phone")?;
    let error = phone.remove_device(&own, PASSWORD).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::RemoveSelf));
    Ok(())
}

#[test]
fn a_device_removes_another_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    for client in [&first, &phone] {
        let devices = client.snapshot()?.devices;
        assert_eq!(devices.len(), 2);
        assert!(devices.iter().all(|device| device.name != "Laptop"));
    }
    Ok(())
}

#[test]
fn a_device_removes_the_primary_and_becomes_primary() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = primary_leaf(&phone)?;
    phone.remove_device(&leaf, PASSWORD)?;
    settle(&mut [&mut phone, &mut laptop, &mut first])?;
    let devices = laptop.snapshot()?.devices;
    assert_eq!(devices.len(), 2);
    let primary = devices.iter().find(|device| device.primary).unwrap();
    assert_eq!(primary.name, "Phone");
    Ok(())
}

#[test]
fn the_removed_device_sees_it() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    assert!(laptop.snapshot()?.removed);
    assert!(!phone.snapshot()?.removed);
    Ok(())
}

/// alice with a direct chat and a group with bob, then two more own
/// devices that take both chats.
fn chats_and_devices(
    fixture: &Fixture,
) -> Result<(Client, Client, Client, Client, String, String)> {
    let (mut first, mut bob, _, b_direct) = fixture.pair()?;
    first.set_link_pause(Duration::ZERO);
    let groups = group_of(&mut [&mut first, &mut bob])?;
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [&mut bob], "Phone")?;
    let mut laptop = fixture.client("d3")?;
    link(&mut first, &mut laptop, &mut [&mut phone, &mut bob], "Laptop")?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    }
    Ok((first, phone, laptop, bob, b_direct, groups[1].clone()))
}

#[test]
fn a_leaf_record_keeps_a_device_that_sent_no_leaves() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut bob, _, direct) = fixture.pair()?;
    first.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [&mut bob], "Phone")?;
    let mut laptop = fixture.client("d3")?;
    laptop.hold_leaves(true);
    link(&mut first, &mut laptop, &mut [&mut phone, &mut bob], "Laptop")?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    }
    assert_eq!(bob.leaf_count(&direct)?, 4);
    let leaf = primary_leaf(&phone)?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    // the first device went; the laptop stays in the direct chat
    assert_eq!(bob.leaf_count(&direct)?, 3);
    Ok(())
}

/// The clients and the chats of a laptop that a removal took from its
/// chats: `direct` and `group` are the IDs on the laptop, `b_direct`
/// and `b_group` the IDs on bob.
struct LostLaptop {
    first: Client,
    phone: Client,
    laptop: Client,
    bob: Client,
    b_direct: String,
    b_group: String,
    direct: String,
    group: String,
}

impl LostLaptop {
    fn settle(&mut self) -> Result<()> {
        settle(&mut [
            &mut self.first,
            &mut self.phone,
            &mut self.laptop,
            &mut self.bob,
        ])
    }
}

/// alice with a direct chat and a group with bob, a message in each,
/// and two more own devices. The first device knows no leaf of the
/// laptop, so its removal of the phone takes the laptop from each chat
/// too. With `hold`, the first device takes no `lost` record.
fn a_lost_laptop(fixture: &Fixture, hold: bool) -> Result<LostLaptop> {
    let (mut first, mut bob, _, b_direct) = fixture.pair()?;
    first.set_link_pause(Duration::ZERO);
    // bob owns the group, so that alice can leave it
    let groups = group_of(&mut [&mut bob, &mut first])?;
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [&mut bob], "Phone")?;
    let mut laptop = fixture.client("d3")?;
    laptop.hold_leaves(true);
    link(&mut first, &mut laptop, &mut [&mut phone, &mut bob], "Laptop")?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    }
    bob.send(b_direct.clone(), "to the direct chat")?;
    bob.send(groups[0].clone(), "to the group")?;
    settle(&mut [&mut bob, &mut first, &mut phone, &mut laptop])?;
    let direct = only_chat_of(&laptop, "Chat")?;
    let group = only_chat_of(&laptop, "Team")?;
    first.hold_returns(hold);
    first.forget_bindings()?;
    let leaf = leaf_of(&first, "Phone")?;
    first.remove_device(&leaf, PASSWORD)?;
    let mut lost = LostLaptop {
        first,
        phone,
        laptop,
        bob,
        b_direct,
        b_group: groups[0].clone(),
        direct,
        group,
    };
    for _ in 0..4 {
        lost.settle()?;
    }
    Ok(lost)
}

#[test]
fn a_device_taken_from_a_chat_marks_it_lost() -> Result<()> {
    let fixture = Fixture::new()?;
    let LostLaptop {
        mut bob,
        mut laptop,
        b_direct,
        b_group,
        direct,
        group,
        ..
    } = a_lost_laptop(&fixture, true)?;
    assert_eq!(bob.leaf_count(&b_direct)?, 2);
    assert_eq!(bob.leaf_count(&b_group)?, 2);
    let chats = laptop.snapshot()?.chats;
    for id in [&direct, &group] {
        let chat = chats.iter().find(|chat| &chat.id == id).unwrap();
        assert_eq!(chat.problem, Some(Problem::Lost), "{}", chat.label);
        assert_eq!(texts(&laptop, id)?.len(), 1, "{}", chat.label);
    }
    assert_eq!(
        Problem::Lost.description(),
        "This device was taken from this chat. It comes back when your \
         main device is online."
    );
    // a lost chat sends nothing, takes no change, and commits nothing
    let lost = |error: anyhow::Error| {
        error.downcast_ref::<ClientProblem>().map(|p| p.0)
    };
    let error = laptop.send(group.clone(), "lost").unwrap_err();
    assert_eq!(lost(error), Some(Problem::Lost));
    let logs = [laptop.log_write(&direct)?.0, laptop.log_write(&group)?.0];
    let before = logs.clone().map(|log| fixture.appends_to(&log));
    let error = laptop.set_title(group.clone(), "New").unwrap_err();
    assert_eq!(lost(error), Some(Problem::Lost));
    for _ in 0..4 {
        laptop.sync()?;
    }
    assert_eq!(logs.map(|log| fixture.appends_to(&log)), before);
    Ok(())
}

/// The laptop gets one chat of a lost laptop back: the chat has no
/// problem, keeps the message of before, shows no moved line, and
/// sends to bob again.
fn a_lost_chat_comes_back(direct: bool) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut lost = a_lost_laptop(&fixture, false)?;
    for _ in 0..6 {
        lost.settle()?;
    }
    let (id, b_id, old) = if direct {
        (lost.direct.clone(), lost.b_direct.clone(), "to the direct chat")
    } else {
        (lost.group.clone(), lost.b_group.clone(), "to the group")
    };
    let chats = lost.laptop.snapshot()?.chats;
    let chat = chats.iter().find(|chat| chat.id == id).unwrap();
    assert_eq!(chat.problem, None);
    assert!(texts(&lost.laptop, &id)?.contains(&(old.to_owned(), false)));
    let moved = "Earlier messages are on your other devices";
    assert!(!events(&lost.laptop, &id)?.iter().any(|e| e == moved));
    assert_eq!(lost.first.returned_count()?, 2);
    let returns = lost.first.snapshot()?.returns;
    assert_eq!(returns.len(), 2);
    assert!(returns.iter().all(|r| r.device == "Laptop"));
    lost.laptop.send(id.clone(), "back again")?;
    lost.settle()?;
    let got = texts(&lost.bob, &b_id)?;
    assert!(got.contains(&("back again".to_owned(), false)));
    Ok(())
}

#[test]
fn a_lost_device_gets_the_group_back_with_its_history() -> Result<()> {
    a_lost_chat_comes_back(false)
}

#[test]
fn a_lost_device_gets_the_direct_chat_back_with_its_history() -> Result<()>
{
    a_lost_chat_comes_back(true)
}

#[test]
fn a_removed_device_is_not_brought_back() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, _, _) =
        chats_and_devices(&fixture)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..6 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    assert!(laptop.snapshot()?.removed);
    assert_eq!(first.returned_count()?, 0);
    assert_eq!(first.lost_taken()?, 0);
    assert!(first.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_delete_in_a_lost_chat_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut lost = a_lost_laptop(&fixture, true)?;
    let chats = [
        (lost.direct.clone(), "to the direct chat"),
        (lost.group.clone(), "to the group"),
    ];
    for (id, text) in chats {
        let message = lost
            .laptop
            .snapshot()?
            .chats
            .into_iter()
            .find(|chat| chat.id == id)
            .unwrap()
            .messages
            .into_iter()
            .find(|m| m.text == text)
            .unwrap();
        let log = lost.laptop.log_write(&id)?.0;
        let before = fixture.appends_to(&log);
        let error = lost
            .laptop
            .delete_message_unchecked(id.clone(), &message.id)
            .unwrap_err();
        let problem = error.downcast_ref::<ClientProblem>().map(|p| p.0);
        assert_eq!(problem, Some(Problem::Lost));
        // nothing waits: the text stays, and no append goes
        for _ in 0..2 {
            lost.laptop.sync()?;
        }
        assert_eq!(fixture.appends_to(&log), before);
        let kept = (text.to_owned(), false);
        assert!(texts(&lost.laptop, &id)?.contains(&kept));
    }
    Ok(())
}

#[test]
fn the_primary_drops_transfers_of_a_removed_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut bob, _, _) = fixture.pair()?;
    let (mut carol, _) = contact(&fixture, &mut first, "c")?;
    first.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [&mut bob, &mut carol], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut bob, &mut carol])?;
    }
    assert!(first.snapshot()?.transfers.is_empty());
    // the pause after the first add keeps the second transfer open
    first.set_link_pause_fixed(Duration::from_secs(60));
    let mut laptop = fixture.client("d3")?;
    let others = &mut [&mut phone, &mut bob, &mut carol];
    link(&mut first, &mut laptop, others, "Laptop")?;
    settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    assert_eq!(laptop.snapshot()?.chats.len(), 1);
    assert_eq!(first.snapshot()?.transfers.len(), 1);
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [
            &mut phone,
            &mut first,
            &mut laptop,
            &mut bob,
            &mut carol,
        ])?;
    }
    assert!(laptop.snapshot()?.removed);
    assert!(first.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_person_leaves_a_lost_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut lost = a_lost_laptop(&fixture, true)?;
    let log = lost.laptop.log_write(&lost.group)?.0;
    let before = fixture.appends_to(&log);
    // the leave sends no proposal from the old epoch
    lost.laptop.leave(lost.group.clone())?;
    assert_eq!(fixture.appends_to(&log), before);
    assert!(lost
        .laptop
        .snapshot()?
        .chats
        .iter()
        .all(|c| c.id != lost.group));
    // the first device leaves for the person
    lost.settle()?;
    lost.settle()?;
    assert_eq!(
        lost.bob
            .snapshot()?
            .chats
            .iter()
            .find(|c| c.id == lost.b_group)
            .unwrap()
            .members
            .len(),
        1
    );
    assert!(lost
        .first
        .snapshot()?
        .chats
        .iter()
        .all(|c| c.label != "Team"));
    Ok(())
}

#[test]
fn the_removed_device_leaves_each_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, direct, group) =
        chats_and_devices(&fixture)?;
    // bob and three devices of alice
    assert_eq!(bob.leaf_count(&direct)?, 4);
    assert_eq!(bob.leaf_count(&group)?, 4);
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    assert_eq!(bob.leaf_count(&direct)?, 3);
    assert_eq!(bob.leaf_count(&group)?, 3);
    // the devices that stay still talk with bob
    let a_direct = first.snapshot()?.chats[0].id.clone();
    phone.send(only_chat_of(&phone, "Chat")?, "from the phone")?;
    first.send(a_direct, "from the first")?;
    settle(&mut [&mut phone, &mut first, &mut bob])?;
    let got = texts(&bob, &direct)?;
    assert!(got.iter().any(|(text, _)| text == "from the phone"));
    assert!(got.iter().any(|(text, _)| text == "from the first"));
    Ok(())
}

#[test]
fn a_removal_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, direct, _) =
        chats_and_devices(&fixture)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    phone.sync()?;
    drop(phone);
    let mut phone = fixture.reopen("d2")?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    assert_eq!(bob.leaf_count(&direct)?, 3);
    Ok(())
}

fn only_chat_of(client: &Client, label: &str) -> Result<String> {
    Ok(client
        .snapshot()?
        .chats
        .into_iter()
        .find(|chat| chat.label == label)
        .expect("the chat")
        .id)
}

#[test]
fn two_removals_at_the_same_time_end_with_one() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let laptop_leaf = leaf_of(&phone, "Laptop")?;
    let phone_leaf = leaf_of(&laptop, "Phone")?;
    let kept = first.self_tokens()?;
    phone.remove_device(&laptop_leaf, PASSWORD)?;
    laptop.remove_device(&phone_leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut laptop, &mut first])?;
    }
    let removed = [phone.snapshot()?.removed, laptop.snapshot()?.removed];
    assert_eq!(removed.iter().filter(|r| **r).count(), 1, "{removed:?}");
    assert_eq!(first.snapshot()?.devices.len(), 2);
    // the staying devices hold one set of new self log tokens, and the
    // removed device's old ones are refused
    let staying = if removed[0] { &mut laptop } else { &mut phone };
    assert_rotated(&fixture, [staying, &mut first], kept)
}

#[test]
fn a_lost_removal_race_shows_its_name() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let laptop_leaf = leaf_of(&phone, "Laptop")?;
    let phone_leaf = leaf_of(&laptop, "Phone")?;
    phone.remove_device(&laptop_leaf, PASSWORD)?;
    laptop.remove_device(&phone_leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut laptop, &mut first])?;
    }
    // the device that rotated second lost the race, and was removed
    let (lost, won, name) = if phone.snapshot()?.removed {
        (&mut phone, &mut laptop, "Laptop")
    } else {
        (&mut laptop, &mut phone, "Phone")
    };
    assert_eq!(lost.snapshot()?.removal_lost.as_deref(), Some(name));
    assert_eq!(won.snapshot()?.removal_lost, None);
    lost.clear_removal_lost()?;
    assert_eq!(lost.snapshot()?.removal_lost, None);
    Ok(())
}

#[test]
fn a_lost_removal_of_a_gone_device_shows_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    first.remove_device(&leaf_of(&first, "Laptop")?, PASSWORD)?;
    phone.remove_device(&leaf_of(&phone, "Laptop")?, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop])?;
    }
    assert!(laptop.snapshot()?.removed);
    // the laptop went by the other removal: no notice is needed
    assert_eq!(first.snapshot()?.removal_lost, None);
    assert_eq!(phone.snapshot()?.removal_lost, None);
    Ok(())
}

#[test]
fn a_removed_slot_takes_a_new_link() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = leaf_of(&first, "Laptop")?;
    first.remove_device(&leaf, PASSWORD)?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    let mut tablet = fixture.client("d4")?;
    link(&mut first, &mut tablet, &mut [&mut phone], "Tablet")?;
    assert_eq!(first.snapshot()?.devices.len(), 3);
    Ok(())
}

#[test]
fn a_primary_with_no_roots_cannot_link() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, _, mut bob, _, _) =
        chats_and_devices(&fixture)?;
    let leaf = phone
        .snapshot()?
        .devices
        .into_iter()
        .find(|device| device.primary)
        .expect("a primary")
        .leaf;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut first, &mut bob])?;
    }
    assert!(phone.snapshot()?.devices.iter().any(|d| d.this && d.primary));
    let error = phone.link_device(PASSWORD).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NoRoots));
    Ok(())
}

// The append of the removed device with the write token it kept.
fn old_append(
    fixture: &Fixture,
    (log, write): (im_wire::LogId, im_wire::Token),
) -> Result<Reply> {
    fixture.mailbox().request(Operation::Append {
        log,
        write,
        record: Blob::new(vec![1; 16])?,
        record_hash: None,
    })
}

#[test]
fn a_removed_device_cannot_append() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, _, _) =
        chats_and_devices(&fixture)?;
    // the group of alice: alice is its owner
    let team = only_chat_of(&laptop, "Team")?;
    let kept = laptop.log_write(&team)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    let refused = old_append(&fixture, kept).unwrap_err();
    assert!(matches!(
        refused.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Unauthorized))
    ));
    Ok(())
}

#[test]
fn a_peer_manager_rotates_after_a_device_removal() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, _, _) =
        chats_and_devices(&fixture)?;
    // bob makes a group and invites alice: bob holds manage
    let groups = group_of(&mut [&mut bob, &mut first])?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut phone, &mut laptop, &mut bob])?;
    }
    let team = only_chat_of(&laptop, "Team")
        .or_else(|_| only_chat_of(&laptop, &groups[1]))?;
    let kept = laptop.log_write(&team)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    let refused = old_append(&fixture, kept).unwrap_err();
    assert!(matches!(
        refused.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Unauthorized))
    ));
    Ok(())
}

/// The old write and manage tokens of a group chat are refused.
fn assert_group_refused(
    fixture: &Fixture,
    (log, write): (im_wire::LogId, im_wire::Token),
    manage: im_wire::Token,
) -> Result<()> {
    assert!(unauthorized(old_append(fixture, (log.clone(), write))));
    let rotate = fixture.mailbox().request(Operation::RotateTokens {
        log,
        manage,
        read_hash: Fixed([1; 32]),
        write_hash: Fixed([2; 32]),
        manage_hash: Fixed([3; 32]),
    });
    assert!(unauthorized(rotate));
    Ok(())
}

/// After the removal, bob takes the new tokens and sends a text that
/// the phone reads.
fn bob_sends_after_rotation(
    phone: &mut Client,
    bob: &mut Client,
    b_group: &str,
) -> Result<()> {
    let team = only_chat_of(phone, "Team")?;
    for _ in 0..3 {
        settle(&mut [&mut *bob, &mut *phone])?;
    }
    bob.send(b_group.to_owned(), "after the rotation")?;
    settle(&mut [&mut *bob, &mut *phone])?;
    let texts = texts(phone, &team)?;
    assert!(texts.iter().any(|(text, _)| text == "after the rotation"));
    Ok(())
}

#[test]
fn a_manager_removal_rotates_the_group_at_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_first, mut phone, mut laptop, mut bob, _, b_group) =
        chats_and_devices(&fixture)?;
    // alice owns the group: the laptop holds write and manage
    let team = only_chat_of(&laptop, "Team")?;
    let kept = laptop.log_write(&team)?;
    let manage = laptop.chat_manage(&team)?.expect("the manage token");
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    // only the phone runs: no other member rotates for it
    for _ in 0..8 {
        phone.sync()?;
    }
    assert_group_refused(&fixture, kept.clone(), manage.clone())?;
    bob_sends_after_rotation(&mut phone, &mut bob, &b_group)?;
    assert_kept_old(&mut laptop, &team, kept, manage)
}

/// The removed laptop syncs and still holds only its old tokens: no
/// access record gave it the new ones.
fn assert_kept_old(
    laptop: &mut Client,
    team: &str,
    kept: (im_wire::LogId, im_wire::Token),
    manage: im_wire::Token,
) -> Result<()> {
    for _ in 0..3 {
        let _ = laptop.sync();
    }
    assert_eq!(laptop.log_write(team)?, kept);
    assert_eq!(laptop.chat_manage(team)?, Some(manage));
    Ok(())
}

#[test]
fn a_lost_removal_race_gives_no_tokens_to_the_removed() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, _, b_group) =
        chats_and_devices(&fixture)?;
    let team = only_chat_of(&laptop, "Team")?;
    let kept = laptop.log_write(&team)?;
    let manage = laptop.chat_manage(&team)?.expect("the manage token");
    let leaf = leaf_of(&phone, "Laptop")?;
    // the phone makes its removal commit, but cannot rotate yet
    phone.refuse_next_rotate(Code::Unavailable, u8::MAX);
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        let _ = phone.sync();
    }
    // the first appends a commit at the same epoch: the removal of the
    // phone loses the race after its rotation
    let f_team = only_chat_of(&first, "Team")?;
    first.set_title(f_team, "Team 2")?;
    first.sync()?;
    phone.refuse_next_rotate(Code::Unavailable, 0);
    phone.sync()?;
    assert_kept_old(&mut laptop, &team, kept.clone(), manage.clone())?;
    for _ in 0..8 {
        phone.sync()?;
    }
    assert_group_refused(&fixture, kept.clone(), manage.clone())?;
    let team_label = "Team 2";
    let p_team = only_chat_of(&phone, team_label)?;
    for _ in 0..3 {
        settle(&mut [&mut bob, &mut phone])?;
    }
    bob.send(b_group, "after the race")?;
    settle(&mut [&mut bob, &mut phone])?;
    let texts = texts(&phone, &p_team)?;
    assert!(texts.iter().any(|(text, _)| text == "after the race"));
    assert_kept_old(&mut laptop, &team, kept, manage)
}

#[test]
fn a_stop_after_the_group_rotation_goes_on() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_first, mut phone, mut laptop, mut bob, _, b_group) =
        chats_and_devices(&fixture)?;
    let team = only_chat_of(&laptop, "Team")?;
    let kept = laptop.log_write(&team)?;
    let manage = laptop.chat_manage(&team)?.expect("the manage token");
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.stop_after_group_rotation(true);
    phone.remove_device(&leaf, PASSWORD)?;
    let mut stopped = false;
    for _ in 0..8 {
        if let Err(error) = phone.sync() {
            assert_eq!(
                error.to_string(),
                "stopped after the group rotation"
            );
            stopped = true;
            break;
        }
    }
    assert!(stopped, "no rotating removal commit");
    drop(phone);
    let mut phone = fixture.reopen("d2")?;
    for _ in 0..8 {
        phone.sync()?;
    }
    assert_group_refused(&fixture, kept.clone(), manage.clone())?;
    bob_sends_after_rotation(&mut phone, &mut bob, &b_group)?;
    assert_kept_old(&mut laptop, &team, kept, manage)
}

/// Each side of a direct chat sends a text that the other side reads.
fn direct_talk(
    a: (&mut Client, &str),
    b: (&mut Client, &str),
    others: &mut [&mut Client],
) -> Result<()> {
    let (alice, a_chat) = a;
    let (bob, b_chat) = b;
    alice.send(a_chat.to_owned(), "from alice after")?;
    bob.send(b_chat.to_owned(), "from bob after")?;
    let mut all: Vec<&mut Client> = vec![&mut *alice, &mut *bob];
    all.extend(others.iter_mut().map(|client| &mut **client));
    settle(&mut all)?;
    let got = texts(bob, b_chat)?;
    assert!(got.iter().any(|(text, _)| text == "from alice after"));
    let got = texts(alice, a_chat)?;
    assert!(got.iter().any(|(text, _)| text == "from bob after"));
    Ok(())
}

#[test]
fn a_removal_in_a_direct_chat_rotates_its_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, b_direct, _) =
        chats_and_devices(&fixture)?;
    // alice made the direct chat: the laptop holds write and manage
    let direct = only_chat_of(&laptop, "Chat")?;
    let kept = laptop.log_write(&direct)?;
    let manage = laptop.chat_manage(&direct)?.expect("the manage token");
    let bob_kept = bob.log_write(&b_direct)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut phone, &mut first, &mut laptop, &mut bob])?;
    }
    assert_group_refused(&fixture, kept.clone(), manage.clone())?;
    // bob holds the new write token: not the old one
    assert_ne!(bob.log_write(&b_direct)?, bob_kept);
    let p_direct = only_chat_of(&phone, "Chat")?;
    direct_talk(
        (&mut phone, &p_direct),
        (&mut bob, &b_direct),
        &mut [&mut first],
    )?;
    let f_direct = only_chat_of(&first, "Chat")?;
    direct_talk(
        (&mut first, &f_direct),
        (&mut bob, &b_direct),
        &mut [&mut phone],
    )?;
    assert_kept_old(&mut laptop, &direct, kept, manage)
}

#[test]
fn a_peer_removal_in_a_direct_chat_rotates_its_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_direct, b_direct) = fixture.pair()?;
    bob.set_link_pause(Duration::ZERO);
    let mut bob_phone = fixture.client("b2")?;
    link(&mut bob, &mut bob_phone, &mut [&mut alice], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut bob, &mut bob_phone])?;
    }
    // bob joined: only alice holds the manage token
    assert_eq!(bob.chat_manage(&b_direct)?, None);
    let phone_direct = only_chat(&bob_phone)?;
    let kept = bob_phone.log_write(&phone_direct)?;
    let manage = alice.chat_manage(&a_direct)?;
    bob.remove_device(&leaf_of(&bob, "Phone")?, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut bob, &mut alice, &mut bob_phone])?;
    }
    assert!(unauthorized(old_append(&fixture, kept.clone())));
    assert_ne!(alice.chat_manage(&a_direct)?, manage);
    direct_talk((&mut alice, &a_direct), (&mut bob, &b_direct), &mut [])?;
    for _ in 0..3 {
        let _ = bob_phone.sync();
    }
    assert_eq!(bob_phone.log_write(&phone_direct)?, kept);
    Ok(())
}

#[test]
fn both_persons_name_the_direct_access_cap() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_direct, b_direct) = fixture.pair()?;
    settle(&mut [&mut alice, &mut bob])?;
    assert!(alice.chat_has(&a_direct, "direct-access-v1")?);
    assert!(bob.chat_has(&b_direct, "direct-access-v1")?);
    Ok(())
}

#[test]
fn a_peer_without_the_direct_access_cap_gets_no_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_direct, b_direct) = fixture.pair()?;
    bob.set_link_pause(Duration::ZERO);
    let mut bob_phone = fixture.client("b2")?;
    link(&mut bob, &mut bob_phone, &mut [&mut alice], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut bob, &mut bob_phone])?;
    }
    drop(alice);
    // bob named no `direct-access-v1`, as an older client
    fixture.edit_state("a", |state| {
        for pair in state["chats"][0]["caps"].as_array_mut().unwrap() {
            pair[1] = serde_json::json!(["devices-v1", "access-v1"]);
        }
    })?;
    let mut alice = fixture.reopen("a")?;
    assert!(!alice.chat_has(&a_direct, "direct-access-v1")?);
    let manage = alice.chat_manage(&a_direct)?;
    let write = bob.log_write(&b_direct)?;
    bob.remove_device(&leaf_of(&bob, "Phone")?, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut bob, &mut alice, &mut bob_phone])?;
    }
    // no rotation: the tokens stay, and the chat goes on
    assert_eq!(alice.chat_manage(&a_direct)?, manage);
    assert_eq!(alice.log_write(&a_direct)?, write);
    assert_eq!(bob.log_write(&b_direct)?, write);
    direct_talk((&mut alice, &a_direct), (&mut bob, &b_direct), &mut [])
}

#[test]
fn an_old_caps_record_goes_again_with_the_direct_access_cap() -> Result<()>
{
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_direct, b_direct) = fixture.pair()?;
    settle(&mut [&mut alice, &mut bob])?;
    drop(alice);
    drop(bob);
    // both sent caps before `direct-access-v1`, as an older build
    for name in ["a", "b"] {
        fixture.edit_state(name, |state| {
            let chat = &mut state["chats"][0];
            chat.as_object_mut().unwrap().remove("caps_names");
            for pair in chat["caps"].as_array_mut().unwrap() {
                pair[1] = serde_json::json!(["devices-v1", "access-v1"]);
            }
        })?;
    }
    let mut alice = fixture.reopen("a")?;
    let mut bob = fixture.reopen("b")?;
    assert!(!alice.chat_has(&a_direct, "direct-access-v1")?);
    settle(&mut [&mut alice, &mut bob])?;
    assert!(alice.chat_has(&a_direct, "direct-access-v1")?);
    assert!(bob.chat_has(&b_direct, "direct-access-v1")?);
    bob.set_link_pause(Duration::ZERO);
    let mut bob_phone = fixture.client("b2")?;
    link(&mut bob, &mut bob_phone, &mut [&mut alice], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut bob, &mut bob_phone])?;
    }
    let manage = alice.chat_manage(&a_direct)?;
    let write = bob.log_write(&b_direct)?;
    bob.remove_device(&leaf_of(&bob, "Phone")?, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut bob, &mut alice, &mut bob_phone])?;
    }
    assert_ne!(alice.chat_manage(&a_direct)?, manage);
    assert_ne!(bob.log_write(&b_direct)?, write);
    direct_talk((&mut alice, &a_direct), (&mut bob, &b_direct), &mut [])
}

#[test]
fn a_new_peer_device_joins_after_a_direct_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, a_direct, _) = fixture.pair()?;
    bob.set_link_pause(Duration::ZERO);
    let mut bob_phone = fixture.client("b2")?;
    link(&mut bob, &mut bob_phone, &mut [&mut alice], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut bob, &mut bob_phone])?;
    }
    bob.remove_device(&leaf_of(&bob, "Phone")?, PASSWORD)?;
    // the service takes the new tokens of alice, and her record waits:
    // bob adds a tablet with the old write token
    alice.stop_after_direct_rotation(true);
    let mut stopped = false;
    for _ in 0..8 {
        bob.sync()?;
        if alice.sync().is_err() {
            stopped = true;
            break;
        }
    }
    assert!(stopped, "no direct rotation");
    let mut tablet = fixture.client("b3")?;
    link(&mut bob, &mut tablet, &mut [], "Tablet")?;
    for _ in 0..3 {
        settle(&mut [&mut bob, &mut tablet])?;
    }
    alice.stop_after_direct_rotation(false);
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut bob, &mut tablet])?;
    }
    let t_direct = only_chat(&tablet)?;
    alice.send(a_direct.clone(), "to the tablet")?;
    settle(&mut [&mut alice, &mut bob, &mut tablet])?;
    let got = texts(&tablet, &t_direct)?;
    assert!(got.iter().any(|(text, _)| text == "to the tablet"));
    tablet.send(t_direct, "from the tablet")?;
    settle(&mut [&mut alice, &mut bob, &mut tablet])?;
    let got = texts(&alice, &a_direct)?;
    assert!(got.iter().any(|(text, _)| text == "from the tablet"));
    Ok(())
}

#[test]
fn a_direct_rotation_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, b_direct, _) =
        chats_and_devices(&fixture)?;
    let direct = only_chat_of(&laptop, "Chat")?;
    let kept = laptop.log_write(&direct)?;
    let manage = laptop.chat_manage(&direct)?.expect("the manage token");
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.stop_after_direct_rotation(true);
    phone.remove_device(&leaf, PASSWORD)?;
    // only the phone runs: it rotates and stops before it saves
    let mut stopped = false;
    for _ in 0..8 {
        if let Err(error) = phone.sync() {
            assert_eq!(
                error.to_string(),
                "stopped after the direct rotation"
            );
            stopped = true;
            break;
        }
    }
    assert!(stopped, "no direct rotation");
    drop(phone);
    let mut phone = fixture.reopen("d2")?;
    for _ in 0..8 {
        phone.sync()?;
    }
    assert_group_refused(&fixture, kept.clone(), manage.clone())?;
    let p_direct = only_chat_of(&phone, "Chat")?;
    direct_talk(
        (&mut phone, &p_direct),
        (&mut bob, &b_direct),
        &mut [&mut first],
    )?;
    assert_kept_old(&mut laptop, &direct, kept, manage)
}

#[test]
fn a_lost_removal_commit_takes_no_leaf() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop, mut bob, direct, _) =
        chats_and_devices(&fixture)?;
    let mut tablet = fixture.client("d4")?;
    link(
        &mut first,
        &mut tablet,
        &mut [&mut phone, &mut laptop, &mut bob],
        "Tablet",
    )?;
    for _ in 0..3 {
        settle(&mut [
            &mut first,
            &mut phone,
            &mut laptop,
            &mut tablet,
            &mut bob,
        ])?;
    }
    assert_eq!(bob.leaf_count(&direct)?, 5);
    // the phone removes the laptop, the first removes the tablet; the
    // first comes first, so the commit of the phone is lost
    let laptop_leaf = leaf_of(&phone, "Laptop")?;
    let tablet_leaf = leaf_of(&first, "Tablet")?;
    phone.remove_device(&laptop_leaf, PASSWORD)?;
    first.remove_device(&tablet_leaf, PASSWORD)?;
    first.sync()?;
    for _ in 0..4 {
        settle(&mut [
            &mut phone,
            &mut first,
            &mut laptop,
            &mut tablet,
            &mut bob,
        ])?;
    }
    // the laptop stays in the profile and in each chat
    assert!(first.snapshot()?.devices.iter().any(|d| d.name == "Laptop"));
    assert!(!laptop.snapshot()?.removed);
    assert_eq!(bob.leaf_count(&direct)?, 4);
    Ok(())
}

fn unauthorized(result: Result<Reply>) -> bool {
    matches!(
        result.unwrap_err().downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Unauthorized))
    )
}

type SelfTokens = (im_wire::LogId, im_wire::Token, Option<im_wire::Token>);

/// The kept tokens of the removed device do not work any more, and the
/// staying devices hold the same new tokens.
fn assert_rotated(
    fixture: &Fixture,
    staying: [&mut Client; 2],
    (log, write, manage): SelfTokens,
) -> Result<()> {
    let manage = manage.expect("the manage token");
    assert!(unauthorized(old_append(
        fixture,
        (log.clone(), write.clone())
    )));
    let rotate = fixture.mailbox().request(Operation::RotateTokens {
        log,
        manage: manage.clone(),
        read_hash: Fixed([1; 32]),
        write_hash: Fixed([2; 32]),
        manage_hash: Fixed([3; 32]),
    });
    assert!(unauthorized(rotate));
    let [one, two] = staying;
    let tokens = one.self_tokens()?;
    assert_eq!(tokens, two.self_tokens()?);
    assert_ne!(tokens.1, write);
    assert_ne!(tokens.2, Some(manage));
    Ok(())
}

#[test]
fn a_removal_rotates_the_self_log_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let kept = first.self_tokens()?;
    let leaf = primary_leaf(&phone)?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut laptop, &mut first])?;
    }
    assert!(first.snapshot()?.removed);
    assert_rotated(&fixture, [&mut phone, &mut laptop], kept)
}

fn notes(client: &Client) -> Result<Vec<String>> {
    let snapshot = client.snapshot()?;
    let Some(chat) = snapshot.chats.iter().find(|chat| chat.saved) else {
        return Ok(Vec::new());
    };
    let texts = chat.messages.iter().map(|m| m.text.clone());
    Ok(texts.filter(|text| !text.is_empty()).collect())
}

#[test]
fn a_staying_device_appends_after_the_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let leaf = primary_leaf(&phone)?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first])?;
    }
    // the laptop still holds the old tokens and the old epoch
    let chat = laptop.saved_chat()?;
    laptop.send(chat, "after the removal")?;
    for _ in 0..4 {
        settle(&mut [&mut laptop, &mut phone])?;
    }
    assert_eq!(notes(&phone)?, vec!["after the removal".to_owned()]);
    assert_eq!(laptop.self_tokens()?, phone.self_tokens()?);
    Ok(())
}

// Three devices; the phone has one own data record that waits in the
// self outbox.
fn one_waiting_event(
    fixture: &Fixture,
) -> Result<(Client, Client, Client)> {
    let (first, mut phone, laptop) = three_devices(fixture)?;
    let chat = phone.create_group("Club")?;
    phone.sync()?;
    phone.clear_label(chat)?;
    assert_eq!(phone.self_outbox_len()?, 1);
    Ok((first, phone, laptop))
}

#[test]
fn three_refusals_show_the_self_log_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_, mut phone, _) = one_waiting_event(&fixture)?;
    phone.refuse_self_appends(Some(Code::Unauthorized));
    // each pass reads the self log and flushes two times: one count
    for pass in 1..=3 {
        assert!(!phone.snapshot()?.self_log_closed, "pass {pass}");
        phone.sync()?;
        assert_eq!(phone.self_refusals()?, pass);
        assert_eq!(phone.self_outbox_len()?, 1);
    }
    assert!(phone.snapshot()?.self_log_closed);
    // one good append opens it again
    phone.refuse_self_appends(None);
    phone.flush_reads()?;
    assert_eq!(phone.self_outbox_len()?, 0);
    assert!(!phone.snapshot()?.self_log_closed);
    Ok(())
}

#[test]
fn one_refusal_shows_no_self_log_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_, mut phone, _) = one_waiting_event(&fixture)?;
    phone.refuse_next_self_append(Code::Unauthorized);
    phone.sync()?;
    assert!(!phone.snapshot()?.self_log_closed);
    for _ in 0..3 {
        phone.sync()?;
        assert!(!phone.snapshot()?.self_log_closed);
    }
    assert_eq!(phone.self_refusals()?, 0);
    Ok(())
}

#[test]
fn a_self_flush_with_no_read_adds_no_refusal() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_, mut phone, _) = one_waiting_event(&fixture)?;
    phone.refuse_self_appends(Some(Code::Unauthorized));
    phone.sync()?;
    for _ in 0..3 {
        phone.flush_reads()?;
    }
    assert_eq!(phone.self_refusals()?, 1);
    assert!(!phone.snapshot()?.self_log_closed);
    Ok(())
}

#[test]
fn new_self_log_tokens_clear_the_refusals() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = one_waiting_event(&fixture)?;
    phone.refuse_self_appends(Some(Code::Unauthorized));
    phone.sync()?;
    phone.sync()?;
    assert_eq!(phone.self_refusals()?, 2);
    // the primary removes the laptop and rotates the self log tokens
    let leaf = leaf_of(&first, "Laptop")?;
    first.remove_device(&leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut first, &mut laptop])?;
    }
    // the phone takes the new tokens: the old refusals do not count
    phone.sync()?;
    assert_eq!(phone.self_refusals()?, 1);
    assert!(!phone.snapshot()?.self_log_closed);
    Ok(())
}

#[test]
fn a_rotation_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let kept = first.self_tokens()?;
    let leaf = primary_leaf(&phone)?;
    phone.stop_after_self_rotation(true);
    phone.remove_device(&leaf, PASSWORD)?;
    assert!(phone.sync().is_err());
    drop(phone);
    let mut phone = fixture.reopen("d2")?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut laptop, &mut first])?;
    }
    assert!(first.snapshot()?.removed);
    assert_rotated(&fixture, [&mut phone, &mut laptop], kept)
}

#[test]
fn a_refused_tokens_record_goes_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let kept = first.self_tokens()?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    // the service refuses the tokens record of the phone for good
    phone.refuse_next_self_append(Code::Invalid);
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut laptop])?;
    }
    assert!(laptop.snapshot()?.removed);
    let tokens = first.self_tokens()?;
    assert_eq!(tokens, phone.self_tokens()?);
    assert_ne!(tokens.1, kept.1);
    assert_ne!(tokens.2, kept.2);
    Ok(())
}

#[test]
fn a_device_with_no_manage_token_removes_with_no_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    first.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("d2")?;
    link(&mut first, &mut phone, &mut [], "Phone")?;
    // the laptop links, and the primary gives it no tokens
    first.hold_tokens(true);
    let mut laptop = fixture.client("d3")?;
    link(&mut first, &mut laptop, &mut [&mut phone], "Laptop")?;
    settle(&mut [&mut first, &mut phone, &mut laptop])?;
    assert_eq!(laptop.self_tokens()?.2, None);
    let before = first.self_tokens()?;
    let leaf = leaf_of(&laptop, "Phone")?;
    laptop.remove_device(&leaf, PASSWORD)?;
    for _ in 0..3 {
        settle(&mut [&mut laptop, &mut first, &mut phone])?;
    }
    assert!(phone.snapshot()?.removed);
    assert_eq!(first.self_tokens()?, before);
    assert_eq!(laptop.self_tokens()?.1, before.1);
    Ok(())
}

#[test]
fn a_primary_with_a_link_code_takes_the_rotated_tokens() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let kept = first.self_tokens()?;
    first.link_device(PASSWORD)?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut laptop])?;
    }
    // the code is open, and its box refuses the old manage token
    first.sync()?;
    first.sync()?;
    let tokens = first.self_tokens()?;
    assert_eq!(tokens, phone.self_tokens()?);
    assert_ne!(tokens.2, kept.2);
    Ok(())
}

#[test]
fn a_remover_keeps_its_tokens_over_an_older_tokens_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    // the tablet links while the primary holds its tokens record
    first.hold_tokens(true);
    let mut tablet = fixture.client("d4")?;
    link(
        &mut first,
        &mut tablet,
        &mut [&mut phone, &mut laptop],
        "Tablet",
    )?;
    settle(&mut [&mut first, &mut tablet, &mut phone, &mut laptop])?;
    let kept = first.self_tokens()?;
    // the primary now appends a record with the old tokens, which the
    // phone has not read when it removes the laptop
    first.hold_tokens(false);
    first.sync()?;
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        settle(&mut [&mut phone, &mut first, &mut tablet, &mut laptop])?;
    }
    assert!(laptop.snapshot()?.removed);
    assert_rotated(&fixture, [&mut phone, &mut first], kept)?;
    assert_eq!(tablet.self_tokens()?, phone.self_tokens()?);
    Ok(())
}

#[test]
fn a_lost_tokens_reply_takes_a_later_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut first, mut phone, mut laptop) = three_devices(&fixture)?;
    let mut tablet = fixture.client("d4")?;
    link(
        &mut first,
        &mut tablet,
        &mut [&mut phone, &mut laptop],
        "Tablet",
    )?;
    settle(&mut [&mut first, &mut tablet, &mut phone, &mut laptop])?;
    // the phone removes the laptop; the service keeps its tokens record,
    // but the reply does not come
    phone.lose_next_tokens_reply();
    let leaf = leaf_of(&phone, "Laptop")?;
    phone.remove_device(&leaf, PASSWORD)?;
    let mut lost = false;
    for _ in 0..6 {
        if phone.sync().is_err() {
            lost = true;
            break;
        }
    }
    assert!(lost, "the tokens record of the phone went");
    // the primary takes the new tokens, removes the tablet, and rotates
    for _ in 0..4 {
        first.sync()?;
    }
    let leaf = leaf_of(&first, "Tablet")?;
    first.remove_device(&leaf, PASSWORD)?;
    for _ in 0..4 {
        first.sync()?;
    }
    settle(&mut [&mut phone, &mut first])?;
    assert_eq!(phone.self_tokens()?, first.self_tokens()?);
    // the phone can append again
    let chat = phone.saved_chat()?;
    phone.send(chat, "after the lost reply")?;
    settle(&mut [&mut phone, &mut first])?;
    assert_eq!(notes(&first)?, vec!["after the lost reply".to_owned()]);
    Ok(())
}

#[test]
fn an_ask_in_a_lost_chat_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut lost = a_lost_laptop(&fixture, true)?;
    let chats = [
        (lost.direct.clone(), lost.b_direct.clone()),
        (lost.group.clone(), lost.b_group.clone()),
    ];
    for (id, bob_id) in chats {
        let to = lost.bob.root_of_chat(&bob_id)?;
        let log = lost.laptop.log_write(&id)?.0;
        let before = fixture.appends_to(&log);
        let asked = lost.laptop.ask_access(&id, &to, None).unwrap_err();
        let offered =
            lost.laptop.offer_access(&id, &to, None).unwrap_err();
        for error in [asked, offered] {
            let problem =
                error.downcast_ref::<ClientProblem>().map(|p| p.0);
            assert_eq!(problem, Some(Problem::Lost));
        }
        for _ in 0..2 {
            lost.laptop.sync()?;
        }
        assert_eq!(fixture.appends_to(&log), before);
    }
    Ok(())
}

#[test]
fn transfer_views_keep_equal_name_devices_distinct() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, bob, chat, _) = fixture.pair()?;
    drop(alice);
    fixture.edit_state("a", |state| {
        state["chats"][0]["caps"] = serde_json::json!([])
    })?;
    let mut alice = fixture.reopen("a")?;
    let mut bob = bob;
    let mut first = fixture.client("a2")?;
    let mut second = fixture.client("a3")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut first, &mut [&mut bob], "Phone")?;
    link(&mut alice, &mut second, &mut [&mut bob, &mut first], "Phone")?;
    settle(&mut [&mut alice, &mut bob, &mut first, &mut second])?;
    let first_id = first
        .snapshot()?
        .devices
        .into_iter()
        .find(|d| d.this)
        .unwrap()
        .leaf;
    let second_id = second
        .snapshot()?
        .devices
        .into_iter()
        .find(|d| d.this)
        .unwrap()
        .leaf;
    let transfers = alice.snapshot()?.transfers;
    assert_eq!(transfers.len(), 2);
    assert!(transfers.iter().all(|t| t.chat == chat));
    assert!(transfers.iter().any(|t| t.device == first_id));
    assert!(transfers.iter().any(|t| t.device == second_id));
    assert!(
        transfers
            .iter()
            .all(|t| t.progress
                == im_core::client::TransferProgress::Waiting)
    );
    Ok(())
}
