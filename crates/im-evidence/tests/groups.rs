mod common;

use anyhow::Result;
use common::{advance_server_clock, named, Fault, Fixture, Lie};
use im_core::client::{
    ChatView, Client, GroupProblem, InviteOptions, JoinProblem, Setup,
};
use im_core::client::{Delivery, Problem};
use im_core::group::{GroupKind, InviteKind, MemberId, Rights, Role};
use im_core::identity::SYMBOLS;
use im_wire::Blob;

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
        .filter(|message| !message.outgoing && message.event.is_none())
        .map(|message| message.text)
        .collect()
}

/// The texts of the feed, with no system lines.
fn texts(client: &Client, id: &str) -> Vec<im_core::client::MessageView> {
    view(client, id)
        .messages
        .into_iter()
        .filter(|message| message.event.is_none())
        .collect()
}

/// The system lines of the feed, in order.
fn events(client: &Client, id: &str) -> Vec<String> {
    view(client, id)
        .messages
        .into_iter()
        .filter_map(|message| message.event)
        .collect()
}

fn join_problem(error: anyhow::Error) -> Option<JoinProblem> {
    error.downcast_ref::<JoinProblem>().copied()
}

#[test]
fn chat_circle_colors_differ_and_survive_reopen() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let first = alice.create_group("First")?;
    let second = alice.create_group("Second")?;
    alice.create_contact(&im_core::client::NewDirect {
        name: "Private".into(),
        note: None,
    })?;
    let direct = alice
        .snapshot()?
        .chats
        .into_iter()
        .find(|chat| chat.kind == GroupKind::Direct)
        .unwrap()
        .id;
    let appearance = alice.appearance_for_chats()?;
    let direct_color = appearance.chat_circle(&direct).unwrap();
    let first_color = appearance.chat_circle(&first).unwrap();
    let second_color = appearance.chat_circle(&second).unwrap();
    assert_ne!(first_color, second_color);
    assert!(![first_color, second_color].contains(&direct_color));

    drop(alice);
    let mut alice = fixture.reopen("a")?;
    let third = alice.create_group("Third")?;
    let appearance = alice.appearance()?;
    assert_eq!(appearance.chat_circle(&first), Some(first_color));
    assert_eq!(appearance.chat_circle(&second), Some(second_color));
    let third_color = appearance.chat_circle(&third).unwrap();
    assert_eq!(appearance.chat_circle(&direct), Some(direct_color));
    assert!(
        ![first_color, second_color, direct_color].contains(&third_color)
    );
    Ok(())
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
fn a_group_joiner_makes_no_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let logs = fixture.shared.count("create_log");
    let id = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &id).setup, Setup::Ready);
    assert_eq!(fixture.shared.count("create_log"), logs);
    assert_eq!(fixture.shared.count("answer"), 1);
    Ok(())
}

#[test]
fn a_one_time_code_joiner_reads_its_welcome_after_the_close() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let id = bob.join(&code)?;
    // The creator adds bob and closes the box before bob reads.
    sync_all(&mut [&mut alice])?;
    sync_all(&mut [&mut alice])?;
    let late = carol.join(&code).unwrap_err();
    assert_eq!(join_problem(late), Some(JoinProblem::Expired));
    assert_eq!(view(&bob, &id).setup, Setup::Pending);
    sync_all(&mut [&mut bob])?;
    assert_eq!(view(&bob, &id).setup, Setup::Ready);
    assert_eq!(view(&bob, &id).members.len(), 2);
    Ok(())
}

#[test]
fn an_old_contact_code_says_older_version() -> Result<()> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    for text in [
        alice.create_contact(&named("Chat"))?,
        alice.create_invite(group, once())?,
    ] {
        // The body of today with the magic of the plain form before
        // the envelope (IMINV005 direct, IMINV006 group), and with an
        // older magic in the envelope.
        let mut bytes = im_wire::envelope::open(&text).unwrap().to_vec();
        let old = if bytes[7] == b'8' { b"IMINV005" } else { b"IMINV006" };
        bytes[..8].copy_from_slice(old);
        let plain = format!("tnom:{}", URL_SAFE_NO_PAD.encode(&bytes));
        let sealed = im_wire::envelope::seal(&bytes)?.to_string();
        for code in [plain, sealed] {
            let error = bob.join(&code).unwrap_err();
            assert_eq!(
                join_problem(error),
                Some(JoinProblem::Unsupported)
            );
        }
    }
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
    let code = alice.create_invite(group.clone(), link(2, true))?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    dave.join(&code)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).members.len(), 3);
    assert_eq!(view(&alice, &group).invites.len(), 0);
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
    let code = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice])?;
    assert_eq!(view(&alice, &group).invites.len(), 1);
    alice.revoke_invite(group.clone(), 1)?;
    sync_all(&mut [&mut alice])?;
    assert_eq!(view(&alice, &group).invites.len(), 0);
    let refused = carol.join(&code).unwrap_err();
    assert_eq!(join_problem(refused), Some(JoinProblem::Expired));
    assert_eq!(view(&alice, &group).members.len(), 1);
    Ok(())
}

#[test]
fn the_first_text_after_approval_waits_for_access() -> Result<()> {
    first_text_waits_for_access(link(5, true), false)
}

#[test]
fn the_first_text_after_a_one_time_join_waits_for_access() -> Result<()> {
    first_text_waits_for_access(once(), false)
}

#[test]
fn a_text_waiting_for_group_access_survives_reopen() -> Result<()> {
    first_text_waits_for_access(link(5, true), true)
}

fn first_text_waits_for_access(
    options: InviteOptions,
    reopen: bool,
) -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let group = alice.create_group("First text")?;
    let joined =
        bob.join(&alice.create_invite(group.clone(), options)?)?;
    if options.approval {
        sync_all(&mut [&mut alice, &mut bob])?;
        assert_eq!(view(&bob, &joined).setup, Setup::Pending);
        alice.approve(group.clone(), 1)?;
    }
    for _ in 0..8 {
        bob.sync()?;
        if view(&bob, &joined).setup == Setup::Ready {
            break;
        }
        alice.sync()?;
    }
    assert_eq!(view(&bob, &joined).setup, Setup::Ready);
    let message = bob.send(joined.clone(), "first text")?;
    let other = bob.create_group("Other chat")?;
    bob.send(other.clone(), "other text")?;
    bob.push()?;
    let sent = texts(&bob, &joined);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].delivery, Delivery::Queued);
    assert_eq!(texts(&bob, &other)[0].delivery, Delivery::ServerAccepted);
    assert_eq!(fixture.unauthorized_appends(), 0);
    if reopen {
        drop(bob);
        bob = fixture.reopen("b")?;
        assert_eq!(texts(&bob, &joined)[0].id, message);
        assert_eq!(texts(&bob, &joined)[0].delivery, Delivery::Queued);
    }
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &group), ["first text"]);
    assert_eq!(texts(&bob, &joined)[0].delivery, Delivery::ServerAccepted);
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &group), ["first text"]);
    assert_eq!(fixture.unauthorized_appends(), 0);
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
    assert_eq!(view(&alice, &group).requests.len(), 1);
    assert_eq!(view(&carol, &carol_group).setup, Setup::Pending);
    assert_eq!(view(&alice, &group).members.len(), 1);

    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    assert_eq!(view(&alice, &group).requests.len(), 0);
    assert_eq!(view(&alice, &group).members.len(), 2);

    let dave_group = dave.join(&code)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).requests.len(), 1);
    alice.reject(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut dave])?;
    assert_eq!(view(&alice, &group).requests.len(), 0);
    assert_eq!(view(&dave, &dave_group).setup, Setup::Expired);
    assert_eq!(
        view(&dave, &dave_group).problem,
        Some(Problem::RequestRefused)
    );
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
fn a_new_member_appends_only_after_its_access_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let bob_group = bob.join(&code)?;
    alice.sync()?;
    bob.sync()?;
    assert_eq!(view(&bob, &bob_group).setup, Setup::Ready);
    bob.send(bob_group.clone(), "waiting")?;
    bob.push()?;
    assert_eq!(texts(&bob, &bob_group)[0].delivery, Delivery::Queued);
    assert_eq!(fixture.unauthorized_appends(), 0);
    bob.sync()?;
    bob.send(bob_group, "now")?;
    bob.sync()?;
    alice.sync()?;
    assert_eq!(incoming(&alice, &group), ["waiting", "now"]);
    Ok(())
}

fn member_id(client: &Client, id: &str, own: bool) -> Vec<MemberId> {
    view(client, id)
        .members
        .into_iter()
        .filter(|member| member.own == own)
        .map(|member| member.id)
        .collect()
}

fn own_id(client: &Client, id: &str) -> MemberId {
    member_id(client, id, true).remove(0)
}

fn role_of(client: &Client, id: &str, member: &MemberId) -> Option<Role> {
    view(client, id)
        .members
        .into_iter()
        .find(|m| m.id == *member)
        .map(|m| m.role)
}

