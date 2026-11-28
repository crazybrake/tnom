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
