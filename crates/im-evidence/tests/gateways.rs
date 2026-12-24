//! Chats on several gateways of one profile.

mod common;

use anyhow::Result;
use common::devices::{link, settle};
use common::named;
use common::{pump, Fault, Fixture, Service};
use im_core::client::{
    Client, GatewayView, InviteOptions, Problem, Setup, Snapshot,
};
use im_core::group::InviteKind;
use std::time::Duration;

/// The ID of gateway B in a profile that starts on gateway A.
const B: u32 = 1;

fn two() -> Result<(Fixture, Service)> {
    let fixture = Fixture::new()?;
    let second = fixture.second()?;
    Ok((fixture, second))
}

/// A new client on gateway A that also has gateway B. With `paid`,
/// it has the enrollment secret of B.
fn client(
    fixture: &Fixture,
    b: &Service,
    name: &str,
    paid: bool,
) -> Result<Client> {
    drop(fixture.client(name)?);
    fixture.edit_state(name, |state| b.add_to(state, B, paid))?;
    fixture.reopen(name)
}

fn texts(snapshot: &Snapshot, id: &str) -> Vec<String> {
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    chat.messages.iter().map(|m| m.text.clone()).collect()
}

fn gateway_of(snapshot: &Snapshot, id: &str) -> String {
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    chat.gateway.clone()
}

fn view(snapshot: &Snapshot, id: u32) -> GatewayView {
    snapshot
        .gateways
        .iter()
        .find(|gateway| gateway.id == id)
        .unwrap()
        .clone()
}

/// A chat that bob makes on B and alice joins. Gives the IDs of
/// alice and bob.
fn chat_on_b(
    alice: &mut Client,
    bob: &mut Client,
) -> Result<(String, String)> {
    let code = bob.create_contact_on(B, &named("Chat"))?;
    let bob_chat = bob.snapshot()?.chats.last().unwrap().id.clone();
    let alice_chat = alice.join(&code)?;
    pump(alice, bob)?;
    Ok((alice_chat, bob_chat))
}

#[test]
fn a_chat_on_the_second_gateway_works() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = fixture.client("a")?;
    let mut bob = client(&fixture, &b, "b", true)?;
    let code = bob.create_contact_on(B, &named("Chat"))?;
    let on_a = fixture.shared.requests();
    let on_b = b.shared.requests();
    // A joiner pays nothing, so it needs no access on the gateway.
    let alice_chat = alice.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let bob_chat = bob.snapshot()?.chats[0].id.clone();
    alice.send(alice_chat.clone(), "over b")?;
    pump(&mut alice, &mut bob)?;
    bob.send(bob_chat.clone(), "back")?;
    pump(&mut alice, &mut bob)?;
    let (seen_a, seen_b) = (alice.snapshot()?, bob.snapshot()?);
    assert_eq!(seen_a.chats[0].setup, Setup::Ready);
    assert_eq!(texts(&seen_a, &alice_chat), ["over b", "back"]);
    assert_eq!(texts(&seen_b, &bob_chat), ["over b", "back"]);
    assert_eq!(gateway_of(&seen_a, &alice_chat), b.name());
    assert_eq!(gateway_of(&seen_b, &bob_chat), b.name());
    assert_eq!(fixture.shared.requests(), on_a);
    assert!(b.shared.requests() > on_b);
    Ok(())
}