/// A group of alice (owner) and the given clients, each joined by a
/// one-time code. The result holds the chat ID of each client.
fn group_of(clients: &mut [&mut Client]) -> Result<Vec<String>> {
    let group = clients[0].create_group("Team")?;
    let mut ids = vec![group.clone()];
    for index in 1..clients.len() {
        let code = clients[0].create_invite(group.clone(), once())?;
        let joined = clients[index].join(&code)?;
        ids.push(joined);
        sync_all(clients)?;
    }
    sync_all(clients)?;
    Ok(ids)
}

fn problem(error: &anyhow::Error) -> Option<GroupProblem> {
    error.downcast_ref::<GroupProblem>().copied()
}

#[test]
fn owner_gives_admin_and_admin_invites() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(role_of(&bob, &ids[1], &bob_id), Some(Role::Admin));
    let code = bob.create_invite(ids[1].clone(), once())?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    assert_eq!(view(&alice, &ids[0]).members.len(), 3);
    Ok(())
}

#[test]
fn a_new_admin_gets_the_manage_token() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    let code = alice.create_invite(ids[0].clone(), link(5, true))?;
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin).unwrap_err();
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut bob, &mut carol])?;
    assert_eq!(view(&bob, &ids[1]).requests.len(), 1);
    bob.approve(ids[1].clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    Ok(())
}

#[test]
fn two_managers_approve_the_same_request_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), link(5, true))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.approve(ids[0].clone(), 1)?;
    bob.approve(ids[1].clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    for (client, id) in [(&alice, &ids[0]), (&bob, &ids[1])] {
        assert_eq!(view(client, id).members.len(), 3);
        assert_eq!(view(client, id).requests.len(), 0);
    }
    bob.create_invite(ids[1].clone(), once())?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.create_invite(ids[0].clone(), once())?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).invites.len(), 3);
    Ok(())
}

#[test]
fn a_member_can_invite_when_members_invite_is_on() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.set_members_invite(ids[0].clone(), true)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = bob.create_invite(ids[1].clone(), once())?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &ids[0]).members.len(), 3);
    Ok(())
}

#[test]
fn a_member_without_grant_cannot_change_roles() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let carol_id = own_id(&carol, &ids[2]);
    let error =
        bob.set_role(ids[1].clone(), &carol_id, Role::Admin).unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    alice.set_role(ids[0].clone(), &carol_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(role_of(&bob, &ids[1], &carol_id), Some(Role::Admin));
    Ok(())
}

#[test]
fn owner_transfer_keeps_one_owner() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let alice_id = own_id(&alice, &ids[0]);
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Owner)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    for (client, id) in [(&alice, &ids[0]), (&bob, &ids[1])] {
        assert_eq!(role_of(client, id, &bob_id), Some(Role::Owner));
        assert_eq!(role_of(client, id, &alice_id), Some(Role::Admin));
    }
    Ok(())
}

#[test]
fn an_admin_can_leave_while_the_owner_stays() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let alice_id = own_id(&alice, &ids[0]);
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Owner)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(role_of(&alice, &ids[0], &alice_id), Some(Role::Admin));

    alice.leave(ids[0].clone())?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert!(alice.send(ids[0].clone(), "after leaving").is_err());
    sync_all(&mut [&mut bob])?;
    assert_eq!(role_of(&bob, &ids[1], &alice_id), None);
    assert_eq!(role_of(&bob, &ids[1], &bob_id), Some(Role::Owner));
    Ok(())
}

#[test]
fn owner_cannot_leave_while_others_stay() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let error = alice.leave(ids[0].clone()).unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::OwnerMustStay));
    assert_eq!(
        GroupProblem::OwnerMustStay.description(),
        "Give the owner role to another member first"
    );
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    Ok(())
}

#[test]
fn the_last_member_can_leave() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let group = alice.create_group("Team")?;
    alice.leave(group)?;
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_leaving_member_is_committed_out() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let carol_id = own_id(&carol, &ids[2]);
    carol.leave(ids[2].clone())?;
    assert!(carol.snapshot()?.chats.is_empty());
    assert!(carol.send(ids[2].clone(), "after leaving").is_err());
    sync_all(&mut [&mut alice, &mut bob])?;
    for (client, id) in [(&alice, &ids[0]), (&bob, &ids[1])] {
        assert_eq!(view(client, id).members.len(), 2);
        assert_eq!(role_of(client, id, &carol_id), None);
    }
    bob.send(ids[1].clone(), "still here")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &ids[0]), ["still here"]);
    Ok(())
}

#[test]
fn a_removed_member_can_leave_while_the_server_is_down() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let member = own_id(&bob, &ids[1]);
    alice.remove_member(ids[0].clone(), &member)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &ids[1]).setup, Setup::Expired);
    fixture.fault(Fault::Down);
    bob.leave(ids[1].clone())?;
    assert!(bob.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_removed_member_is_locked_out() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.remove_member(ids[0].clone(), &bob_id)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    bob.send(ids[1].clone(), "from outside")?;
    bob.sync()?;
    let seen = view(&bob, &ids[1]);
    assert_eq!(seen.setup, Setup::Expired);
    alice.send(ids[0].clone(), "after removal")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&carol, &ids[2]), ["after removal"]);
    assert!(incoming(&bob, &ids[1]).is_empty());
    assert!(!incoming(&alice, &ids[0]).contains(&"from outside".into()));
    carol.send(ids[2].clone(), "carol goes on")?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(incoming(&alice, &ids[0]), ["carol goes on"]);
    assert_eq!(fixture.unauthorized_appends(), 1);
    Ok(())
}

#[test]
fn a_reader_has_no_write_token() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    bob.send(ids[1].clone(), "queued before")?;
    alice.set_role(ids[0].clone(), &bob_id, Role::Reader)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    bob.sync()?;
    assert_eq!(fixture.unauthorized_appends(), 1);
    let error = bob.send(ids[1].clone(), "reader text").unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    carol.send(ids[2].clone(), "carol can send")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&bob, &ids[1]), ["carol can send"]);
    assert_eq!(incoming(&alice, &ids[0]), ["carol can send"]);
    Ok(())
}

#[test]
fn a_reader_text_is_not_shown() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    // An admin without send still holds the write token for commits.
    alice.set_admin_rights(
        ids[0].clone(),
        Rights(Rights::INVITE | Rights::REMOVE | Rights::EDIT),
    )?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let error = bob.send(ids[1].clone(), "no right").unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    bob.send_unchecked(ids[1].clone(), "forged")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(incoming(&alice, &ids[0]).is_empty());
    Ok(())
}

#[test]
fn group_texts_get_no_receipts() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "hello")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let before = fixture.shared.appends.lock().unwrap().len();
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), before);
    let own = texts(&alice, &ids[0]).remove(0);
    assert_eq!(own.delivery, Delivery::ServerAccepted);
    assert_eq!(own.sender, None);
    assert_eq!(own.sender_id, None);
    Ok(())
}

fn names(client: &Client, id: &str) -> Vec<String> {
    view(client, id).members.into_iter().map(|m| m.name).collect()
}

#[test]
fn local_names_are_unique_and_stable_across_reopen() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let first = names(&alice, &ids[0]);
    assert_eq!(first.len(), 3);
    let mut unique = first.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 3);
    for name in &first {
        let words: Vec<_> = name.split('-').collect();
        assert_eq!(words.len(), 2, "{name}");
        for word in words {
            assert!(SYMBOLS.iter().any(|(_, w)| *w == word), "{name}");
        }
    }
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert_eq!(names(&alice, &ids[0]), first);

    bob.send(ids[1].clone(), "named")?;
    sync_all(&mut [&mut bob, &mut carol])?;
    let message = texts(&carol, &ids[2]).remove(0);
    let bob_id = own_id(&bob, &ids[1]);
    let bob_name = view(&carol, &ids[2])
        .members
        .into_iter()
        .find(|m| m.id == bob_id)
        .map(|m| m.name);
    assert_eq!(message.sender, bob_name);
    assert_eq!(message.sender_id, Some(bob_id));
    Ok(())
}

#[test]
fn local_names_differ_between_clients() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_ne!(names(&alice, &ids[0]), names(&bob, &ids[1]));
    Ok(())
}

#[test]
fn members_view_lists_roles_and_own_entry() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let seen = view(&bob, &ids[1]);
    assert_eq!(seen.title, "Team");
    assert_eq!(seen.role, Some(Role::Member));
    assert_eq!(view(&alice, &ids[0]).role, Some(Role::Owner));
    let own: Vec<_> = seen.members.iter().filter(|m| m.own).collect();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].role, Role::Member);
    let owner = seen.members.iter().find(|m| !m.own).expect("owner");
    assert_eq!(owner.role, Role::Owner);
    assert!(!owner.verified);
    assert_eq!(owner.code.len(), 79);
    bob.verify_member(ids[1].clone(), &owner.id, &owner.code)?;
    let owner_id = owner.id.clone();
    let after = view(&bob, &ids[1]);
    let owner = after.members.iter().find(|m| m.id == owner_id).unwrap();
    assert!(owner.verified);
    assert!(bob.verify_member(ids[1].clone(), &owner_id, "0000").is_err());
    Ok(())
}

