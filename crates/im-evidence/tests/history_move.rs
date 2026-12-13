//! The move of the history of each chat to an own device (stage 3c).
mod common;
use anyhow::Result;
use common::Fixture;
use im_wire::{
    Blob, Operation, Outcome, Reply, Request, PROTOCOL_VERSION,
};

#[test]
fn a_transfer_log_is_made_on_a_server_with_the_feature() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, _, _) = fixture.pair()?;
    let log = alice.test_transfer_log()?.expect("a transfer log");
    let mut service = fixture.shared.service.lock().unwrap();
    let response = service.handle(Request {
        version: PROTOCOL_VERSION,
        request_id: 1,
        operation: Operation::Append {
            log: log.log,
            write: log.write,
            record: Blob::new(vec![1; 10])?,
            record_hash: None,
        },
    });
    assert!(matches!(
        response.outcome,
        Outcome::Ok(Reply::Appended { .. })
    ));
    Ok(())
}

use common::devices::{contact, link, only_chat, settle};
use im_core::client::Client;
use im_server::objects::StoreSettings;
use std::time::Duration;

/// Alice with history in a direct chat with bob, and a linked phone
/// that has the chat with the moved line.
fn moved(
    fixture: &Fixture,
    count: usize,
) -> Result<(Client, Client, Client, String, String)> {
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    alice.push_history(&a_chat, count, 0)?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    Ok((alice, phone, bob, a_chat, p_chat))
}

// The texts of the parts, with no event line (an event has no text).
fn texts(parts: &[(Vec<u8>, Vec<String>, bool)]) -> Vec<String> {
    let all = parts.iter().flat_map(|(_, texts, _)| texts.clone());
    all.filter(|text| !text.is_empty()).collect()
}

#[test]
fn an_ask_makes_one_transfer() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, _) = moved(&fixture, 10)?;
    Client::set_parts_per_pass(0);
    phone.ask_history()?;
    phone.ask_history()?;
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 1);
    Client::set_parts_per_pass(32);
    Ok(())
}

#[test]
fn the_parts_hold_each_entry_in_order() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, _) = moved(&fixture, 700)?;
    phone.ask_history()?;
    Client::set_parts_per_pass(1000);
    alice.sync()?;
    let parts = alice.sent_history_parts()?;
    let numbered: Vec<String> =
        (0..700).map(|n| format!("t{n}")).collect();
    let got = texts(&parts);
    assert_eq!(got, numbered);
    assert!(parts.last().is_some_and(|(_, _, last)| *last));
    assert!(parts.iter().rev().skip(1).all(|(_, _, last)| !last));
    assert_eq!(alice.history_outs()?, 0);
    Client::set_parts_per_pass(32);
    Ok(())
}

#[test]
fn an_upload_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, _) = moved(&fixture, 3000)?;
    phone.ask_history()?;
    Client::set_parts_per_pass(2);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 1);
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    Client::set_parts_per_pass(1000);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 0);
    let parts = alice.sent_history_parts()?;
    assert!(parts.len() > 2, "{} parts", parts.len());
    let got = texts(&parts);
    let numbered: Vec<String> =
        (0..3000).map(|n| format!("t{n}")).collect();
    assert_eq!(got, numbered);
    Client::set_parts_per_pass(32);
    Ok(())
}

#[test]
fn a_full_transfer_log_waits() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, _) = moved(&fixture, 3000)?;
    let small = StoreSettings {
        transfer_total_bytes: 64 * 1024,
        ..StoreSettings::default()
    };
    fixture.shared.service.lock().unwrap().set_store_settings(small);
    phone.ask_history()?;
    Client::set_parts_per_pass(1000);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 1);
    let room = StoreSettings::default();
    fixture.shared.service.lock().unwrap().set_store_settings(room);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 0);
    Client::set_parts_per_pass(32);
    Ok(())
}

use common::devices::group_of;
use common::{advance_server_clock, Fault};

const MOVED: &str = "Earlier messages are on your other devices";
const FAILED: &str = "Older messages could not be moved";

fn first_line(client: &Client, id: &str) -> Result<Option<String>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    Ok(chat.messages.first().and_then(|m| m.event.clone()))
}

fn chat_texts(client: &Client, id: &str) -> Result<Vec<String>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    let texts = chat.messages.iter().map(|m| m.text.clone());
    Ok(texts.filter(|text| !text.is_empty()).collect())
}

fn numbered(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("t{n}")).collect()
}