#[test]
fn one_gateway_down_leaves_the_others_working() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "a", true)?;
    let mut bob = client(&fixture, &b, "b", true)?;
    let code = alice.create_contact_on(0, &named("Chat"))?;
    let bob_a = bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let alice_a = alice.snapshot()?.chats[0].id.clone();
    let mut on_b = Vec::new();
    for _ in 0..3 {
        on_b.push(chat_on_b(&mut alice, &mut bob)?.1);
    }
    b.shared.fault(Fault::Down);
    for id in &on_b {
        bob.send(id.clone(), "lost")?;
    }
    bob.send(bob_a.clone(), "on a")?;
    let before = b.shared.requests();
    let error = bob.sync().unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Unavailable));
    assert!(b.shared.requests() - before <= 1);
    assert!(bob.last_pass_answered(), "gateway a answered in the pass");
    let _ = alice.sync();
    assert_eq!(texts(&alice.snapshot()?, &alice_a), ["on a"]);
    alice.send(alice_a.clone(), "from a")?;
    let _ = alice.sync();
    let _ = bob.sync();
    let seen = bob.snapshot()?;
    assert_eq!(texts(&seen, &bob_a), ["on a", "from a"]);
    assert_eq!(view(&seen, B).problem, Some(Problem::Unavailable));
    assert_eq!(view(&seen, 0).problem, None);
    assert_eq!(view(&seen, B).name, b.name());
    assert_eq!(view(&seen, B).endpoint, b.connection.endpoint);
    assert!(!view(&seen, B).registered);
    assert_eq!(view(&seen, B).halted, None);
    b.shared.fault(Fault::None);
    pump(&mut alice, &mut bob)?;
    assert_eq!(view(&bob.snapshot()?, B).problem, None);
    Ok(())
}

#[test]
fn a_code_of_an_unknown_gateway_joins_with_no_access() -> Result<()> {
    let (fixture, b) = two()?;
    let (mut alice, _bob, _, _) = fixture.pair()?;
    let mut carol = client(&fixture, &b, "c", true)?;
    let before = alice.snapshot()?;
    assert_eq!(before.gateways.len(), 1);
    let code = carol.create_contact_on(B, &named("Chat"))?;
    // The joiner makes no log, so it needs no access to join.
    let id = alice.join(&code)?;
    let after = alice.snapshot()?;
    assert_eq!(after.chats.len(), before.chats.len() + 1);
    assert_eq!(after.gateways.len(), 2);
    assert_eq!(view(&after, B).endpoint, b.connection.endpoint);
    assert_eq!(gateway_of(&after, &id), b.name());
    Ok(())
}

/// Makes the stored state of a closed profile almost 16 MiB, so that the
/// save of one more gateway (even with no tokens) is refused with
/// `ProfileFull`.
fn fill_state(fixture: &Fixture, name: &str) -> Result<()> {
    fixture.edit_state(name, |state| {
        state["gateways"][0]["name"] = "".into();
        let size = serde_json::to_vec(state).unwrap().len();
        let pad = 16 * 1024 * 1024 - size - 50;
        state["gateways"][0]["name"] = "x".repeat(pad).into();
    })
}

#[test]
fn a_refused_save_leaves_no_mailbox_for_the_next_gateway() -> Result<()> {
    let (fixture, b) = two()?;
    let c = fixture.second()?;
    drop(fixture.client("a")?);
    fill_state(&fixture, "a")?;
    let mut alice = fixture.reopen("a")?;
    // The save of the new gateway, before the request, is refused:
    // no voucher is used.
    let error = alice.redeem(&b.voucher()).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::ProfileFull));
    assert_eq!(alice.snapshot()?.gateways.len(), 1);
    // The next gateway gets the same number. Its requests must go to
    // its own server.
    alice.redeem(&c.voucher()).unwrap_err();
    assert_eq!(b.shared.count("redeem"), 0);
    assert_eq!(c.shared.count("redeem"), 0);
    assert_eq!(b.shared.count("token_keys"), 1);
    assert_eq!(c.shared.count("token_keys"), 1);
    Ok(())
}

#[test]
fn a_group_code_of_another_gateway_joins_there() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client_on("b", &b)?;
    let group = bob.create_group("team")?;
    let options = InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    };
    let code = bob.create_invite(group, options)?;
    pump(&mut alice, &mut bob)?;
    let on_a = fixture.shared.requests();
    let id = alice.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let seen = alice.snapshot()?;
    assert_eq!(seen.chats[0].setup, Setup::Ready);
    assert_eq!(gateway_of(&seen, &id), b.name());
    assert_eq!(fixture.shared.requests(), on_a);
    Ok(())
}