#[test]
fn a_manager_with_an_old_manage_token_recovers() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol, mut dave) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
        fixture.client("d").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol, &mut dave])
        .unwrap();
    let bob_id = own_id(&bob, &ids[1]);
    let carol_id = own_id(&carol, &ids[2]);
    let dave_id = own_id(&dave, &ids[3]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin).unwrap();
    sync_all(&mut [&mut alice, &mut bob]).unwrap();
    // alice rotates; bob has not read it and still has the old token.
    alice.remove_member(ids[0].clone(), &carol_id).unwrap();
    alice.sync().unwrap();
    let _ = bob.remove_member(ids[1].clone(), &dave_id);
    sync_all(&mut [&mut alice, &mut bob, &mut dave]).unwrap();
    assert_eq!(view(&bob, &ids[1]).members.len(), 3);
    bob.remove_member(ids[1].clone(), &dave_id).unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut dave]).unwrap();
    assert_eq!(role_of(&alice, &ids[0], &dave_id), None);
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
}

#[test]
fn a_lost_rotation_reply_still_removes_the_member() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    let bob_id = own_id(&bob, &ids[1]);
    fixture.fault(Fault::LoseRotateReply);
    assert!(alice.remove_member(ids[0].clone(), &bob_id).is_err());
    fixture.fault(Fault::None);
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    assert_eq!(view(&carol, &ids[2]).members.len(), 2);
    bob.send(ids[1].clone(), "still inside?").unwrap();
    bob.sync().unwrap();
    carol.send(ids[2].clone(), "carol goes on").unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    assert_eq!(incoming(&alice, &ids[0]), ["carol goes on"]);
    assert!(fixture.unauthorized_appends() >= 1);
}

#[test]
fn a_busy_server_keeps_a_group_rotation() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    let bob_id = own_id(&bob, &ids[1]);
    // both requests of one attempt fail with a busy service
    alice.refuse_next_rotate(im_wire::Code::Unavailable, 2);
    let _ = alice.remove_member(ids[0].clone(), &bob_id);
    let _ = alice.sync();
    assert_ne!(view(&alice, &ids[0]).problem, Some(Problem::Changed));
    alice.sync().unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    assert_eq!(view(&carol, &ids[2]).members.len(), 2);
    bob.send(ids[1].clone(), "still inside?").unwrap();
    bob.sync().unwrap();
    assert!(fixture.unauthorized_appends() >= 1);
}

#[test]
fn a_lost_removal_race_gives_no_token_to_the_removed() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol, mut dave) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
        fixture.client("d").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol, &mut dave])
        .unwrap();
    let bob_id = own_id(&bob, &ids[1]);
    let dave_id = own_id(&dave, &ids[3]);
    alice.set_role(ids[0].clone(), &dave_id, Role::Admin).unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut carol, &mut dave]).unwrap();
    // dave commits first; alice rotates and commits on the old epoch.
    dave.create_invite(ids[3].clone(), once()).unwrap();
    dave.sync().unwrap();
    alice.remove_member(ids[0].clone(), &bob_id).unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut carol, &mut dave]).unwrap();
    assert_eq!(view(&alice, &ids[0]).members.len(), 4);
    bob.send(ids[1].clone(), "still writing").unwrap();
    sync_all(&mut [&mut bob, &mut carol]).unwrap();
    assert!(incoming(&carol, &ids[2]).is_empty());
    alice.remove_member(ids[0].clone(), &bob_id).unwrap();
    sync_all(&mut [&mut alice, &mut carol, &mut dave]).unwrap();
    assert_eq!(view(&carol, &ids[2]).members.len(), 3);
}

#[test]
fn a_queued_access_record_carries_the_current_token() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol, mut dave) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
        fixture.client("d").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut carol, &mut dave]).unwrap();
    let carol_id = own_id(&carol, &ids[1]);
    let dave_id = own_id(&dave, &ids[2]);
    alice.set_role(ids[0].clone(), &carol_id, Role::Admin).unwrap();
    sync_all(&mut [&mut alice, &mut carol, &mut dave]).unwrap();
    let code = alice.create_invite(ids[0].clone(), link(5, true)).unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    let bob_group = bob.join(&code).unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    alice.approve(ids[0].clone(), 1).unwrap();
    // alice appends the add but reads nothing yet.
    fixture.fault(Fault::FetchUnavailable);
    let _ = alice.sync();
    fixture.fault(Fault::None);
    // carol rotates the tokens before alice sends bob's access record.
    carol.remove_member(ids[1].clone(), &dave_id).unwrap();
    carol.sync().unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    assert_eq!(view(&bob, &bob_group).setup, Setup::Ready);
    bob.send(bob_group, "bob can send").unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    assert_eq!(incoming(&alice, &ids[0]), ["bob can send"]);
}

#[test]
fn a_leaving_admin_loses_the_manage_token() {
    let fixture = Fixture::new().unwrap();
    let (mut alice, mut bob, mut carol) = (
        fixture.client("a").unwrap(),
        fixture.client("b").unwrap(),
        fixture.client("c").unwrap(),
    );
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin).unwrap();
    sync_all(&mut [&mut alice, &mut bob, &mut carol]).unwrap();
    let before = fixture.rotations();
    bob.leave(ids[1].clone()).unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    assert_eq!(fixture.rotations(), before + 1);
    carol.send(ids[2].clone(), "after the admin left").unwrap();
    sync_all(&mut [&mut alice, &mut carol]).unwrap();
    assert_eq!(incoming(&alice, &ids[0]), ["after the admin left"]);
}

#[test]
fn members_with_the_same_log_see_no_history_warning() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    for text in ["one", "two", "three"] {
        alice.send(ids[0].clone(), text)?;
        sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
        bob.send(ids[1].clone(), text)?;
        sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    }
    assert_eq!(incoming(&carol, &ids[2]).len(), 6);
    for (client, id) in
        [(&alice, &ids[0]), (&bob, &ids[1]), (&carol, &ids[2])]
    {
        assert!(!view(client, id).history_differs);
    }
    Ok(())
}

fn lied_to(lie: impl FnOnce(Blob) -> Lie) -> Result<(bool, bool)> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let mut carol = carol;
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.send(ids[0].clone(), "first")?;
    alice.sync()?;
    let record = fixture.last_record();
    drop(carol);
    let mut carol = fixture.reopen_lying("c", lie(record))?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.send(ids[0].clone(), "second")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert!(incoming(&carol, &ids[2]).contains(&"second".to_owned()));
    Ok((
        view(&bob, &ids[1]).history_differs,
        view(&carol, &ids[2]).history_differs,
    ))
}

#[test]
fn a_hidden_record_shows_the_history_warning() -> Result<()> {
    assert_eq!(lied_to(Lie::Hide)?, (false, true));
    Ok(())
}

#[test]
fn a_record_with_a_wrong_digest_shows_the_history_warning() -> Result<()> {
    assert_eq!(lied_to(Lie::Digest)?, (false, true));
    Ok(())
}

#[test]
fn a_new_member_starts_its_chain_at_the_welcome() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "before")?;
    bob.send(ids[1].clone(), "before too")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let mut carol = fixture.client("c")?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let carol_id = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.send(ids[0].clone(), "after")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "after too")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&carol, &carol_id), ["after", "after too"]);
    assert!(!view(&carol, &carol_id).history_differs);
    Ok(())
}

#[test]
fn missed_group_history_keeps_the_group_usable() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "old")?;
    alice.sync()?;
    advance_server_clock(15 * 24 * 60 * 60);
    alice.send(ids[0].clone(), "new")?;
    alice.sync()?;
    bob.sync()?;
    let chat = view(&bob, &ids[1]);
    assert_eq!(chat.problem, Some(Problem::MissedHistory));
    bob.send(ids[1].clone(), "hello")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &ids[0]), ["hello"]);
    // Its claims would be wrong, so it sends none.
    assert!(!view(&alice, &ids[0]).history_differs);
    assert_eq!(view(&bob, &ids[1]).problem, Some(Problem::MissedHistory));
    Ok(())
}

fn message_id(client: &Client, id: &str, text: &str) -> String {
    view(client, id)
        .messages
        .into_iter()
        .find(|message| message.text == text)
        .expect("message")
        .id
}

fn deleted(client: &Client, id: &str) -> usize {
    view(client, id).messages.iter().filter(|m| m.deleted).count()
}

#[test]
fn deleting_unread_group_texts_updates_the_count() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "one")?;
    alice.send(ids[0].clone(), "two")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &ids[1]).unread, 2);
    let one = message_id(&alice, &ids[0], "one");
    alice.delete_message(ids[0].clone(), &one)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let chat = view(&bob, &ids[1]);
    assert_eq!(chat.unread, 1);
    assert_eq!(chat.messages[chat.first_unread.unwrap()].text, "two");
    let two = message_id(&alice, &ids[0], "two");
    alice.delete_message(ids[0].clone(), &two)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &ids[1]).unread, 0);
    assert_eq!(view(&bob, &ids[1]).first_unread, None);
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    assert_eq!(view(&bob, &ids[1]).unread, 0);
    alice.send(ids[0].clone(), "three")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &ids[1]).unread, 1);
    Ok(())
}

