//! The cost of a sync pass with no new records. A pass runs each second,
//! so it must not decode or write the whole client state for each chat.
mod common;
use anyhow::Result;
use common::{named, pump, Fixture};
use std::time::Instant;

fn chats(count: usize) -> Result<(Fixture, im_core::client::Client)> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    for i in 0..count {
        let code = alice.create_contact(&named(&format!("c{i}")))?;
        bob.join(&code)?;
        pump(&mut alice, &mut bob)?;
    }
    for chat in alice.snapshot()?.chats.clone() {
        for n in 0..20 {
            alice.send(chat.id.clone(), &format!("m{n}"))?;
        }
    }
    pump(&mut alice, &mut bob)?;
    alice.sync()?;
    alice.sync()?;
    Ok((fixture, alice))
}

#[test]
fn a_quiet_pass_decodes_and_writes_no_state() -> Result<()> {
    let (_fixture, mut alice) = chats(3)?;
    let before = alice.state_io();
    alice.sync()?;
    let after = alice.state_io();
    assert_eq!(after.decodes - before.decodes, 0, "decodes");
    assert_eq!(after.writes - before.writes, 0, "writes");
    // each save serializes the whole state: a quiet pass makes none
    assert_eq!(after.saves - before.saves, 0, "saves");
    Ok(())
}

/// The same with a recovery key: the look for a new copy of the roots
/// makes no copy when no chat changed.
#[test]
fn a_quiet_pass_with_a_recovery_key_writes_nothing() -> Result<()> {
    let (_fixture, mut alice) = chats(3)?;
    let key = im_core::backup::RecoveryKey::from_bytes([7; 32]);
    alice.set_recovery_key(&key)?;
    alice.sync()?;
    let io = |alice: &im_core::client::Client| {
        let (state, backup) = (alice.state_io(), alice.backup_io());
        (state.saves, backup.saves, backup.decodes)
    };
    let before = io(&alice);
    alice.sync()?;
    assert_eq!(io(&alice), before);
    Ok(())
}

#[test]
fn a_pass_sends_the_fetches_of_its_chats_together() -> Result<()> {
    let (fixture, mut alice) = chats(3)?;
    let batches = *fixture.shared.batches.lock().unwrap();
    let fetches = fixture.shared.count("fetch");
    alice.sync()?;
    assert_eq!(*fixture.shared.batches.lock().unwrap() - batches, 1);
    // each chat fetches its log once: the batch adds no fetch
    assert_eq!(fixture.shared.count("fetch") - fetches, 3);
    Ok(())
}

#[test]
fn a_quiet_pass_fetches_a_group_once() -> Result<()> {
    use im_core::client::InviteOptions;
    use im_core::group::InviteKind;
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let once = InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    };
    let code = alice.create_invite(group, once)?;
    bob.join(&code)?;
    for _ in 0..3 {
        alice.sync()?;
        bob.sync()?;
    }
    let fetches = fixture.shared.count("fetch");
    alice.sync()?;
    assert_eq!(fixture.shared.count("fetch") - fetches, 1);
    Ok(())
}

/// A measurement, not a check: `cargo test --release -p im-evidence
/// --test sync_cost -- --ignored --nocapture` prints the time of a pass
/// with 17 chats of 20 messages and a server in the process (no network).
#[test]
#[ignore]
fn the_time_of_a_quiet_pass() -> Result<()> {
    let (_fixture, mut alice) = chats(17)?;
    let started = Instant::now();
    for _ in 0..20 {
        alice.sync()?;
    }
    let pass = started.elapsed().as_millis() / 20;
    eprintln!("a quiet pass with 17 chats: {pass} ms");
    Ok(())
}

#[test]
fn a_new_message_writes_one_chunk() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, b_chat) = fixture.pair()?;
    alice.push_history(&chat, 600, 0)?;
    let writes = |alice: &im_core::client::Client| -> Vec<usize> {
        (0..4).map(|n| alice.history_io(&chat, n).writes).collect()
    };
    let before = writes(&alice);
    bob.send(b_chat, "new")?;
    pump(&mut alice, &mut bob)?;
    let after = writes(&alice);
    let written: Vec<_> =
        after.iter().zip(&before).map(|(a, b)| a - b).collect();
    assert_eq!(written, vec![0, 0, 1, 0]);
    Ok(())
}