#[test]
fn a_reopened_profile_keeps_each_chat_on_its_gateway() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "a", true)?;
    let mut bob = client(&fixture, &b, "b", true)?;
    let code = alice.create_contact_on(0, &named("Chat"))?;
    let bob_a = bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let (alice_b, bob_b) = chat_on_b(&mut alice, &mut bob)?;
    drop((alice, bob));
    let mut alice = fixture.reopen("a")?;
    let mut bob = fixture.reopen("b")?;
    let seen = bob.snapshot()?;
    assert_eq!(gateway_of(&seen, &bob_a), "127.0.0.1");
    assert_eq!(gateway_of(&seen, &bob_b), b.name());
    assert_eq!(seen.gateways.len(), 2);
    assert_eq!(gateway_of(&alice.snapshot()?, &alice_b), b.name());
    let on_a = fixture.shared.appends.lock().unwrap().len();
    let on_b = b.shared.appends.lock().unwrap().len();
    bob.send(bob_b.clone(), "still b")?;
    pump(&mut alice, &mut bob)?;
    assert_eq!(texts(&alice.snapshot()?, &alice_b), ["still b"]);
    assert_eq!(fixture.shared.appends.lock().unwrap().len(), on_a);
    assert!(b.shared.appends.lock().unwrap().len() > on_b);
    Ok(())
}

/// A chat on B goes to a linked device too. The offer names B, and
/// the first gateway never sees a request for a log of B.
#[test]
fn a_chat_on_another_gateway_goes_to_a_linked_device() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "a", true)?;
    let mut bob = client(&fixture, &b, "b", true)?;
    let code = alice.create_contact_on(0, &named("Chat"))?;
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    let alice_a = alice.snapshot()?.chats[0].id.clone();
    let (_, alice_b) = chat_on_b(&mut bob, &mut alice)?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let chats = phone.snapshot()?.chats;
    assert_eq!(chats.len(), 2);
    let mut names: Vec<String> =
        chats.iter().map(|chat| chat.gateway.clone()).collect();
    names.sort();
    assert_eq!(names, ["127.0.0.1".to_owned(), b.name()]);
    assert!(alice.snapshot()?.transfers.is_empty());
    assert!(!fixture.shared.saw_a_log_of(&b.shared));
    // Both chats still work on the device that had them.
    let seen = alice.snapshot()?;
    assert_eq!(gateway_of(&seen, &alice_a), "127.0.0.1");
    assert_eq!(gateway_of(&seen, &alice_b), b.name());
    Ok(())
}

#[test]
fn a_client_learns_the_features_of_a_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("alice")?;
    let features = alice.server_features(0)?;
    let exact: std::collections::BTreeSet<String> = [
        "answers",
        "balance",
        "invite_state",
        "make_right",
        "transfer-v1",
        "watch-v1",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(features, exact);
    alice.server_features(0)?;
    assert_eq!(fixture.shared.count("hello"), 1);
    Ok(())
}

#[test]
fn a_pass_with_each_gateway_down_has_no_answer() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "a", true)?;
    let mut bob = client(&fixture, &b, "b", true)?;
    let code = alice.create_contact_on(0, &named("Chat"))?;
    bob.join(&code)?;
    pump(&mut alice, &mut bob)?;
    bob.sync()?;
    assert!(bob.last_pass_answered());
    fixture.fault(Fault::Down);
    b.shared.fault(Fault::Down);
    assert!(bob.sync().is_err());
    assert!(!bob.last_pass_answered(), "nothing answered");
    Ok(())
}