#[test]
fn the_author_deletes_a_group_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "oops")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&alice, &ids[0]), ["oops"]);
    let message = message_id(&bob, &ids[1], "oops");
    assert!(texts(&bob, &ids[1])[0].can_delete);
    assert!(!texts(&carol, &ids[2])[0].can_delete);
    bob.delete_message(ids[1].clone(), &message)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    for (client, id) in
        [(&alice, &ids[0]), (&bob, &ids[1]), (&carol, &ids[2])]
    {
        let chat = view(client, id);
        assert_eq!(deleted(client, id), 1);
        assert!(chat.messages.iter().all(|m| m.text.is_empty()));
    }
    Ok(())
}

#[test]
fn a_manager_deletes_a_message_of_a_member() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "spam")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let message = message_id(&alice, &ids[0], "spam");
    assert!(texts(&alice, &ids[0])[0].can_delete);
    alice.delete_message(ids[0].clone(), &message)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(deleted(&bob, &ids[1]), 1);
    assert_eq!(deleted(&carol, &ids[2]), 1);
    assert!(incoming(&carol, &ids[2]).iter().all(|t| t.is_empty()));
    Ok(())
}

#[test]
fn a_member_without_delete_cannot_delete_another_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.send(ids[0].clone(), "keep")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let message = message_id(&carol, &ids[2], "keep");
    let error =
        carol.delete_message(ids[2].clone(), &message).unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    carol.delete_message_unchecked(ids[2].clone(), &message)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&bob, &ids[1]), ["keep"]);
    assert_eq!(deleted(&alice, &ids[0]), 0);
    Ok(())
}

#[test]
fn an_offline_member_never_gets_a_deleted_message() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "gone")?;
    bob.sync()?;
    let message = message_id(&bob, &ids[1], "gone");
    bob.delete_message(ids[1].clone(), &message)?;
    bob.sync()?;
    bob.send(ids[1].clone(), "still here")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let chat = view(&carol, &ids[2]);
    assert_eq!(incoming(&carol, &ids[2]), ["still here"]);
    assert_eq!(chat.messages.len(), 1);
    assert!(!chat.history_differs);
    Ok(())
}

#[test]
fn a_queued_message_is_deleted_without_a_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let before = fixture.shared.appends.lock().unwrap().len();
    bob.send(ids[1].clone(), "never")?;
    let message = message_id(&bob, &ids[1], "never");
    bob.delete_message(ids[1].clone(), &message)?;
    assert!(view(&bob, &ids[1]).messages.is_empty());
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), before);
    assert!(texts(&alice, &ids[0]).is_empty());
    Ok(())
}

#[test]
fn a_second_deletion_of_a_deleted_record_does_not_block_the_outbox(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.send(ids[1].clone(), "twice")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let own = message_id(&bob, &ids[1], "twice");
    let other = message_id(&alice, &ids[0], "twice");
    bob.delete_message(ids[1].clone(), &own)?;
    alice.delete_message(ids[0].clone(), &other)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "next")?;
    bob.send(ids[1].clone(), "next too")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&bob, &ids[1]).last().unwrap(), "next");
    assert_eq!(incoming(&alice, &ids[0]).last().unwrap(), "next too");
    assert_eq!(view(&alice, &ids[0]).problem, None);
    assert_eq!(view(&bob, &ids[1]).problem, None);
    Ok(())
}

fn member_named(
    client: &Client,
    id: &str,
    own: bool,
) -> im_core::client::MemberView {
    view(client, id)
        .members
        .into_iter()
        .find(|m| m.own == own)
        .expect("member")
}

fn other(
    client: &Client,
    id: &str,
    who: &MemberId,
) -> im_core::client::MemberView {
    view(client, id)
        .members
        .into_iter()
        .find(|m| &m.id == who)
        .expect("member")
}

#[test]
fn an_own_name_shows_to_the_others_as_a_hint() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&bob, &ids[1]).own_name, None);
    assert!(bob.set_own_name(ids[1].clone(), Some("anna"))?.is_empty());
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&bob, &ids[1]).own_name.as_deref(), Some("anna"));
    let bob_id = own_id(&bob, &ids[1]);
    let seen = other(&carol, &ids[2], &bob_id);
    assert_eq!(seen.own_name.as_deref(), Some("anna"));
    assert_ne!(seen.name, "anna");
    bob.send(ids[1].clone(), "hi")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let message = texts(&alice, &ids[0]).remove(0);
    assert_eq!(message.sender_own_name.as_deref(), Some("anna"));
    assert_eq!(
        message.sender.as_deref(),
        Some(seen_name(&alice, &ids[0], &bob_id).as_str())
    );
    Ok(())
}

fn seen_name(client: &Client, id: &str, who: &MemberId) -> String {
    other(client, id, who).name
}

#[test]
fn an_own_name_is_removed_with_none() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), Some("anna"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), None)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    assert_eq!(other(&alice, &ids[0], &bob_id).own_name, None);
    assert_eq!(view(&bob, &ids[1]).own_name, None);
    Ok(())
}

#[test]
fn the_same_own_name_in_two_groups_gives_a_warning() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let first = group_of(&mut [&mut alice, &mut bob])?;
    let second = alice.create_group("Second")?;
    bob.set_own_name(first[1].clone(), Some("anna"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.set_own_name(first[0].clone(), Some("boss"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let links = alice.set_own_name(second, Some("boss"))?;
    assert_eq!(links, ["Team"]);
    Ok(())
}

#[test]
fn two_members_with_one_own_name_are_both_marked() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.set_own_name(ids[1].clone(), Some("anna"))?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    carol.set_own_name(ids[2].clone(), Some("anna"))?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let members = view(&alice, &ids[0]).members;
    let marked: Vec<_> = members.iter().filter(|m| m.name_clash).collect();
    assert_eq!(marked.len(), 2);
    assert!(!member_named(&alice, &ids[0], true).name_clash);
    Ok(())
}

#[test]
fn a_full_own_name_reaches_the_others() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    let full = "Василий Ромуальдович Щекочихин-Крествоздвиженский";
    bob.set_own_name(ids[1].clone(), Some(full))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let seen = other(&alice, &ids[0], &bob_id);
    assert_eq!(seen.own_name.as_deref(), Some(full));
    let longest = "я".repeat(64);
    alice.set_alias(ids[0].clone(), &bob_id, Some(&longest))?;
    let seen = other(&alice, &ids[0], &bob_id);
    assert_eq!(seen.alias.as_deref(), Some(longest.as_str()));
    Ok(())
}

#[test]
fn an_invalid_incoming_own_name_shows_as_no_name() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    for name in ["evil\u{202e}name", "a\u{7}b", &"x".repeat(129), "  "] {
        assert!(bob.set_own_name(ids[1].clone(), Some(name)).is_err());
        bob.set_own_name_unchecked(ids[1].clone(), Some(name))?;
        sync_all(&mut [&mut alice, &mut bob])?;
        assert_eq!(other(&alice, &ids[0], &bob_id).own_name, None);
    }
    bob.send(ids[1].clone(), "still works")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&alice, &ids[0]), ["still works"]);
    Ok(())
}

#[test]
fn an_alias_stays_local() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    let before = fixture.shared.appends.lock().unwrap().len();
    alice.set_alias(ids[0].clone(), &bob_id, Some("Bobby"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), before);
    assert_eq!(
        other(&alice, &ids[0], &bob_id).alias.as_deref(),
        Some("Bobby")
    );
    bob.send(ids[1].clone(), "hi")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let message = texts(&alice, &ids[0]).remove(0);
    assert_eq!(message.sender.as_deref(), Some("Bobby"));
    let alice_id = own_id(&alice, &ids[0]);
    assert_eq!(other(&bob, &ids[1], &alice_id).alias, None);
    alice.set_alias(ids[0].clone(), &bob_id, None)?;
    assert_eq!(other(&alice, &ids[0], &bob_id).alias, None);
    Ok(())
}

#[test]
fn a_title_change_needs_edit() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let error = bob.set_title(ids[1].clone(), "Mine").unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    alice.set_title(ids[0].clone(), "Renamed")?;
    assert_eq!(view(&alice, &ids[0]).title, "Renamed");
    assert_eq!(view(&alice, &ids[0]).label, "Renamed");
    assert_ne!(view(&bob, &ids[1]).title, "Renamed");
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &ids[1]).title, "Renamed");
    // The title from the invitation is not a local label.
    assert_eq!(view(&bob, &ids[1]).label, "Renamed");
    assert_eq!(view(&alice, &ids[0]).label, "Renamed");
    assert!(alice.set_title(ids[0].clone(), "bad\u{202e}").is_err());
    Ok(())
}

#[test]
fn a_new_member_sees_the_own_names_of_the_others() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), Some("anna"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let mut carol = fixture.client("c")?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let carol_id = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    assert_eq!(
        other(&carol, &carol_id, &bob_id).own_name.as_deref(),
        Some("anna")
    );
    Ok(())
}