/// As `moved`, but no part goes until the test says so.
fn held(
    fixture: &Fixture,
    count: usize,
) -> Result<(Client, Client, Client, String, String)> {
    Client::set_parts_per_pass(0);
    let all = moved(fixture, count)?;
    Client::set_parts_per_pass(1000);
    Ok(all)
}

#[test]
fn a_new_device_gets_the_whole_history_of_a_direct_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = moved(&fixture, 300)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(300));
    assert_ne!(first_line(&phone, &p_chat)?.as_deref(), Some(MOVED));
    assert_eq!(phone.history_ins()?, 0);
    Ok(())
}

#[test]
fn a_new_device_gets_the_whole_history_of_a_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.push_history(&ids[0], 200, 0)?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    assert_eq!(chat_texts(&phone, &p_group)?, numbered(200));
    Ok(())
}

#[test]
fn a_history_over_a_chat_log_moves() -> Result<()> {
    let fixture = Fixture::new()?;
    fixture.shared.service.lock().unwrap().set_log_limit(1 << 20);
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    alice.push_history(&a_chat, 100, 32 * 1024)?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    let p_chat = only_chat(&phone)?;
    assert_eq!(chat_texts(&phone, &p_chat)?.len(), 100);
    Ok(())
}

#[test]
fn the_old_device_can_go_offline_after_the_upload() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, p_chat) = held(&fixture, 300)?;
    for _ in 0..5 {
        alice.sync()?;
    }
    assert_eq!(alice.history_outs()?, 0);
    drop(alice);
    for _ in 0..4 {
        phone.sync()?;
    }
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(300));
    Ok(())
}

#[test]
fn a_message_on_both_devices_shows_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 10)?;
    let b_chat = only_chat(&bob)?;
    Client::set_parts_per_pass(0);
    bob.send(b_chat, "on both")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Client::set_parts_per_pass(1000);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let texts = chat_texts(&phone, &p_chat)?;
    assert_eq!(texts.iter().filter(|t| *t == "on both").count(), 1);
    assert_eq!(texts.len(), 11);
    Ok(())
}

#[test]
fn a_part_that_comes_twice_is_applied_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 300)?;
    fixture.fault(Fault::LoseAppendReply);
    let _ = alice.sync();
    fixture.fault(Fault::None);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(300));
    Ok(())
}

#[test]
fn a_download_goes_on_after_a_restart() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, p_chat) = held(&fixture, 3000)?;
    alice.sync()?;
    Client::set_parts_per_pass(1);
    phone.sync()?;
    assert_eq!(phone.history_ins()?, 1);
    drop(phone);
    Client::set_parts_per_pass(1000);
    let mut phone = fixture.reopen("a2")?;
    for _ in 0..3 {
        phone.sync()?;
    }
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(3000));
    assert_eq!(phone.history_ins()?, 0);
    Ok(())
}

#[test]
fn a_part_of_a_deleted_chat_is_dropped() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, p_chat) = held(&fixture, 300)?;
    phone.delete_here(p_chat)?;
    alice.sync()?;
    for _ in 0..3 {
        phone.sync()?;
    }
    assert!(phone.snapshot()?.chats.is_empty());
    assert_eq!(phone.history_ins()?, 0);
    Ok(())
}

#[test]
fn an_expired_transfer_shows_the_failed_line() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, p_chat) = held(&fixture, 300)?;
    alice.sync()?;
    advance_server_clock(8 * 24 * 60 * 60);
    Client::set_parts_per_pass(1000);
    phone.sync()?;
    let _ = phone.sync();
    assert_eq!(first_line(&phone, &p_chat)?.as_deref(), Some(FAILED));
    assert_eq!(
        phone.snapshot()?.history.unwrap().phase,
        im_core::client::HistoryPhase::Failed
    );
    Ok(())
}

#[test]
fn get_older_messages_after_a_failure_moves_them() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 300)?;
    Client::set_parts_per_pass(0);
    alice.sync()?;
    phone.sync()?;
    advance_server_clock(8 * 24 * 60 * 60);
    Client::set_parts_per_pass(1000);
    let _ = phone.sync();
    assert_eq!(first_line(&phone, &p_chat)?.as_deref(), Some(FAILED));
    phone.ask_history()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(300));
    assert_ne!(first_line(&phone, &p_chat)?.as_deref(), Some(FAILED));
    Ok(())
}