#[test]
fn a_group_uses_the_explicit_second_server() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "explicit-group", true)?;
    let before = fixture.shared.requests();
    let chat = alice.create_group_on(B, "Second server")?;
    assert_eq!(gateway_of(&alice.snapshot()?, &chat), b.name());
    assert_eq!(fixture.shared.requests(), before);
    Ok(())
}

#[test]
fn received_server_access_allows_a_group_without_a_chat() -> Result<()> {
    let (fixture, b) = two()?;
    drop(fixture.client("server-access")?);
    fixture.edit_state("server-access", |state| {
        state["gateways"][0]["registration"] = serde_json::Value::Null;
        state["gateways"][0]["enrollment"] = serde_json::Value::Null;
        state["gateways"][0]["from_code"] = true.into();
    })?;
    let mut alice = fixture.reopen("server-access")?;
    assert!(!alice.snapshot()?.has_access);
    alice.redeem(&b.voucher())?;
    let snapshot = alice.snapshot()?;
    assert!(snapshot.chats.is_empty());
    assert!(snapshot.has_access);
    assert!(!view(&snapshot, 0).can_create);
    assert!(view(&snapshot, B).can_create);
    let before = fixture.shared.requests();
    let chat = alice.create_group_on(B, "Granted server")?;
    assert_eq!(gateway_of(&alice.snapshot()?, &chat), b.name());
    assert_eq!(fixture.shared.requests(), before);
    Ok(())
}

#[test]
fn implicit_creation_with_two_servers_requires_a_choice() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "ambiguous", true)?;
    let a_before = fixture.shared.requests();
    let b_before = b.shared.requests();
    assert!(alice.create_group("Choose a server").is_err());
    assert!(alice.create_contact(&named("Contact")).is_err());
    assert!(alice.create_invitation(&named("Invitation")).is_err());
    assert_eq!(fixture.shared.requests(), a_before);
    assert_eq!(b.shared.requests(), b_before);
    Ok(())
}

#[test]
fn an_explicit_ineligible_server_never_falls_back() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "no-fallback", false)?;
    let a_before = fixture.shared.requests();
    let b_before = b.shared.requests();
    assert!(alice.create_group_on(B, "No access").is_err());
    assert!(alice.create_group_on(99, "Missing").is_err());
    assert_eq!(fixture.shared.requests(), a_before);
    assert_eq!(b.shared.requests(), b_before);
    Ok(())
}

#[test]
fn reconnect_keeps_other_servers_and_saved_access() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "reconnect", true)?;
    alice.create_group_on(0, "First")?;
    alice.create_group_on(B, "Second")?;
    alice.sync()?;
    let before = alice.snapshot()?;
    let a = view(&before, 0);
    let target = view(&before, B);
    assert!(a.confirmed && target.confirmed);
    let requests = (fixture.shared.requests(), b.shared.requests());
    alice.reconnect_server(target.key)?;
    let after = alice.snapshot()?;
    assert_eq!(view(&after, 0), a);
    let changed = view(&after, B);
    assert!(!changed.confirmed);
    assert_eq!(changed.key, target.key);
    assert_eq!(changed.endpoint, target.endpoint);
    assert_eq!(changed.registered, target.registered);
    assert_eq!(changed.chat_tokens, target.chat_tokens);
    assert_eq!(after.chats.len(), before.chats.len());
    assert_eq!((fixture.shared.requests(), b.shared.requests()), requests);
    assert!(alice
        .reconnect_server(im_core::client::ServerKey([255; 32]))
        .is_err());
    assert_eq!(alice.snapshot()?.gateways, after.gateways);
    alice.sync()?;
    assert!(view(&alice.snapshot()?, B).confirmed);
    Ok(())
}