/// alice (owner), bob (admin), and carol; bob misses group history.
fn missed_by_bob(
    fixture: &Fixture,
) -> Result<(Client, Client, Client, Vec<String>)> {
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.send(ids[0].clone(), "old")?;
    alice.sync()?;
    advance_server_clock(15 * 24 * 60 * 60);
    alice.send(ids[0].clone(), "new")?;
    alice.sync()?;
    carol.sync()?;
    bob.sync()?;
    assert_eq!(view(&bob, &ids[1]).problem, Some(Problem::MissedHistory));
    Ok((alice, bob, carol, ids))
}

#[test]
fn a_member_with_missed_history_still_manages_the_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol, ids) = missed_by_bob(&fixture)?;
    bob.set_title(ids[1].clone(), "Other")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &ids[0]).title, "Other");
    let carol_id = own_id(&carol, &ids[2]);
    bob.remove_member(ids[1].clone(), &carol_id)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    // A joiner that bob adds starts with an unknown chain point.
    let mut dave = fixture.client("d")?;
    let code = bob.create_invite(ids[1].clone(), once())?;
    let dave_id = dave.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut dave])?;
    for (client, id, text) in [
        (&mut alice, &ids[0], "from alice"),
        (&mut bob, &ids[1], "from bob"),
        (&mut dave, &dave_id, "from dave"),
    ] {
        client.send(id.clone(), text)?;
    }
    sync_all(&mut [&mut alice, &mut bob, &mut dave])?;
    assert_eq!(incoming(&dave, &dave_id).len(), 2);
    assert_eq!(incoming(&alice, &ids[0]).len(), 2);
    for (client, id) in
        [(&alice, &ids[0]), (&bob, &ids[1]), (&dave, &dave_id)]
    {
        assert!(!view(client, id).history_differs);
    }
    assert_eq!(view(&bob, &ids[1]).problem, Some(Problem::MissedHistory));
    Ok(())
}

#[test]
fn missed_history_survives_another_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, bob, _carol, ids) = missed_by_bob(&fixture)?;
    drop(bob);
    fixture.edit_state("b", |state| {
        for chat in state["chats"].as_array_mut().unwrap() {
            chat["problem"] = serde_json::json!("Changed");
        }
    })?;
    let mut bob = fixture.reopen("b")?;
    assert_eq!(view(&bob, &ids[1]).problem, Some(Problem::MissedHistory));
    alice.send(ids[0].clone(), "honest")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(!view(&bob, &ids[1]).history_differs);
    Ok(())
}

#[test]
fn a_text_deleted_after_a_lost_reply_is_deleted_for_all() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    fixture.fault(Fault::LoseAppendReply);
    bob.send(ids[1].clone(), "lost reply")?;
    assert!(bob.sync().is_err());
    fixture.fault(Fault::None);
    let message = message_id(&bob, &ids[1], "lost reply");
    bob.delete_message(ids[1].clone(), &message)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let chat = view(&alice, &ids[0]);
    assert!(chat.messages.iter().all(|m| m.text != "lost reply"));
    Ok(())
}

#[test]
fn a_record_shown_as_deleted_shows_the_history_warning() -> Result<()> {
    assert_eq!(lied_to(Lie::Erase)?, (false, true));
    Ok(())
}

#[test]
fn an_honest_deletion_shows_no_history_warning() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "seen")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let message = message_id(&bob, &ids[1], "seen");
    bob.delete_message(ids[1].clone(), &message)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "later")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.send(ids[1].clone(), "last")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    for (client, id) in
        [(&alice, &ids[0]), (&bob, &ids[1]), (&carol, &ids[2])]
    {
        assert!(!view(client, id).history_differs);
    }
    Ok(())
}

#[test]
fn events_show_join_role_title_and_removal() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    let carol_id = own_id(&carol, &ids[2]);
    let (a_bob, a_carol) = (
        seen_name(&alice, &ids[0], &bob_id),
        seen_name(&alice, &ids[0], &carol_id),
    );
    let b_carol = seen_name(&bob, &ids[1], &carol_id);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.set_title(ids[0].clone(), "Renamed")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.remove_member(ids[0].clone(), &carol_id)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(
        events(&alice, &ids[0]),
        [
            format!("{a_bob} joined"),
            format!("{a_carol} joined"),
            format!("{a_bob} is now admin"),
            "title changed to Renamed".to_owned(),
            format!("{a_carol} was removed"),
        ]
    );
    assert_eq!(
        events(&bob, &ids[1]),
        [
            format!("{b_carol} joined"),
            "You are now admin".to_owned(),
            "title changed to Renamed".to_owned(),
            format!("{b_carol} was removed"),
        ]
    );
    // An own removal closes the chat with no extra line.
    let seen = events(&carol, &ids[2]);
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert!(seen[0].ends_with(" is now admin"), "{seen:?}");
    assert_eq!(seen[1], "title changed to Renamed");
    // The admin rights line.
    alice.set_admin_rights(ids[0].clone(), Rights(Rights::SEND))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(
        events(&bob, &ids[1]).last().map(String::as_str),
        Some("admin rights changed")
    );
    // An event is not a message: no delete, not in the text.
    for message in view(&bob, &ids[1]).messages {
        assert!(message.text.is_empty());
        assert!(!message.can_delete);
    }
    Ok(())
}

#[test]
fn join_and_leave_give_two_lines() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    carol.leave(carol_group)?;
    sync_all(&mut [&mut alice])?;
    bob.sync()?;
    let seen = events(&bob, &ids[1]);
    assert_eq!(seen.len(), 2, "{seen:?}");
    let name = seen[0].strip_suffix(" joined").expect("joined");
    assert_eq!(seen[1], format!("{name} left"));
    let at_alice = events(&alice, &ids[0]);
    assert_eq!(
        at_alice.last(),
        Some(&format!(
            "{} left",
            at_alice[1].strip_suffix(" joined").expect("joined")
        ))
    );
    Ok(())
}

#[test]
fn an_event_is_not_unread() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "hello")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    bob.mark_read(ids[1].clone())?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let seen = view(&bob, &ids[1]);
    assert_eq!(events(&bob, &ids[1]).len(), 1);
    assert_eq!(seen.unread, 0);
    assert_eq!(seen.first_unread, None);
    alice.send(ids[0].clone(), "after")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let seen = view(&bob, &ids[1]);
    assert_eq!(seen.unread, 1);
    let first = seen.first_unread.expect("unread");
    assert_eq!(seen.messages[first].text, "after");
    Ok(())
}

#[test]
fn a_member_that_left_joins_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.leave(ids[1].clone())?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &ids[0]).members.len(), 1);
    let code = alice.create_invite(ids[0].clone(), once())?;
    let again = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &again).setup, Setup::Ready);
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    Ok(())
}

#[test]
fn a_removed_member_joins_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.remove_member(ids[0].clone(), &bob_id)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let again = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &again).setup, Setup::Ready);
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    Ok(())
}

#[test]
fn a_local_name_resets_to_the_group_title() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let id = alice.create_group("Original title")?;
    for title in ["Second title", "Third title", "Second title"] {
        alice.set_title(id.clone(), title)?;
        alice.sync()?;
        assert_eq!(view(&alice, &id).label, title);
        assert_eq!(
            events(&alice, &id).last(),
            Some(&format!("title changed to {title}"))
        );
    }

    alice.rename(id.clone(), "Local name")?;
    alice.set_title(id.clone(), "Final title")?;
    alice.sync()?;
    let chat = view(&alice, &id);
    assert_eq!(chat.label, "Local name");
    assert_eq!(chat.title, "Final title");
    assert!(texts(&alice, &id).is_empty());
    assert_eq!(
        events(&alice, &id).last().map(String::as_str),
        Some("title changed to Final title")
    );

    alice.clear_label(id.clone())?;
    assert_eq!(view(&alice, &id).label, "Final title");
    Ok(())
}

#[test]
fn an_event_cannot_be_deleted() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let line = view(&alice, &ids[0])
        .messages
        .into_iter()
        .find(|message| message.event.is_some())
        .expect("event");
    // The owner may delete each message, but an event is none.
    assert!(!line.can_delete);
    assert!(alice.delete_message(ids[0].clone(), &line.id).is_err());
    assert_eq!(events(&alice, &ids[0]).len(), 1);
    Ok(())
}

#[test]
fn a_removed_reader_is_removed_in_the_feed_of_the_owner() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let bob_id = own_id(&bob, &ids[1]);
    let name = seen_name(&alice, &ids[0], &bob_id);
    alice.set_role(ids[0].clone(), &bob_id, Role::Reader)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    // A reader has no token, so the removal rotates nothing.
    alice.remove_member(ids[0].clone(), &bob_id)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(
        events(&alice, &ids[0]).last(),
        Some(&format!("{name} was removed"))
    );
    Ok(())
}

#[test]
fn leaving_a_group_deletes_its_keys() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    assert_eq!(bob.stored_groups()?, 1);
    bob.leave(ids[1].clone())?;
    assert_eq!(bob.stored_groups()?, 0);
    Ok(())
}

#[test]
fn deleting_the_old_chat_keeps_the_new_membership() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.remove_member(ids[0].clone(), &bob_id)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let again = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &again).setup, Setup::Ready);
    // The closed chat of the removal names the same group.
    bob.leave(ids[1].clone())?;
    alice.send(ids[0].clone(), "welcome back")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(incoming(&bob, &again), ["welcome back"]);
    Ok(())
}