#[test]
fn a_device_of_before_gets_the_history_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, _) = moved(&fixture, 10)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(alice.history_outs()?, 0);
    alice.forget_history_done()?;
    Client::set_parts_per_pass(0);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 1);
    Client::set_parts_per_pass(1000);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    for _ in 0..3 {
        alice.sync()?;
        assert_eq!(alice.history_outs()?, 0);
    }
    Ok(())
}

#[test]
fn the_server_sees_no_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 0)?;
    let a_chat = only_chat(&alice)?;
    alice.push_history(&a_chat, 5, 40)?;
    alice.forget_history_done()?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(chat_texts(&phone, &p_chat)?.len(), 5);
    let needle = b"xxxxxxxxxxxxxxxxxxxxxxxx";
    let appends = fixture.shared.appends.lock().unwrap();
    let mut records = 0;
    for operation in appends.iter() {
        if let im_wire::Operation::Append { record, .. } = operation {
            records += 1;
            let bytes = record.data();
            assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        }
    }
    assert!(records > 0);
    Ok(())
}

#[test]
fn a_second_transfer_after_a_partial_one_keeps_the_order() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 3000)?;
    alice.sync()?;
    Client::set_parts_per_pass(1);
    phone.sync()?;
    assert!(!chat_texts(&phone, &p_chat)?.is_empty());
    advance_server_clock(8 * 24 * 60 * 60);
    Client::set_parts_per_pass(1000);
    let _ = phone.sync();
    assert_eq!(first_line(&phone, &p_chat)?.as_deref(), Some(FAILED));
    phone.ask_history()?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(3000));
    Ok(())
}

#[test]
fn a_device_that_missed_the_history_asks_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = held(&fixture, 300)?;
    alice.sync()?;
    // an old build drops the `history` event and later updates
    phone.forget_history_in()?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(300));
    Ok(())
}

// A move of history goes by parts, one share each pass; no watched log
// has news for the next share, so both devices are polled meanwhile.
#[test]
fn a_moving_history_keeps_both_devices_polled() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, _bob, _, _) = moved(&fixture, 3000)?;
    phone.ask_history()?;
    Client::set_parts_per_pass(2);
    alice.sync()?;
    assert_eq!(alice.history_outs()?, 1);
    assert!(alice.watch_plan()?.polled, "the upload waits");
    phone.sync()?;
    let waiting = phone.history_ins()? == 1;
    Client::set_parts_per_pass(32);
    assert!(waiting);
    assert!(phone.watch_plan()?.polled, "the download waits");
    Ok(())
}

#[test]
fn history_progress_distinguishes_waiting_and_completion() -> Result<()> {
    use im_core::client::HistoryPhase;
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            Client::set_parts_per_pass(32);
        }
    }
    let _reset = Reset;
    Client::set_parts_per_pass(0);
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, p_chat) = moved(&fixture, 30)?;
    let pending = phone.snapshot()?.history.expect("pending history");
    assert_eq!(pending.phase, HistoryPhase::Receiving { parts: 0 });
    phone.forget_history_in()?;
    assert_eq!(
        phone.snapshot()?.history.unwrap().phase,
        HistoryPhase::WaitingSource
    );
    assert_eq!(pending.gateway, phone.snapshot()?.gateways[0].id);
    Client::set_parts_per_pass(1000);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(chat_texts(&phone, &p_chat)?, numbered(30));
    let done = phone.snapshot()?.history.expect("confirmed completion");
    assert_eq!(done.phase, HistoryPhase::Complete);
    assert!(!done.failed);
    drop(phone);
    assert!(fixture.reopen("a2")?.snapshot()?.history.is_none());
    Ok(())
}

#[test]
fn queued_history_stays_visible_when_log_creation_is_unavailable(
) -> Result<()> {
    use im_core::client::HistoryPhase;
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob, _, _) = moved(&fixture, 30)?;
    phone.ask_history()?;
    assert_eq!(
        phone.snapshot()?.history.unwrap().phase,
        HistoryPhase::WaitingSource
    );
    fixture.shared.fault(common::Fault::CreateLogUnavailable);
    let _ = alice.sync();
    assert_eq!(alice.history_outs()?, 0);
    assert_eq!(
        alice.snapshot()?.history.unwrap().phase,
        HistoryPhase::Queued
    );
    fixture.shared.fault(common::Fault::None);
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(
        phone.snapshot()?.history.unwrap().phase,
        HistoryPhase::Complete
    );
    Ok(())
}