#[test]
fn server_alias_is_local_persistent_and_does_not_change_routing(
) -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "aliases", true)?;
    let before = view(&alice.snapshot()?, B);
    let requests = (fixture.shared.requests(), b.shared.requests());
    alice.set_gateway_alias(B, Some("  Friends  "))?;
    let named = view(&alice.snapshot()?, B);
    assert_eq!(named.alias.as_deref(), Some("Friends"));
    assert_eq!(named.display_name(), "Friends");
    assert_eq!(
        (named.name, named.endpoint),
        (before.name, before.endpoint)
    );
    assert_eq!((fixture.shared.requests(), b.shared.requests()), requests);
    drop(alice);
    let mut alice = fixture.reopen("aliases")?;
    assert_eq!(
        view(&alice.snapshot()?, B).alias.as_deref(),
        Some("Friends")
    );
    for bad in [
        "bad\nname".to_owned(),
        "x".repeat(65),
        "bad\u{202e}name".to_owned(),
    ] {
        assert!(alice.set_gateway_alias(B, Some(&bad)).is_err());
    }
    assert!(alice.set_gateway_alias(999, Some("Missing")).is_err());
    assert_eq!(
        view(&alice.snapshot()?, B).alias.as_deref(),
        Some("Friends")
    );
    alice.set_gateway_alias(B, Some("  "))?;
    assert!(view(&alice.snapshot()?, B).alias.is_none());
    alice.set_gateway_alias(B, Some("Again"))?;
    alice.set_gateway_alias(B, None)?;
    assert!(view(&alice.snapshot()?, B).alias.is_none());
    let a = fixture.shared.requests();
    alice.create_group_on(B, "Named server")?;
    assert_eq!(fixture.shared.requests(), a);
    Ok(())
}

#[test]
fn the_last_group_server_is_a_local_preference_not_a_core_default(
) -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "last-server", true)?;
    assert_eq!(alice.appearance()?.last_group_server(), None);
    let requests = (fixture.shared.requests(), b.shared.requests());
    alice.remember_group_server(view(&alice.snapshot()?, B).key)?;
    assert_eq!(
        alice.appearance()?.last_group_server(),
        Some(view(&alice.snapshot()?, B).key)
    );
    assert_eq!((fixture.shared.requests(), b.shared.requests()), requests);
    assert!(alice
        .remember_group_server(im_core::client::ServerKey([99; 32]))
        .is_err());
    assert!(alice.create_group("Still choose explicitly").is_err());
    alice.set_appearance(
        None,
        im_core::client::AppearanceField::Background,
        Some(0x123456),
    )?;
    drop(alice);
    let alice = fixture.reopen("last-server")?;
    assert_eq!(
        alice.appearance()?.last_group_server(),
        Some(view(&alice.snapshot()?, B).key)
    );
    Ok(())
}

#[test]
fn an_unused_server_is_removed_locally_with_its_alias_and_last_choice(
) -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "remove-server", true)?;
    alice.set_gateway_alias(B, Some("Unused"))?;
    alice.remember_group_server(view(&alice.snapshot()?, B).key)?;
    assert!(view(&alice.snapshot()?, B).remove_problem.is_none());
    let requests = (fixture.shared.requests(), b.shared.requests());
    alice.remove_gateway(B)?;
    assert_eq!((fixture.shared.requests(), b.shared.requests()), requests);
    assert_eq!(alice.appearance()?.last_group_server(), None);
    assert!(!alice.snapshot()?.gateways.iter().any(|g| g.id == B));
    assert!(alice.remove_gateway(B).is_err());
    assert!(alice.remove_gateway(0).is_err());
    drop(alice);
    let mut alice = fixture.reopen("remove-server")?;
    assert!(!alice.snapshot()?.gateways.iter().any(|g| g.id == B));
    assert_eq!(alice.appearance()?.last_group_server(), None);
    alice.sync()?;
    assert_eq!(b.shared.requests(), requests.1);
    Ok(())
}