/// A group of alice with an approval link, and bob's code for it.
fn link_group(
    fixture: &Fixture,
) -> Result<(Client, Client, String, String)> {
    let mut alice = fixture.client("a")?;
    let bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice])?;
    Ok((alice, bob, group, code))
}

/// Alice approves the one request, and bob becomes a member.
fn approve_one(
    alice: &mut Client,
    bob: &mut Client,
    group: &str,
    bob_group: &str,
) -> Result<()> {
    sync_all(&mut [&mut *alice, &mut *bob])?;
    assert_eq!(view(alice, group).requests.len(), 1);
    alice.approve(group.to_owned(), 1)?;
    sync_all(&mut [&mut *alice, &mut *bob])?;
    assert_eq!(view(bob, bob_group).setup, Setup::Ready);
    assert_eq!(view(alice, group).members.len(), 2);
    assert_eq!(bob.snapshot()?.chats.len(), 1);
    Ok(())
}

#[test]
fn join_attempt_repeated_import_returns_the_same_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let other = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice])?;
    let first = bob.join(&code)?;
    assert_eq!(bob.join(&code)?, first);
    assert_eq!(bob.join(&other)?, first);
    approve_one(&mut alice, &mut bob, &group, &first)
}

#[test]
fn join_attempt_a_member_opens_its_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), Some("other"))?;
    let code = alice.create_invite(ids[0].clone(), link(5, true))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let posts = fixture.shared.appends.lock().unwrap().len();
    assert_eq!(bob.join(&code)?, ids[1]);
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &ids[0]).requests.len(), 0);
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    assert_eq!(bob.snapshot()?.chats.len(), 1);
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), posts);
    // The owner opens its own group with any of its codes.
    assert_eq!(alice.join(&code)?, ids[0]);
    Ok(())
}

#[test]
fn join_attempt_survives_a_lost_post_reply() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    fixture.fault(Fault::LosePostReply);
    assert!(bob.join(&code).is_err());
    fixture.fault(Fault::None);
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    let again = bob.join(&code)?;
    assert_eq!(bob.snapshot()?.chats.len(), 1);
    approve_one(&mut alice, &mut bob, &group, &again)
}

#[test]
fn a_lost_post_reply_and_a_closed_box_still_give_the_welcome() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    fixture.fault(Fault::LosePostReply);
    assert!(bob.join(&code).is_err());
    fixture.fault(Fault::None);
    let id = bob.snapshot()?.chats[0].id.clone();
    // The creator adds bob, answers, and closes the box.
    sync_all(&mut [&mut alice])?;
    sync_all(&mut [&mut alice])?;
    assert_eq!(view(&alice, &group).members.len(), 2);
    // The retry posts the same bytes into the closed box.
    sync_all(&mut [&mut bob])?;
    assert_eq!(view(&bob, &id).setup, Setup::Ready);
    Ok(())
}

#[test]
fn join_attempt_survives_a_failed_post() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    fixture.fault(Fault::PostUnavailable);
    assert!(bob.join(&code).is_err());
    let id = bob.snapshot()?.chats[0].id.clone();
    fixture.fault(Fault::None);
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    approve_one(&mut alice, &mut bob, &group, &id)
}

#[test]
fn join_attempt_survives_a_failed_welcome_fetch() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let id = bob.join(&code)?;
    sync_all(&mut [&mut alice])?;
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice])?;
    fixture.fault(Fault::FetchUnavailable);
    assert!(bob.sync().is_err());
    fixture.fault(Fault::None);
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &id).setup, Setup::Ready);
    Ok(())
}

fn uses_left(client: &Client, id: &str) -> Vec<u32> {
    view(client, id).invites.iter().map(|i| i.uses_left).collect()
}

#[test]
fn admission_policy_two_joiners_share_one_code_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let b = bob.join(&code)?;
    let c = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &group).members.len(), 2);
    let ready = [view(&bob, &b).setup, view(&carol, &c).setup]
        .iter()
        .filter(|setup| **setup == Setup::Ready)
        .count();
    assert_eq!(ready, 1);
    // A use is spent: the code adds nobody else.
    let mut dave = fixture.client("d")?;
    assert!(dave.join(&code).is_err());
    Ok(())
}

#[test]
fn admission_policy_a_lost_add_reply_spends_one_use() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(3, true))?;
    sync_all(&mut [&mut alice])?;
    let b = bob.join(&code)?;
    sync_all(&mut [&mut alice])?;
    alice.approve(group.clone(), 1)?;
    fixture.fault(Fault::LoseAppendReply);
    let _ = alice.sync();
    fixture.fault(Fault::None);
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &b).setup, Setup::Ready);
    assert_eq!(view(&alice, &group).members.len(), 2);
    assert_eq!(uses_left(&alice, &group), [2]);
    Ok(())
}

#[test]
fn a_commit_with_a_lost_reply_merges_after_a_rotation() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let (b, c) = (own_id(&bob, &ids[1]), own_id(&carol, &ids[2]));
    alice.set_role(ids[0].clone(), &b, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    // the server has the commit of bob, and he does not know it
    bob.set_title(ids[1].clone(), "New title")?;
    fixture.fault(Fault::LoseAppendReply);
    assert!(bob.sync().is_err());
    fixture.fault(Fault::None);
    // the owner merges it and changes the tokens
    alice.sync()?;
    assert_eq!(view(&alice, &ids[0]).title, "New title");
    let before = fixture.rotations();
    alice.remove_member(ids[0].clone(), &c)?;
    sync_all(&mut [&mut alice])?;
    assert!(fixture.rotations() > before);
    sync_all(&mut [&mut bob, &mut alice])?;
    assert_eq!(role_of(&bob, &ids[1], &c), None);
    assert_eq!(view(&bob, &ids[1]).title, "New title");
    assert!(view(&bob, &ids[1]).problem.is_none());
    bob.send(ids[1].clone(), "still here")?;
    alice.send(ids[0].clone(), "me too")?;
    sync_all(&mut [&mut bob, &mut alice])?;
    let has = |client: &Client, id: &str, text: &str| {
        view(client, id).messages.iter().any(|m| m.text == text)
    };
    assert!(has(&alice, &ids[0], "still here"));
    assert!(has(&bob, &ids[1], "me too"));
    assert!(!view(&bob, &ids[1]).history_differs);
    assert!(!view(&alice, &ids[0]).history_differs);
    Ok(())
}

#[test]
fn admission_policy_a_link_waits_and_spends_only_on_approval() -> Result<()>
{
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice])?;
    let b = bob.join(&code)?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &group).members.len(), 1);
    assert_eq!(uses_left(&alice, &group), [5]);
    assert_eq!(view(&alice, &group).requests.len(), 2);
    alice.reject(group.clone(), 2)?;
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&bob, &b).setup, Setup::Ready);
    assert_eq!(view(&alice, &group).members.len(), 2);
    assert_eq!(uses_left(&alice, &group), [4]);
    Ok(())
}

#[test]
fn admission_policy_refuses_a_link_with_no_approval() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let group = alice.create_group("Team")?;
    assert!(alice.create_invite(group.clone(), link(5, false)).is_err());
    let mut odd = once();
    odd.approval = true;
    assert!(alice.create_invite(group.clone(), odd).is_err());
    Ok(())
}

#[test]
fn admission_policy_a_member_with_invite_cannot_approve() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.set_members_invite(ids[0].clone(), true)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = bob.create_invite(ids[1].clone(), link(5, true))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let c = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let error = bob.approve(ids[1].clone(), 1).unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::NotAllowed));
    // Each peer refuses such a commit too: see only_an_approver_spends_a_
    // link in im-core. A client also checks its own commit first.
    assert_ne!(view(&carol, &c).setup, Setup::Ready);
    alice.approve(ids[0].clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&alice, &ids[0]).members.len(), 3);
    Ok(())
}

#[test]
fn admission_policy_an_admin_without_invite_cannot_approve() -> Result<()>
{
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &ids[1]);
    alice.set_role(ids[0].clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), link(5, true))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.set_admin_rights(ids[0].clone(), Rights(Rights::REMOVE))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(bob.approve(ids[1].clone(), 1).is_err());
    assert_eq!(view(&alice, &ids[0]).members.len(), 2);
    Ok(())
}

#[test]
fn admission_policy_a_former_member_needs_a_new_admission() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let group = alice.create_group("Team")?;
    let first = alice.create_invite(group.clone(), once())?;
    sync_all(&mut [&mut alice])?;
    let live = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice])?;
    let b = bob.join(&first)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &b).setup, Setup::Ready);
    bob.leave(b)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(bob.join(&first).is_err());
    let again = bob.join(&live)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &again).setup, Setup::Pending);
    assert_eq!(bob.join(&live)?, again);
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &again).setup, Setup::Ready);
    Ok(())
}

