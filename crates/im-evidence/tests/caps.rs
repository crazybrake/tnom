mod common;

use anyhow::Result;
use common::{Fixture, Lie};
use im_core::client::{Client, InviteOptions};
use im_core::group::InviteKind;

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
    carol.sync()?;
    assert!(!carol.caps_state(&carol_group)?.0);
    carol.sync()?;
    assert!(carol.caps_state(&carol_group)?.0);
    Ok(())
}