#[test]
fn a_server_with_a_chat_or_device_sync_cannot_be_removed() -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "used-server", true)?;
    alice.create_group_on(B, "Keep history")?;
    let before = alice.snapshot()?;
    assert!(view(&before, B).remove_problem.is_some());
    assert!(alice.remove_gateway(B).is_err());
    assert_eq!(alice.snapshot()?.chats.len(), before.chats.len());
    alice.link_device(common::PASSWORD)?;
    let own = alice
        .snapshot()?
        .gateways
        .into_iter()
        .find(|g| g.self_group)
        .unwrap();
    assert!(own.remove_problem.is_some());
    assert!(alice.remove_gateway(own.id).is_err());
    Ok(())
}

#[test]
fn a_removed_server_key_never_selects_a_different_server_after_reopen(
) -> Result<()> {
    let (fixture, b) = two()?;
    let mut alice = client(&fixture, &b, "counter", true)?;
    let removed_key = view(&alice.snapshot()?, B).key;
    alice.remove_server(removed_key)?;
    drop(alice);
    let mut alice = fixture.reopen("counter")?;
    let third = fixture.second()?;
    let mut sender = client(&fixture, &third, "third-owner", true)?;
    let invitation =
        sender.create_contact_on(B, &named("Different server"))?;
    alice.join(&invitation)?;
    let server = alice
        .snapshot()?
        .gateways
        .into_iter()
        .find(|g| g.endpoint == third.connection.endpoint)
        .unwrap();
    assert_ne!(server.key, removed_key);
    assert!(server.alias.is_none());
    let requests = (
        fixture.shared.requests(),
        b.shared.requests(),
        third.shared.requests(),
    );
    assert!(alice
        .create_group_at(removed_key, "Stale selection")
        .is_err());
    let snapshot = alice.snapshot()?;
    assert!(alice.reconnect_server(removed_key).is_err());
    assert_eq!(alice.snapshot()?.gateways, snapshot.gateways);
    assert_eq!(
        (
            fixture.shared.requests(),
            b.shared.requests(),
            third.shared.requests()
        ),
        requests
    );
    Ok(())
}

#[test]
fn legacy_server_aliases_migrate_to_pinned_keys_without_losing_other_names(
) -> Result<()> {
    let (fixture, b) = two()?;
    let alice = client(&fixture, &b, "legacy-aliases", true)?;
    let first = view(&alice.snapshot()?, 0).key;
    let second = view(&alice.snapshot()?, B).key;
    drop(alice);
    {
        let mut vault = im_core::vault::Vault::open(
            &fixture.root.path().join("legacy-aliases"),
            common::PASSWORD,
        )?;
        vault.transaction(|conn| {
            im_core::vault::record_put(
                conn,
                "gateway-aliases-v1",
                &serde_json::json!({"0":"First", "1":"Old onion"}),
            )
        })?;
    }
    let mut alice = fixture.reopen("legacy-aliases")?;
    assert_eq!(
        view(&alice.snapshot()?, B).alias.as_deref(),
        Some("Old onion")
    );
    alice.set_server_alias(second, Some("Friends"))?;
    assert_eq!(
        view(&alice.snapshot()?, 0).alias.as_deref(),
        Some("First")
    );
    drop(alice);
    {
        let mut vault = im_core::vault::Vault::open(
            &fixture.root.path().join("legacy-aliases"),
            common::PASSWORD,
        )?;
        vault.transaction(|conn| {
            let aliases: serde_json::Value =
                im_core::vault::record_get(conn, "server-aliases-v1")?
                    .unwrap();
            assert_eq!(aliases[first.to_string()], "First");
            assert_eq!(aliases[second.to_string()], "Friends");
            assert!(im_core::vault::record_get::<serde_json::Value>(
                conn,
                "gateway-aliases-v1"
            )?
            .is_none());
            Ok(())
        })?;
    }
    let mut alice = fixture.reopen("legacy-aliases")?;
    alice.remove_server(second)?;
    assert_eq!(
        view(&alice.snapshot()?, 0).alias.as_deref(),
        Some("First")
    );
    Ok(())
}
