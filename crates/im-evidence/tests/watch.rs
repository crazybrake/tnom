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