#[test]
fn an_admin_with_no_access_approves_but_makes_no_link() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let first = alice.create_invite(group.clone(), once())?;
    let vault = im_core::vault::Vault::create(
        &fixture.root.path().join("b"),
        common::PASSWORD,
    )?;
    let (mut bob, bob_group) =
        Client::initialize_from_code(vault, fixture.connector(), &first)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    // the box of a link exists before bob is an admin
    let code = alice.create_invite(group.clone(), link(5, true))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let bob_id = own_id(&bob, &bob_group);
    alice.set_role(group.clone(), &bob_id, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(role_of(&bob, &bob_group, &bob_id), Some(Role::Admin));
    assert!(!bob.snapshot()?.has_self);
    // an approval in an existing box works
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut bob, &mut carol])?;
    assert_eq!(view(&bob, &bob_group).requests.len(), 1);
    let logs = fixture.shared.count("create_log");
    let boxes = fixture.shared.count("create_join_box");
    bob.approve(bob_group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(view(&carol, &carol_group).setup, Setup::Ready);
    // actions that make a log or a box stay off
    for options in [once(), link(5, true)] {
        let error =
            bob.create_invite(bob_group.clone(), options).unwrap_err();
        assert_eq!(Problem::from_error(&error), Some(Problem::NoAccess));
        assert_eq!(
            error.to_string(),
            "You have no access to this server. Ask a member for access."
        );
    }
    assert!(!view(&bob, &bob_group).can_create);
    assert_eq!(fixture.shared.count("create_log"), logs);
    assert_eq!(fixture.shared.count("create_join_box"), boxes);
    Ok(())
}

const NEWER: &str = "sent a message from a newer version; update the app";

#[test]
fn events_a_record_of_an_unknown_kind_gives_a_newer_line() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    alice
        .send_raw_app(ids[0].clone(), br#"{"kind":"poll","version":1}"#)?;
    // Not valid JSON: dropped with no line.
    alice.send_raw_app(ids[0].clone(), b"not json")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let seen = events(&bob, &ids[1]);
    assert_eq!(
        seen.iter().filter(|line| line.ends_with(NEWER)).count(),
        1
    );
    assert!(incoming(&bob, &ids[1]).is_empty());
    Ok(())
}

#[test]
fn events_a_text_of_a_higher_version_gives_a_newer_line() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, mut carol) =
        (fixture.client("a")?, fixture.client("b")?, fixture.client("c")?);
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let raw = format!(
        r#"{{"kind":"text","version":2,"message_id":"{}","text":"hi","timestamp":1,"later":1}}"#,
        "A".repeat(43)
    );
    alice.send_raw_app(ids[0].clone(), raw.as_bytes())?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let seen = events(&bob, &ids[1]);
    assert_eq!(
        seen.iter().filter(|line| line.ends_with(NEWER)).count(),
        1
    );
    assert!(incoming(&bob, &ids[1]).is_empty());
    Ok(())
}

#[test]
fn join_note_shows_to_the_approver() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let bob_group = bob.join_with_note(&code, Some("bob from work"))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let requests = view(&alice, &group).requests;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].note.as_deref(), Some("bob from work"));
    approve_one(&mut alice, &mut bob, &group, &bob_group)?;
    for (client, id) in [(&alice, &group), (&bob, &bob_group)] {
        let shown = view(client, id);
        assert!(shown
            .members
            .iter()
            .all(|member| member.own_name.as_deref()
                != Some("bob from work")));
        assert_ne!(shown.own_name.as_deref(), Some("bob from work"));
    }
    Ok(())
}

#[test]
fn join_request_code_is_the_same_on_both_sides() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let bob_group = bob.join(&code)?;
    let waiting = view(&bob, &bob_group).request_code;
    assert!(waiting.is_some());
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &group).requests[0].code, waiting.unwrap());
    assert_eq!(view(&alice, &group).request_code, None);
    approve_one(&mut alice, &mut bob, &group, &bob_group)?;
    assert_eq!(view(&bob, &bob_group).request_code, None);
    Ok(())
}

#[test]
fn a_join_note_of_64_bytes_reaches_the_approver() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let note = "a".repeat(64);
    bob.join_with_note(&code, Some(&note))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &group).requests[0].note, Some(note));
    Ok(())
}

#[test]
fn join_note_that_is_invalid_shows_as_no_note() -> Result<()> {
    for note in ["a".repeat(65), "bob\u{202e}evil".to_owned()] {
        let fixture = Fixture::new()?;
        let (mut alice, mut bob, group, code) = link_group(&fixture)?;
        bob.join_with_note_unchecked(&code, Some(&note))?;
        sync_all(&mut [&mut alice, &mut bob])?;
        let requests = view(&alice, &group).requests;
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].note, None);
    }
    Ok(())
}

#[test]
fn join_note_is_refused_locally_when_invalid() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let posts = fixture.shared.appends.lock().unwrap().len();
    for note in ["", "  ", "a\u{202e}b", &"a".repeat(65)] {
        let error = bob.join_with_note(&code, Some(note)).unwrap_err();
        assert!(error.to_string().contains("invalid note"), "{error}");
    }
    assert!(bob.snapshot()?.chats.is_empty());
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &group).requests.len(), 0);
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), posts);
    Ok(())
}

#[test]
fn join_reject_tells_the_joiner() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, group, code) = link_group(&fixture)?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&alice, &group).requests.len(), 1);
    alice.reject(group.clone(), 1)?;
    assert_eq!(view(&alice, &group).requests.len(), 0);
    sync_all(&mut [&mut alice, &mut bob])?;
    let shown = view(&bob, &bob_group);
    assert_eq!(shown.problem, Some(Problem::RequestRefused));
    assert_eq!(shown.setup, Setup::Expired);
    assert_eq!(view(&alice, &group).problem, None);
    // The slot of bob has an answer: a new request still goes in, and
    // it is the only one that waits.
    let mut carol = fixture.client("c")?;
    let carol_group = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&alice, &group).requests.len(), 1);
    assert_eq!(view(&carol, &carol_group).setup, Setup::Pending);
    assert_eq!(view(&carol, &carol_group).problem, None);
    Ok(())
}

#[test]
fn join_wait_over_shows_no_answer() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _, code) = link_group(&fixture)?;
    let bob_group = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    // The link lives 7 days; the joiner waits one day more.
    Client::advance_clock(9 * 24 * 60 * 60);
    advance_server_clock(9 * 24 * 60 * 60);
    bob.sync()?;
    let shown = view(&bob, &bob_group);
    assert_eq!(shown.problem, Some(Problem::NoAnswer));
    assert_eq!(shown.setup, Setup::Expired);
    Ok(())
}

#[test]
fn join_reject_after_approve_on_another_device_is_quiet() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    alice.set_link_pause(std::time::Duration::ZERO);
    common::devices::link(&mut alice, &mut phone, &mut [], "Phone")?;
    common::devices::settle(&mut [&mut alice, &mut phone])?;
    let phone_group = phone.snapshot()?.chats[0].id.clone();
    let code = alice.create_invite(group.clone(), link(5, true))?;
    common::devices::settle(&mut [&mut alice, &mut phone])?;
    let bob_group = bob.join(&code)?;
    common::devices::sync_all(&mut [&mut alice, &mut phone])?;
    assert_eq!(view(&alice, &group).requests.len(), 1);
    assert_eq!(view(&phone, &phone_group).requests.len(), 1);
    let before = view(&alice, &group).members.len();
    alice.approve(group.clone(), 1)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(view(&bob, &bob_group).setup, Setup::Ready);
    // The phone did not see the approval yet. Its refusal finds the
    // slot answered, and it stops no other record.
    let answers = fixture.shared.count("answer");
    phone.reject(phone_group.clone(), 1)?;
    phone.send(phone_group.clone(), "after the refusal")?;
    common::devices::settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(fixture.shared.count("answer"), answers + 1);
    let sent = texts(&phone, &phone_group);
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0].delivery, Delivery::Queued);
    assert_eq!(view(&bob, &bob_group).setup, Setup::Ready);
    assert_eq!(view(&bob, &bob_group).problem, None);
    assert_eq!(view(&alice, &group).problem, None);
    assert_eq!(view(&phone, &phone_group).problem, None);
    assert_eq!(view(&alice, &group).members.len(), before + 1);
    Ok(())
}

