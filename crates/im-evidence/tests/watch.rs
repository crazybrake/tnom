//! Watch through the in-process fixture, and the clients that wait for
//! notices instead of a sync pass each second.
mod common;
use anyhow::Result;
use common::Fixture;
use im_core::client::ConnectionInfo;
use im_wire::{Blob, Fixed, Hash, Operation, Reply, Token, WatchLog};
use sha2::{Digest, Sha256};
use std::thread;
use std::time::{Duration, Instant};

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

#[test]
fn a_fixture_watch_wakes_on_an_append() -> Result<()> {
    let fixture = Fixture::new()?;
    let info: ConnectionInfo = fixture.connection();
    let mut writer = fixture.connector().connect(&info)?;
    let (read, write) = (Fixed([2; 32]), Fixed([3; 32]));
    let Reply::Log { log } = writer.request(Operation::CreateLog {
        enrollment: Some(fixture.enrollment.clone()),
        token: None,
        read_hash: hash(&read),
        write_hash: hash(&write),
        manage_hash: hash(&Fixed([4; 32])),
        kind: None,
    })?
    else {
        panic!()
    };
    let mut watcher = fixture.connector().connect(&info)?;
    let watched = vec![WatchLog { log: log.clone(), read, after: 0 }];
    let started = Instant::now();
    let waiting = thread::spawn(move || {
        watcher.request(Operation::Watch { logs: watched, wait: 10 })
    });
    thread::sleep(Duration::from_millis(300));
    writer.request(Operation::Append {
        log: log.clone(),
        write,
        record: Blob::new(vec![1; 8])?,
        record_hash: None,
    })?;
    let Reply::Changed { logs } = waiting.join().unwrap()? else {
        panic!()
    };
    assert_eq!(logs, vec![log]);
    assert!(started.elapsed() < Duration::from_secs(5));
    Ok(())
}

// A new device waits for the welcome in a box of the first device: no
// log of its own has news for it, so its server is polled.
#[test]
fn a_new_device_that_waits_for_its_welcome_is_polled() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(common::PASSWORD)?;
    let vault = im_core::vault::Vault::create(
        &fixture.root.path().join("d2"),
        common::PASSWORD,
    )?;
    let (mut phone, _) = im_core::client::Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    let plan = phone.watch_plan()?;
    assert!(plan.polled, "the new device waits with no pass: {plan:?}");
    Ok(())
}

// While a device links, both devices are polled; when the link and its
// transfers end, neither one is, so no device polls for ever.
#[test]
fn a_finished_link_leaves_no_device_polled() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, _) = fixture.pair()?;
    let code = alice.link_device(common::PASSWORD)?;
    let vault = im_core::vault::Vault::create(
        &fixture.root.path().join("a2"),
        common::PASSWORD,
    )?;
    let (mut phone, _) = im_core::client::Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    alice.sync()?;
    alice.confirm_link(true)?;
    assert!(phone.watch_plan()?.polled, "the phone waits for its welcome");
    phone.sync()?;
    alice.sync()?;
    // the chats move one by one, with a pause after each add
    assert!(alice.watch_plan()?.polled, "alice moves the chats");
    for _ in 0..12 {
        alice.sync()?;
        phone.sync()?;
        bob.sync()?;
    }
    assert!(!alice.watch_plan()?.polled, "alice polls after the link");
    assert!(!phone.watch_plan()?.polled, "the phone polls after the link");
    assert_eq!(
        phone.snapshot()?.chats.len(),
        alice.snapshot()?.chats.len()
    );
    Ok(())
}
