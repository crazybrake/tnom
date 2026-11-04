mod common;

use anyhow::Result;
use common::Fixture;
use im_core::client::{
    ChatView, Client, GroupProblem, InviteOptions, JoinProblem, Setup,
};
use im_core::group::{GroupKind, InviteKind, Role};

fn once() -> InviteOptions {
    InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    }
}

fn link(uses: u32, approval: bool) -> InviteOptions {
    InviteOptions { kind: InviteKind::Link, uses, days: 7, approval }
}

fn sync_all(clients: &mut [&mut Client]) -> Result<()> {
    for _ in 0..4 {
        for client in clients.iter_mut() {
            client.sync()?;
        }
    }
    Ok(())
}

fn view(client: &Client, id: &str) -> ChatView {
    client
        .snapshot()
        .unwrap()
        .chats
        .into_iter()
        .find(|chat| chat.id == id)
        .expect("chat")
}

fn incoming(client: &Client, id: &str) -> Vec<String> {
    view(client, id)
        .messages
        .into_iter()
        .filter(|message| !message.outgoing)
        .map(|message| message.text)
        .collect()
}

fn join_problem(error: anyhow::Error) -> Option<JoinProblem> {
    error.downcast_ref::<JoinProblem>().copied()
}

#[test]
fn create_a_group_and_join_by_a_one_time_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;

    let seen = view(&bob, &bob_group);
    assert_eq!(seen.kind, GroupKind::Group);
    assert_eq!(seen.label, "Team");
    assert_eq!(seen.setup, Setup::Ready);
    assert_eq!(seen.members.len(), 2);
    assert_eq!(view(&alice, &group).members.len(), 2);

    alice.send(group.clone(), "hello")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&bob, &bob_group), ["hello"]);
    bob.send(bob_group, "hi")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &group), ["hi"]);

    let again = carol.join(&code).unwrap_err();
    assert_eq!(join_problem(again), Some(JoinProblem::Expired));
    Ok(())
}

#[test]
fn a_link_adds_several_people_until_used_up() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let mut dave = fixture.client("d")?;
    let mut erin = fixture.client("e")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(2, false))?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    dave.join(&code)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).members.len(), 3);
    assert_eq!(view(&alice, &group).invites, 0);
    let late = erin.join(&code).unwrap_err();
    assert_eq!(join_problem(late), Some(JoinProblem::Expired));
    assert_eq!(
        JoinProblem::Expired.description(),
        "This invitation is used up or expired"
    );
    Ok(())
}

#[test]
fn a_revoked_link_adds_nobody() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(5, false))?;
    sync_all(&mut [&mut alice])?;
    assert_eq!(view(&alice, &group).invites, 1);
    alice.revoke_invite(group.clone(), 1)?;
    sync_all(&mut [&mut alice])?;
    assert_eq!(view(&alice, &group).invites, 0);
    let refused = carol.join(&code).unwrap_err();
    assert_eq!(join_problem(refused), Some(JoinProblem::Expired));
    assert_eq!(view(&alice, &group).members.len(), 1);
    Ok(())
}

#[test]
fn an_approval_link_waits_for_a_manager() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let mut dave = fixture.client("d")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(5, true))?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&alice, &group).requests, 1);
    assert_eq!(view(&carol, &carol_group).setup, Setup::Pending);
    assert_eq!(view(&alice, &group).members.len(), 1);

    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    assert_eq!(view(&alice, &group).requests, 0);
    assert_eq!(view(&alice, &group).members.len(), 2);

    let dave_group = dave.join(&code)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).requests, 1);
    alice.reject(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).requests, 0);
    assert_eq!(view(&dave, &dave_group).setup, Setup::Pending);
    assert_eq!(view(&alice, &group).members.len(), 2);
    Ok(())
}

#[test]
fn a_member_cannot_invite_while_members_invite_is_off() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let own = view(&bob, &bob_group)
        .members
        .into_iter()
        .find(|member| member.own)
        .expect("own member");
    assert_eq!(own.role, Role::Member);
    let error = bob.create_invite(bob_group, once()).unwrap_err();
    assert_eq!(
        error.downcast_ref::<GroupProblem>(),
        Some(&GroupProblem::NotAllowed)
    );
    assert_eq!(
        GroupProblem::NotAllowed.description(),
        "You do not have this right"
    );
    Ok(())
}

#[test]
fn a_new_member_can_send_only_after_its_access_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    alice.sync()?;
    bob.sync()?;
    assert_eq!(view(&bob, &bob_group).setup, Setup::Ready);
    assert!(bob.send(bob_group.clone(), "too early").is_err());
    bob.sync()?;
    bob.send(bob_group, "now")?;
    bob.sync()?;
    alice.sync()?;
    assert_eq!(incoming(&alice, &group), ["now"]);
    Ok(())
}