#[test]
fn join_approve_after_reject_on_another_device_removes_the_leaf(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    alice.set_link_pause(std::time::Duration::ZERO);
    common::devices::link(&mut alice, &mut phone, &mut [], "Phone")?;
    common::devices::settle(&mut [&mut alice, &mut phone])?;
    let phone_group = phone.snapshot()?.chats[0].id.clone();
    let code = alice.create_invite(group.clone(), link(5, true))?;
    common::devices::settle(&mut [&mut alice, &mut phone])?;
    let bob_group = bob.join(&code)?;
    common::devices::sync_all(&mut [&mut alice, &mut phone])?;
    assert_eq!(view(&alice, &group).requests.len(), 1);
    assert_eq!(view(&phone, &phone_group).requests.len(), 1);
    let before = view(&alice, &group).members.len();
    // The phone refuses first: its refusal takes the answer slot.
    phone.reject(phone_group.clone(), 1)?;
    phone.sync()?;
    sync_all(&mut [&mut bob])?;
    assert_eq!(
        view(&bob, &bob_group).problem,
        Some(Problem::RequestRefused)
    );
    // The other device did not see the refusal and approves. Its add
    // merges, the welcome finds the slot answered, and the leaf goes.
    alice.approve(group.clone(), 1)?;
    common::devices::settle(&mut [&mut alice, &mut phone, &mut bob])?;
    sync_all(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(
        view(&bob, &bob_group).problem,
        Some(Problem::RequestRefused)
    );
    assert_ne!(view(&bob, &bob_group).setup, Setup::Ready);
    assert_eq!(view(&alice, &group).members.len(), before);
    assert_eq!(view(&phone, &phone_group).members.len(), before);
    let lines: Vec<String> = view(&alice, &group)
        .messages
        .into_iter()
        .filter_map(|message| message.event)
        .collect();
    assert!(lines.iter().any(|line| line.ends_with("was removed")));
    // No item waits: a new change and a text go at once.
    alice.set_members_invite(group.clone(), true)?;
    alice.send(group.clone(), "after the removal")?;
    sync_all(&mut [&mut alice, &mut phone])?;
    let sent = texts(&alice, &group);
    assert_eq!(sent.len(), 1);
    assert_ne!(sent[0].delivery, Delivery::Queued);
    assert_eq!(view(&alice, &group).problem, None);
    assert_eq!(view(&phone, &phone_group).problem, None);
    Ok(())
}

#[test]
fn a_group_on_a_server_that_is_off_is_deleted_here() -> Result<()> {
    use im_core::client::ChatServerDown;
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    fixture.fault(Fault::Down);
    let error = bob.leave(ids[1].clone()).unwrap_err();
    assert!(error.downcast_ref::<ChatServerDown>().is_some(), "{error:#}");
    bob.delete_here(ids[1].clone())?;
    assert!(bob.snapshot()?.chats.is_empty());
    drop(bob);
    fixture.fault(Fault::None);
    let bob = fixture.reopen("b")?;
    assert!(bob.snapshot()?.chats.is_empty(), "the delete is saved");
    Ok(())
}

#[test]
fn an_owner_with_others_cannot_delete_here() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob) =
        (fixture.client("a")?, fixture.client("b")?);
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    fixture.fault(Fault::Down);
    let error = alice.delete_here(ids[0].clone()).unwrap_err();
    assert_eq!(problem(&error), Some(GroupProblem::OwnerMustStay));
    assert_eq!(alice.snapshot()?.chats.len(), 1);
    Ok(())
}

#[test]
fn join_with_note_refuses_an_at_once_code() -> Result<()> {
    use im_core::client::JoinProblem;
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group, once())?;
    let before = fixture.shared.requests();
    let error = bob.join_with_note(&code, Some("hi")).unwrap_err();
    assert_eq!(
        error.downcast_ref::<JoinProblem>(),
        Some(&JoinProblem::NoNoteAtOnce)
    );
    assert_eq!(fixture.shared.requests(), before, "nothing is posted");
    bob.join(&code)?;
    Ok(())
}

#[test]
fn an_ended_invitation_closes_its_box_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, _, _code) = link_group(&fixture)?;
    // The link lives 7 days.
    Client::advance_clock(9 * 24 * 60 * 60);
    advance_server_clock(9 * 24 * 60 * 60);
    alice.sync()?;
    let closes = fixture.shared.count("close_join_box");
    assert!(closes >= 1);
    alice.sync()?;
    alice.sync()?;
    // A closed box gets no second close: each would cost a round trip.
    assert_eq!(fixture.shared.count("close_join_box"), closes);
    Ok(())
}

/// The requests that made a transfer log, as the fixture saw them.
fn transfer_logs(fixture: &Fixture) -> usize {
    fixture
        .shared
        .seen
        .lock()
        .unwrap()
        .iter()
        .filter(|request| {
            request.contains("\"op\":\"create_log\"")
                && request.contains("\"transfer\"")
        })
        .count()
}

#[test]
fn a_join_by_code_takes_the_tree_from_the_server() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    Client::test_tree_inline(Some(0));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let joined = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    Client::test_tree_inline(None);
    assert_eq!(transfer_logs(&fixture), 1);
    let seen = view(&carol, &joined);
    assert_eq!(seen.setup, Setup::Ready);
    assert_eq!(seen.members.len(), 3);
    carol.send(joined, "from the tree")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(incoming(&alice, &ids[0]), ["from the tree"]);
    assert_eq!(incoming(&bob, &ids[1]), ["from the tree"]);
    Ok(())
}

#[test]
fn a_missing_tree_ends_the_join_with_a_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    Client::test_tree_inline(Some(0));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let joined = carol.join(&code)?;
    for _ in 0..3 {
        alice.sync()?;
    }
    Client::test_tree_inline(None);
    assert_eq!(transfer_logs(&fixture), 1);
    // The transfer log lives 7 days.
    advance_server_clock(8 * 24 * 60 * 60);
    for _ in 0..2 {
        let _ = carol.sync();
    }
    let seen = view(&carol, &joined);
    assert_eq!(seen.problem, Some(Problem::GroupTreeMissing));
    assert_ne!(seen.setup, Setup::Ready);
    Ok(())
}

#[test]
fn a_stop_before_the_tree_upload_goes_on() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    Client::test_tree_inline(Some(0));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let joined = carol.join(&code)?;
    alice.stop_before_tree_part(true);
    for _ in 0..3 {
        let _ = alice.sync();
    }
    let _ = carol.sync();
    assert_ne!(view(&carol, &joined).setup, Setup::Ready);
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    Client::test_tree_inline(None);
    let seen = view(&carol, &joined);
    assert_eq!(seen.setup, Setup::Ready);
    assert_eq!(seen.members.len(), 3);
    Ok(())
}

/// Alice and Bob still talk in the group: no add took its epoch.
fn still_talk(
    alice: &mut Client,
    bob: &mut Client,
    ids: &[String],
) -> Result<()> {
    alice.send(ids[0].clone(), "still here")?;
    sync_all(&mut [&mut *alice, &mut *bob])?;
    sync_all(&mut [&mut *alice, &mut *bob])?;
    assert!(incoming(bob, &ids[1]).contains(&"still here".to_string()));
    assert_eq!(view(alice, &ids[0]).members.len(), 2);
    Ok(())
}

#[test]
fn a_join_into_a_full_group_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    Client::test_add_limits(Some((2, usize::MAX)));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let joined = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    Client::test_add_limits(None);
    let seen = view(&carol, &joined);
    assert_eq!(seen.problem, Some(Problem::GroupFull));
    assert_ne!(seen.setup, Setup::Ready);
    assert_eq!(view(&alice, &ids[0]).problem, Some(Problem::GroupFull));
    assert_eq!(Problem::GroupFull.description(), "This group is full");
    still_talk(&mut alice, &mut bob, &ids)
}

#[test]
fn a_commit_over_its_limit_is_refused_before_it_goes_out() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    // any add commit is larger than 100 bytes
    Client::test_add_limits(Some((usize::MAX, 100)));
    let code = alice.create_invite(ids[0].clone(), once())?;
    let joined = carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    Client::test_add_limits(None);
    let seen = view(&carol, &joined);
    assert_eq!(seen.problem, Some(Problem::GroupFull));
    assert_ne!(seen.setup, Setup::Ready);
    still_talk(&mut alice, &mut bob, &ids)
}

#[test]
fn two_joiners_and_one_place_admit_one() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let mut dave = fixture.client("d")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    Client::test_add_limits(Some((3, usize::MAX)));
    // a one-time code admits with no approval; two codes give two
    // requests in one pass of the owner
    let first = alice.create_invite(ids[0].clone(), once())?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let second = alice.create_invite(ids[0].clone(), once())?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let carol_group = carol.join(&first)?;
    let dave_group = dave.join(&second)?;
    for _ in 0..3 {
        sync_all(&mut [&mut alice, &mut bob, &mut carol, &mut dave])?;
    }
    Client::test_add_limits(None);
    let setups =
        [view(&carol, &carol_group).setup, view(&dave, &dave_group).setup];
    let problems = [
        view(&carol, &carol_group).problem,
        view(&dave, &dave_group).problem,
    ];
    assert_eq!(
        setups.iter().filter(|setup| **setup == Setup::Ready).count(),
        1
    );
    assert_eq!(
        problems
            .iter()
            .filter(|problem| **problem == Some(Problem::GroupFull))
            .count(),
        1
    );
    assert_eq!(view(&alice, &ids[0]).members.len(), 3);
    Ok(())
}

#[test]
fn an_approval_into_a_full_group_says_full() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), link(5, true))?;
    carol.join(&code)?;
    sync_all(&mut [&mut alice, &mut carol])?;
    assert_eq!(view(&alice, &ids[0]).requests.len(), 1);
    Client::test_add_limits(Some((2, usize::MAX)));
    let full = alice.approve(ids[0].clone(), 1).unwrap_err();
    Client::test_add_limits(None);
    assert_eq!(problem(&full), Some(GroupProblem::Full));
    assert_eq!(
        GroupProblem::Full.description(),
        "The group is full: it has the most members it can take"
    );
    assert_eq!(view(&alice, &ids[0]).requests.len(), 1);
    still_talk(&mut alice, &mut bob, &ids)
}
