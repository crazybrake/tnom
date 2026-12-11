//! Chat tokens: the stock, paid logs, refill, and the signed key list.

mod common;

use anyhow::Result;
use common::devices::{once, only_chat, settle};
use common::{advance_server_clock, named, Fault, Fixture};
use im_core::client::{
    AskEnd, AskView, Client, GatewayProblem, InviteOptions, JoinProblem,
    Problem, RedeemProblem, Setup,
};
use im_core::client::{GRANT_LIFE, PERSONAL_LIFE};
use im_core::group::InviteKind;
use im_core::vault::Vault;
use im_server::access::AccessSettings;
use im_wire::AccessRight;
use im_wire::{Operation, Reply};
use serde_json::Value;

const DAY: u64 = 24 * 60 * 60;

/// A profile `a` that has a registration and no enrollment.
fn registered(fixture: &Fixture) -> Result<Client> {
    drop(fixture.client("a")?);
    fixture.register("a")?;
    fixture.reopen("a")
}

fn settings(fixture: &Fixture, settings: AccessSettings) {
    let mut service = fixture.shared.service.lock().unwrap();
    service.set_access_settings(settings);
}

/// The requests of one operation that the service saw, as JSON.
fn seen(fixture: &Fixture, op: &str) -> Vec<Value> {
    let marker = format!("\"op\":\"{op}\"");
    let all = fixture.shared.seen.lock().unwrap();
    all.iter()
        .filter(|request| request.contains(&marker))
        .map(|request| serde_json::from_str(request).unwrap())
        .collect()
}

fn stock(client: &Client) -> usize {
    client.snapshot().unwrap().gateways[0].chat_tokens
}

/// The key IDs of the stock in a closed profile.
fn stock_keys(fixture: &Fixture, name: &str) -> Vec<Value> {
    let state = fixture.read_state(name).unwrap();
    let chat = state["gateways"][0]["chat"].as_array().unwrap();
    chat.iter().map(|token| token["key"].clone()).collect()
}

/// The ID of the current chat key of the service.
fn server_key(fixture: &Fixture) -> Value {
    let mut service = fixture.shared.service.lock().unwrap();
    let response = service.handle(im_wire::Request {
        version: im_wire::PROTOCOL_VERSION,
        request_id: 1,
        operation: Operation::TokenKeys {},
    });
    let im_wire::Outcome::Ok(Reply::TokenKeys { list, .. }) =
        response.outcome
    else {
        panic!("no key list");
    };
    let key = list
        .keys
        .iter()
        .filter(|key| key.kind == im_wire::TokenKind::Chat)
        .max_by_key(|key| key.starts_at)
        .unwrap();
    serde_json::to_value(key.id).unwrap()
}

#[test]
fn a_registered_gateway_pays_a_new_chat_with_a_token() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    let logs = seen(&fixture, "create_log");
    assert_eq!(logs.len(), 1);
    assert!(logs[0]["token"]["key"].is_string());
    assert!(logs[0].get("enrollment").is_none());
    let boxes = seen(&fixture, "create_join_box");
    assert_eq!(boxes.len(), 1);
    assert!(boxes[0].get("token").is_none());
    assert!(boxes[0].get("enrollment").is_none());
    assert_eq!(stock(&client), 49);
    Ok(())
}

#[test]
fn a_lost_create_reply_does_not_spend_twice() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    fixture.fault(Fault::LoseCreateLogReply);
    client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(stock(&client), 50);
    assert!(client.snapshot()?.chats.is_empty());
    client.create_contact(&named("Chat"))?;
    let logs = seen(&fixture, "create_log");
    assert_eq!(logs.len(), 3);
    assert_eq!(logs[0]["token"], logs[1]["token"]);
    assert_ne!(logs[1]["token"], logs[2]["token"]);
    assert_eq!(client.snapshot()?.chats.len(), 1);
    assert_eq!(stock(&client), 48);
    Ok(())
}

#[test]
fn an_empty_budget_stops_new_chats_with_a_clear_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { chat_budget: 1, ..Default::default() },
    );
    let mut client = registered(&fixture)?;
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::ChatLimit));
    assert_eq!(error.to_string(), "Chat limit of this server reached");
    assert!(client.snapshot()?.chats.is_empty());
    assert_eq!(stock(&client), 0);
    let issued = seen(&fixture, "issue").len();
    assert!(issued > 0);
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::ChatLimit));
    assert_eq!(seen(&fixture, "issue").len(), issued);
    assert!(seen(&fixture, "create_log").is_empty());
    Ok(())
}

#[test]
fn the_rest_of_a_budget_is_used_with_smaller_batches() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { chat_budget: 31, ..Default::default() },
    );
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    let sizes: Vec<usize> = seen(&fixture, "issue")
        .iter()
        .map(|request| request["blinded"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, [50, 25]);
    // the refill gave 25 tokens, and the chat spent one
    assert_eq!(stock(&client), 24);
    Ok(())
}

#[test]
fn the_client_uses_the_batch_size_of_the_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { batch_size: 20, ..Default::default() },
    );
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    let issues = seen(&fixture, "issue");
    assert_eq!(issues[0]["blinded"].as_array().unwrap().len(), 20);
    assert_eq!(stock(&client), 19);
    Ok(())
}

#[test]
fn the_stock_refills_under_ten() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    drop(client);
    fixture.edit_state("a", |state| {
        let chat = state["gateways"][0]["chat"].as_array_mut().unwrap();
        chat.truncate(9);
    })?;
    let mut client = fixture.reopen("a")?;
    assert_eq!(stock(&client), 9);
    client.create_contact(&named("Chat"))?;
    assert_eq!(seen(&fixture, "issue").len(), 2);
    assert_eq!(stock(&client), 58);
    Ok(())
}

#[test]
fn tokens_of_an_old_key_are_exchanged() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    drop(client);
    let before = stock_keys(&fixture, "a");
    assert_eq!(before.len(), 49);
    let mut client = fixture.reopen("a")?;
    advance_server_clock(30 * DAY + 10);
    Client::advance_clock(30 * DAY + 10);
    client.sync()?;
    assert_eq!(stock(&client), 49);
    assert_eq!(seen(&fixture, "exchange").len(), 1);
    drop(client);
    let current = server_key(&fixture);
    assert_ne!(current, before[0]);
    assert!(stock_keys(&fixture, "a").iter().all(|key| *key == current));
    Ok(())
}

#[test]
fn tokens_of_a_rotated_key_are_dropped_and_issued_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    fixture.shared.service.lock().unwrap().rotate_token_keys()?;
    client.create_contact(&named("Chat"))?;
    assert_eq!(client.snapshot()?.chats.len(), 2);
    assert_eq!(seen(&fixture, "issue").len(), 2);
    // the old token got `expired`: three log requests in all
    assert_eq!(seen(&fixture, "create_log").len(), 3);
    assert_eq!(stock(&client), 49);
    drop(client);
    let current = server_key(&fixture);
    assert!(stock_keys(&fixture, "a").iter().all(|key| *key == current));
    Ok(())
}

fn refused_with_no_issue(
    fixture: &Fixture,
    change: fn(&mut Reply),
) -> Result<()> {
    drop(fixture.client("a")?);
    fixture.register("a")?;
    let mut client = fixture.reopen_tampered("a", change)?;
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoAccess));
    assert_eq!(
        client.snapshot()?.gateways[0].halted,
        Some(GatewayProblem::BadKey)
    );
    assert!(seen(fixture, "issue").is_empty());
    assert!(seen(fixture, "create_log").is_empty());
    assert_eq!(stock(&client), 0);
    assert!(client.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_key_that_does_not_hash_to_its_id_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    refused_with_no_issue(&fixture, |reply| {
        if let Reply::TokenKeys { publics, .. } = reply {
            publics.swap(0, 1);
        }
    })
}

#[test]
fn a_list_with_a_bad_signature_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    refused_with_no_issue(&fixture, |reply| {
        if let Reply::TokenKeys { list, .. } = reply {
            list.counter += 1;
        }
    })
}

#[test]
fn an_enrolled_profile_has_access_before_its_self_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    let snapshot = client.snapshot()?;
    assert!(!snapshot.has_self);
    assert!(snapshot.has_access);
    client.create_contact(&named("Chat"))?;
    Ok(())
}

#[test]
fn a_gateway_with_only_enrollment_still_works() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    client.create_contact(&named("Chat"))?;
    let logs = seen(&fixture, "create_log");
    assert_eq!(logs.len(), 1);
    assert!(logs[0]["enrollment"].is_string());
    assert!(logs[0].get("token").is_none());
    assert_eq!(seen(&fixture, "create_join_box").len(), 1);
    assert!(seen(&fixture, "issue").is_empty());
    assert!(seen(&fixture, "token_keys").is_empty());
    assert_eq!(stock(&client), 0);
    Ok(())
}

#[test]
fn a_linked_device_invites_to_a_group_that_a_token_paid() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    alice.set_link_pause(std::time::Duration::ZERO);
    alice.create_group("Club")?;
    // the link reply gives the registration: the phone has no other
    // secret, and the log of the group is paid by a token
    let code = alice.link_device(common::PASSWORD)?;
    let vault =
        Vault::create(&fixture.root.path().join("a2"), common::PASSWORD)?;
    let (mut phone, _) = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    alice.sync()?;
    alice.confirm_link(true)?;
    settle(&mut [&mut alice, &mut phone])?;
    let chat = only_chat(&phone)?;
    drop(phone);
    let state = fixture.read_state("a2")?;
    assert!(state["gateways"][0]["registration"].is_string());
    assert!(state["gateways"][0]["enrollment"].is_null());
    let mut phone = fixture.reopen("a2")?;
    let code = phone.create_invite(chat, once())?;
    assert!(!code.is_empty());
    // a token paid each log, and no enrollment was sent
    let logs = seen(&fixture, "create_log");
    assert!(!logs.is_empty());
    assert!(logs.iter().all(|log| log["token"]["key"].is_string()));
    assert!(logs.iter().all(|log| log.get("enrollment").is_none()));
    Ok(())
}

fn redeem_problem(error: &anyhow::Error) -> Option<RedeemProblem> {
    error.downcast_ref::<RedeemProblem>().copied()
}

fn texts(client: &Client, chat: &str) -> Vec<String> {
    let snapshot = client.snapshot().unwrap();
    let chat = snapshot.chats.iter().find(|c| c.id == chat).unwrap();
    let mut texts: Vec<String> =
        chat.messages.iter().map(|m| m.text.clone()).collect();
    texts.sort();
    texts
}

#[test]
fn a_voucher_makes_a_profile_that_can_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    let bob_chat = bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let alice_chat = alice.snapshot()?.chats[0].id.clone();
    alice.send(alice_chat.clone(), "hello")?;
    bob.send(bob_chat.clone(), "hi")?;
    common::pump(&mut alice, &mut bob)?;
    assert_eq!(texts(&bob, &bob_chat), ["hello", "hi"]);
    assert_eq!(texts(&alice, &alice_chat), ["hello", "hi"]);
    assert!(alice.snapshot()?.gateways[0].registered);
    assert!(bob.snapshot()?.gateways[0].registered);
    let all = fixture.shared.seen.lock().unwrap();
    assert!(all
        .iter()
        .any(|request| request.contains("\"op\":\"redeem\"")));
    assert!(all.iter().all(|request| !request.contains("enrollment")));
    Ok(())
}

#[test]
fn a_used_voucher_leaves_no_registration() -> Result<()> {
    let fixture = Fixture::new()?;
    let code = fixture.voucher();
    drop(fixture.client_from_voucher("a", &code)?);
    // a new profile: no registration, not a profile
    let error = fixture.client_from_voucher("b", &code).err().unwrap();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Used));
    let vault =
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    drop(vault);
    // a profile with an enrollment: no registration, no stock
    let mut enrolled = fixture.client("c")?;
    let error = enrolled.redeem(&code).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Used));
    let state = enrolled.snapshot()?;
    assert!(!state.gateways[0].registered);
    assert_eq!(stock(&enrolled), 0);
    drop(enrolled);
    let state = fixture.read_state("c")?;
    assert!(state["gateways"][0]["registration"].is_null());
    assert_eq!(state["gateways"].as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn a_full_day_shows_try_again_tomorrow() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { daily_registrations: 1, ..Default::default() },
    );
    drop(fixture.voucher_client("a")?);
    let code = fixture.voucher();
    let error = fixture.client_from_voucher("b", &code).err().unwrap();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Full));
    assert_eq!(
        error.to_string(),
        "This server takes no new people today; try again tomorrow"
    );
    advance_server_clock(DAY + 10);
    let client = fixture.client_from_voucher("b2", &code)?;
    assert!(client.snapshot()?.gateways[0].registered);
    Ok(())
}

#[test]
fn the_self_group_costs_no_chat_token_of_the_batch() -> Result<()> {
    let fixture = Fixture::new()?;
    let client = fixture.voucher_client("a")?;
    assert!(!client.snapshot()?.devices.is_empty());
    assert_eq!(stock(&client), 50);
    assert_eq!(seen(&fixture, "create_log").len(), 1);
    let redeems = seen(&fixture, "redeem");
    assert_eq!(redeems[0]["blinded"].as_array().unwrap().len(), 51);
    Ok(())
}

#[test]
fn a_second_redeem_on_one_gateway_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.voucher_client("a")?;
    let second = fixture.voucher();
    let error = client.redeem(&second).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Registered));
    assert_eq!(
        error.to_string(),
        "You already have access to this server"
    );
    assert_eq!(seen(&fixture, "redeem").len(), 1);
    assert_eq!(stock(&client), 50);
    // the second voucher is not spent
    let other = fixture.client_from_voucher("b", &second)?;
    assert!(other.snapshot()?.gateways[0].registered);
    Ok(())
}

#[test]
fn an_enrolled_profile_gets_a_registration_by_a_voucher() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    assert!(!client.snapshot()?.gateways[0].registered);
    let id = client.redeem(&fixture.voucher())?;
    assert_eq!(id, 0);
    assert!(client.snapshot()?.gateways[0].registered);
    client.create_contact(&named("Chat"))?;
    let logs = seen(&fixture, "create_log");
    assert_eq!(logs.len(), 2);
    for log in &logs {
        assert!(log["token"]["key"].is_string());
        assert!(log.get("enrollment").is_none());
    }
    assert_eq!(stock(&client), 49);
    Ok(())
}

#[test]
fn a_damaged_code_is_invalid() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    let error = client.redeem("imv1:damaged").unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Invalid));
    assert!(seen(&fixture, "redeem").is_empty());
    Ok(())
}

/// The key list of the service with another invite key, signed by the
/// service: what a gateway shows to one person and not to another.
fn other_invite_key(
    fixture: &Fixture,
) -> impl Fn(&mut Reply) + Send + Sync + 'static {
    let shared = fixture.shared.clone();
    let other =
        im_token::IssuerKey::generate(&mut rand::rngs::OsRng).public();
    move |reply| {
        let Reply::TokenKeys { list, publics, .. } = reply else {
            return;
        };
        let at = list
            .keys
            .iter()
            .position(|key| key.kind == im_wire::TokenKind::Invite)
            .unwrap();
        let mut keys = list.keys.clone();
        keys[at].id = other.id();
        publics[at] = other.clone();
        *list = shared.sign_key_list(list.counter, keys);
    }
}

/// The code of a new voucher of gateway `b`.
fn voucher_of(b: &common::Service) -> String {
    let right = b.shared.service.lock().unwrap().add_voucher().unwrap();
    im_wire::voucher::VoucherCode {
        endpoint: b.connection.endpoint.clone(),
        pin: b.connection.pin.clone(),
        right,
    }
    .encode()
    .to_string()
}

/// Alice and bob with a chat; bob's first gateway shows other keys.
fn split_pair(
    fixture: &Fixture,
    b: &common::Service,
) -> Result<(Client, Client, String, String)> {
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture
        .voucher_client_replacing("b", other_invite_key(fixture))?;
    assert_eq!(bob.redeem(&voucher_of(b))?, 1);
    let code = alice.create_contact(&named("Chat"))?;
    let bob_chat = bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let alice_chat = alice.snapshot()?.chats[0].id.clone();
    alice.send(alice_chat.clone(), "look")?;
    common::pump(&mut alice, &mut bob)?;
    Ok((alice, bob, alice_chat, bob_chat))
}

#[test]
fn peers_tell_their_list_in_the_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    drop((alice, bob));
    for name in ["a", "b"] {
        let state = fixture.read_state(name)?;
        let gateway = &state["gateways"][0];
        let counter = gateway["list"]["counter"].as_u64().unwrap();
        assert!(counter > 0);
        assert!(gateway["halted"].is_null());
        let chats = state["chats"].as_array().unwrap();
        let sent: Vec<u64> = chats
            .iter()
            .filter_map(|chat| chat["keys_sent"].as_u64())
            .collect();
        assert_eq!(sent.len(), chats.len());
        assert!(sent.contains(&counter));
        assert!(sent.iter().all(|sent| *sent == counter || *sent == 0));
    }
    Ok(())
}

#[test]
fn a_split_key_halts_only_its_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let b = fixture.second()?;
    let (mut alice, mut bob, alice_chat, bob_chat) =
        split_pair(&fixture, &b)?;
    let view = bob.snapshot()?;
    assert_eq!(view.gateways[0].halted, Some(GatewayProblem::KeySplit));
    assert_eq!(view.gateways[0].halted_chat, Some(bob_chat.clone()));
    assert_eq!(view.gateways[1].halted, None);
    let error = bob.create_contact_on(0, &named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoAccess));
    // reads and sends go on
    bob.send(bob_chat.clone(), "still here")?;
    common::pump(&mut alice, &mut bob)?;
    assert_eq!(texts(&alice, &alice_chat), ["look", "still here"]);
    // another gateway works
    assert!(!bob.create_contact_on(1, &named("Chat"))?.is_empty());
    // bob told his list too, so alice finds the split as well
    assert_eq!(
        alice.snapshot()?.gateways[0].halted,
        Some(GatewayProblem::KeySplit)
    );
    drop((alice, bob));
    let state = fixture.read_state("b")?;
    assert_eq!(
        state["gateways"][0]["halted"]["lists"].as_array().unwrap().len(),
        2
    );
    assert!(state["gateways"][1]["halted"].is_null());
    Ok(())
}

#[test]
fn a_person_can_resume_a_halted_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let b = fixture.second()?;
    let (_alice, mut bob, _, _) = split_pair(&fixture, &b)?;
    assert!(bob.create_contact_on(0, &named("Chat")).is_err());
    bob.resume_gateway(0)?;
    assert_eq!(bob.snapshot()?.gateways[0].halted, None);
    assert!(!bob.create_contact_on(0, &named("Chat"))?.is_empty());
    Ok(())
}

#[test]
fn a_turnover_makes_a_new_keys_record() -> Result<()> {
    // An emergency turnover raises the counter with no change of the
    // clock, so bob's own refresh is not due: only the record of alice
    // can make him read the list.
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    drop((alice, bob));
    let before = fixture.read_state("a")?["gateways"][0]["list"]
        ["counter"]
        .as_u64()
        .unwrap();
    let mut alice = fixture.reopen("a")?;
    let mut bob = fixture.reopen("b")?;
    fixture.shared.service.lock().unwrap().rotate_token_keys()?;
    // her payment fails on the old key, so she reads the new list
    alice.create_contact(&named("Chat"))?;
    alice.sync()?;
    let asked = seen(&fixture, "token_keys").len();
    bob.sync()?;
    assert_eq!(seen(&fixture, "token_keys").len(), asked + 1);
    drop((alice, bob));
    let mut counters = Vec::new();
    for name in ["a", "b"] {
        let state = fixture.read_state(name)?;
        let gateway = &state["gateways"][0];
        let counter = gateway["list"]["counter"].as_u64().unwrap();
        assert!(counter > before);
        assert!(gateway["halted"].is_null());
        assert!(gateway["told"].is_null());
        if name == "a" {
            let chats = state["chats"].as_array().unwrap();
            assert!(chats.iter().any(|chat| chat["keys_sent"] == counter));
        }
        counters.push(counter);
    }
    assert_eq!(counters[0], counters[1]);
    Ok(())
}

/// The log of the only chat of a closed profile, as JSON.
fn log_of(fixture: &Fixture, name: &str) -> Value {
    fixture.read_state(name).unwrap()["chats"][0]["log"].clone()
}

/// Whether the service still takes the read token of `log`.
fn log_is_read(fixture: &Fixture, log: &Value) -> bool {
    let mut service = fixture.shared.service.lock().unwrap();
    let response = service.handle(im_wire::Request {
        version: im_wire::PROTOCOL_VERSION,
        request_id: 1,
        operation: Operation::Fetch {
            log: serde_json::from_value(log["log"].clone()).unwrap(),
            read: serde_json::from_value(log["read"].clone()).unwrap(),
            after: 0,
            limit: 10,
        },
    });
    matches!(response.outcome, im_wire::Outcome::Ok(_))
}

fn first_chat(client: &Client) -> String {
    client.snapshot().unwrap().chats[0].id.clone()
}

#[test]
fn deleting_an_unused_contact_gives_the_token_back() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    assert_eq!(stock(&client), 49);
    drop(client);
    let log = log_of(&fixture, "a");
    let mut client = fixture.reopen("a")?;
    assert!(log_is_read(&fixture, &log));
    client.leave(first_chat(&client))?;
    assert!(client.snapshot()?.chats.is_empty());
    assert_eq!(stock(&client), 50);
    assert_eq!(seen(&fixture, "delete_log").len(), 1);
    assert!(!log_is_read(&fixture, &log));
    // the new token pays a new log
    client.create_contact(&named("Chat"))?;
    assert_eq!(stock(&client), 49);
    Ok(())
}

#[test]
fn deleting_a_chat_after_the_peer_left_refunds() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    let bob_chat = bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let chat = first_chat(&alice);
    // the peer is still here: the log lives on
    assert_eq!(stock(&alice), 49);
    bob.leave(bob_chat)?;
    common::pump(&mut alice, &mut bob)?;
    alice.leave(chat)?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(stock(&alice), 50);
    assert_eq!(seen(&fixture, "delete_log").len(), 1);
    Ok(())
}

#[test]
fn a_delete_here_sends_nothing_to_the_server() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    let bob_chat = bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let chat = first_chat(&alice);
    bob.leave(bob_chat)?;
    common::pump(&mut alice, &mut bob)?;
    fixture.fault(Fault::Down);
    let before = fixture.shared.requests();
    alice.delete_here(chat)?;
    // a server that does not answer gets no refund and no flush, so the
    // delete does not wait for its timeouts.
    assert_eq!(fixture.shared.requests(), before);
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn deleting_a_chat_while_the_peer_reads_refunds_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, alice_chat, _) = {
        let mut alice = registered(&fixture)?;
        let mut bob = fixture.client("b")?;
        let code = alice.create_contact(&named("Chat"))?;
        let bob_chat = bob.join(&code)?;
        common::pump(&mut alice, &mut bob)?;
        let chat = first_chat(&alice);
        (alice, bob, chat, bob_chat)
    };
    alice.leave(alice_chat)?;
    common::pump(&mut alice, &mut bob)?;
    assert_eq!(stock(&alice), 49);
    assert!(seen(&fixture, "delete_log").is_empty());
    Ok(())
}

#[test]
fn leaving_a_live_group_keeps_the_log_and_refunds_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    let mut bob = fixture.client("b")?;
    let group = alice.create_group("Club")?;
    let code = alice.create_invite(group.clone(), once())?;
    bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let view = alice.snapshot()?;
    let members = &view.chats[0].members;
    let bob_id = members.iter().find(|m| !m.own).unwrap().id.clone();
    alice.set_role(group.clone(), &bob_id, im_core::group::Role::Owner)?;
    common::pump(&mut alice, &mut bob)?;
    let before = stock(&alice);
    alice.leave(group)?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(stock(&alice), before);
    assert!(seen(&fixture, "delete_log").is_empty());
    Ok(())
}

#[test]
fn deleting_a_group_with_no_other_member_refunds() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    let group = alice.create_group("Club")?;
    let before = stock(&alice);
    alice.leave(group)?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(stock(&alice), before + 1);
    assert_eq!(seen(&fixture, "delete_log").len(), 1);
    Ok(())
}

#[test]
fn a_chat_paid_by_enrollment_is_deleted_with_no_refund() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    client.create_contact(&named("Chat"))?;
    client.leave(first_chat(&client))?;
    assert!(client.snapshot()?.chats.is_empty());
    assert!(seen(&fixture, "delete_log").is_empty());
    Ok(())
}

#[test]
fn a_failed_refund_still_deletes_the_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    fixture.fault(Fault::DeleteLogUnavailable);
    client.leave(first_chat(&client))?;
    assert!(client.snapshot()?.chats.is_empty());
    assert_eq!(seen(&fixture, "delete_log").len(), 1);
    // no token came back
    assert_eq!(stock(&client), 49);
    Ok(())
}

#[test]
fn a_halted_gateway_gives_no_refund() -> Result<()> {
    let fixture = Fixture::new()?;
    let b = fixture.second()?;
    let (mut alice, mut bob, alice_chat, bob_chat) =
        split_pair(&fixture, &b)?;
    assert!(alice.snapshot()?.gateways[0].halted.is_some());
    bob.leave(bob_chat)?;
    common::pump(&mut alice, &mut bob)?;
    // the refund would run: the peer left, and alice has a registration
    let view = alice.snapshot()?;
    assert_eq!(view.chats[0].problem, Some(Problem::PeerLeft));
    assert!(view.gateways[0].registered);
    let before = stock(&alice);
    alice.leave(alice_chat)?;
    assert!(alice.snapshot()?.chats.is_empty());
    assert_eq!(stock(&alice), before);
    assert!(seen(&fixture, "delete_log").is_empty());
    Ok(())
}

#[test]
fn a_used_direct_code_costs_no_token() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let code = bob.create_contact(&named("Chat"))?;
    carol.join(&code)?;
    // The creator answers one request and closes the box of the code.
    common::pump(&mut bob, &mut carol)?;
    let mut alice = registered(&fixture)?;
    let logs = seen(&fixture, "create_log").len();
    let error = alice.join(&code).unwrap_err();
    assert_eq!(
        error.downcast_ref::<JoinProblem>().copied(),
        Some(JoinProblem::Used)
    );
    // The joiner makes no log, so no token is spent and nothing is
    // taken back.
    assert_eq!(seen(&fixture, "create_log").len(), logs);
    assert!(seen(&fixture, "delete_log").is_empty());
    assert_eq!(stock(&alice), 0);
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn an_unavailable_join_box_costs_no_place() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = registered(&fixture)?;
    fixture.fault(Fault::CreateJoinBoxUnavailable);
    alice.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(stock(&alice), 50);
    assert_eq!(seen(&fixture, "delete_log").len(), 1);
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

/// The stored chat tokens of a closed profile, as JSON.
fn stored_stock(fixture: &Fixture, name: &str) -> Vec<Value> {
    let state = fixture.read_state(name).unwrap();
    state["gateways"][0]["chat"].as_array().unwrap().clone()
}

#[test]
fn an_unavailable_create_keeps_the_token() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    fixture.fault(Fault::CreateLogUnavailable);
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Unavailable));
    assert_eq!(stock(&client), 50);
    fixture.fault(Fault::None);
    client.create_contact(&named("Chat"))?;
    // one token paid the one chat
    assert_eq!(stock(&client), 49);
    Ok(())
}

#[test]
fn an_exchange_with_one_spent_token_keeps_the_rest() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    drop(client);
    // put the token that the server spent back in the stock
    let spent = seen(&fixture, "create_log")[0]["token"].clone();
    fixture.edit_state("a", |state| {
        let chat = state["gateways"][0]["chat"].as_array_mut().unwrap();
        chat.insert(0, spent);
    })?;
    assert_eq!(stored_stock(&fixture, "a").len(), 50);
    let mut client = fixture.reopen("a")?;
    advance_server_clock(30 * DAY + 10);
    Client::advance_clock(30 * DAY + 10);
    client.sync()?;
    // the whole batch failed, then each token alone: 49 are exchanged
    assert_eq!(stock(&client), 49);
    assert!(seen(&fixture, "exchange").len() > 2);
    drop(client);
    let current = server_key(&fixture);
    assert!(stock_keys(&fixture, "a").iter().all(|key| *key == current));
    Ok(())
}

#[test]
fn four_dead_tokens_end_a_new_chat_with_a_clear_problem() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    for _ in 0..4 {
        client.create_contact(&named("Chat"))?;
    }
    drop(client);
    let spent: Vec<Value> = seen(&fixture, "create_log")
        .iter()
        .map(|request| request["token"].clone())
        .collect();
    fixture.edit_state("a", |state| {
        let chat = state["gateways"][0]["chat"].as_array_mut().unwrap();
        for token in spent {
            chat.insert(0, token);
        }
    })?;
    let mut client = fixture.reopen("a")?;
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Invalid));
    assert_eq!(client.snapshot()?.chats.len(), 4);
    assert_eq!(stock(&client), 46);
    Ok(())
}

#[test]
fn a_failed_refill_leaves_a_small_stock_in_use() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = registered(&fixture)?;
    client.create_contact(&named("Chat"))?;
    drop(client);
    fixture.edit_state("a", |state| {
        let chat = state["gateways"][0]["chat"].as_array_mut().unwrap();
        chat.truncate(9);
    })?;
    let mut client = fixture.reopen("a")?;
    fixture.fault(Fault::IssueUnavailable);
    client.create_contact(&named("Chat"))?;
    assert_eq!(stock(&client), 8);
    // with no stock the error of the refill is the error of the chat
    drop(client);
    fixture.edit_state("a", |state| {
        state["gateways"][0]["chat"] = Value::Array(Vec::new());
    })?;
    let mut client = fixture.reopen("a")?;
    let error = client.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Unavailable));
    Ok(())
}

#[test]
fn a_lost_redeem_reply_says_to_try_the_same_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    let code = fixture.voucher();
    fixture.fault(Fault::LoseRedeemReply);
    let error = client.redeem(&code).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Lost));
    assert!(error.to_string().contains("same code"));
    assert!(!error.to_string().contains("was used"));
    assert!(!client.snapshot()?.gateways[0].registered);
    Ok(())
}

/// Starts a profile from `code` in the vault `name`, which may exist.
fn start_from(
    fixture: &Fixture,
    name: &str,
    code: &str,
) -> Result<Client> {
    let path = fixture.root.path().join(name);
    let vault = if path.exists() {
        Vault::open(&path, common::PASSWORD)?
    } else {
        Vault::create(&path, common::PASSWORD)?
    };
    Client::initialize_with_voucher(vault, fixture.connector(), code)
}

#[test]
fn a_lost_redeem_reply_keeps_the_voucher_at_first_start() -> Result<()> {
    let fixture = Fixture::new()?;
    let code = fixture.voucher();
    fixture.fault(Fault::LoseRedeemReply);
    let error = start_from(&fixture, "a", &code).err().unwrap();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Lost));
    let vault =
        Vault::open(&fixture.root.path().join("a"), common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    drop(vault);
    fixture.fault(Fault::None);
    let mut client = start_from(&fixture, "a", &code)?;
    assert!(client.snapshot()?.gateways[0].registered);
    assert!(stock(&client) > 0);
    client.create_contact(&named("Chat"))?;
    assert_eq!(seen(&fixture, "redeem").len(), 1);
    assert_eq!(seen(&fixture, "issue").len(), 1);
    Ok(())
}

#[test]
fn a_lost_redeem_reply_keeps_the_voucher_of_a_profile() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    let code = fixture.voucher();
    fixture.fault(Fault::LoseRedeemReply);
    let error = client.redeem(&code).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Lost));
    // the crash case: nothing of the client stays in memory
    drop(client);
    fixture.fault(Fault::None);
    let mut client = fixture.reopen("a")?;
    assert!(!client.snapshot()?.gateways[0].registered);
    client.redeem(&code)?;
    assert!(client.snapshot()?.gateways[0].registered);
    assert!(stock(&client) > 0);
    assert_eq!(seen(&fixture, "redeem").len(), 1);
    Ok(())
}

#[test]
fn a_pending_registration_is_taken_before_a_new_voucher_is_used(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut client = fixture.client("a")?;
    fixture.fault(Fault::LoseRedeemReply);
    let first = fixture.voucher();
    let error = client.redeem(&first).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Lost));
    fixture.fault(Fault::None);
    let second = fixture.voucher();
    client.redeem(&second)?;
    assert!(client.snapshot()?.gateways[0].registered);
    assert_eq!(seen(&fixture, "redeem").len(), 1);
    // the second voucher is not used
    let other = fixture.client_from_voucher("b", &second)?;
    assert!(other.snapshot()?.gateways[0].registered);
    Ok(())
}

/// The stored gateway 0 of a closed profile has no sign of a redeem.
fn assert_no_pending(fixture: &Fixture, name: &str) {
    let state = fixture.read_state(name).unwrap();
    let gateway = &state["gateways"][0];
    assert!(gateway["pending"].is_null());
    assert!(gateway["registration"].is_null());
}

#[test]
fn a_refused_voucher_leaves_no_pending_secret() -> Result<()> {
    let fixture = Fixture::new()?;
    let used = fixture.voucher();
    drop(fixture.client_from_voucher("a", &used)?);
    let unknown = im_wire::voucher::VoucherCode {
        endpoint: fixture.connection().endpoint,
        pin: fixture.connection().pin,
        right: im_wire::Fixed([9; 32]),
    }
    .encode();
    for (name, code, problem) in [
        ("b", &used, RedeemProblem::Used),
        ("c", &unknown, RedeemProblem::Invalid),
    ] {
        let error = start_from(&fixture, name, code).err().unwrap();
        assert_eq!(redeem_problem(&error), Some(problem));
        assert_no_pending(&fixture, name);
        let vault = Vault::open(
            &fixture.root.path().join(name),
            common::PASSWORD,
        )?;
        assert!(Client::connection(&vault)?.is_none());
    }
    for (name, code, problem) in [
        ("d", &used, RedeemProblem::Used),
        ("e", &unknown, RedeemProblem::Invalid),
    ] {
        let mut client = fixture.client(name)?;
        let error = client.redeem(code).unwrap_err();
        assert_eq!(redeem_problem(&error), Some(problem));
        drop(client);
        assert_no_pending(&fixture, name);
    }
    Ok(())
}

#[test]
fn a_lost_redeem_reply_with_no_budget_left_keeps_the_registration(
) -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { chat_budget: 50, ..Default::default() },
    );
    let mut client = fixture.client("a")?;
    let code = fixture.voucher();
    fixture.fault(Fault::LoseRedeemReply);
    let error = client.redeem(&code).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Lost));
    fixture.fault(Fault::None);
    // the first batch used the whole budget: the probe gets `Quota`
    client.redeem(&code)?;
    assert!(client.snapshot()?.gateways[0].registered);
    assert_eq!(stock(&client), 0);
    drop(client);
    let state = fixture.read_state("a")?;
    assert!(state["gateways"][0]["pending"].is_null());
    assert!(state["gateways"][0]["registration"].is_string());
    Ok(())
}

#[test]
fn a_lost_join_post_reply_leaves_no_log_to_take_back() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    fixture.fault(Fault::LosePostReply);
    assert!(bob.join(&code).is_err());
    fixture.fault(Fault::None);
    // the joiner made no log, so there is none to take back
    assert!(seen(&fixture, "delete_log").is_empty());
    common::pump(&mut alice, &mut bob)?;
    let chat = &alice.snapshot()?.chats[0];
    assert_eq!(chat.problem, None);
    Ok(())
}

/// A mailbox that tells how many chats the stored profile has when a
/// `DeleteLog` arrives.
struct Probe {
    inner: Box<dyn im_core::mailbox::Mailbox>,
    path: std::path::PathBuf,
    chats: std::sync::Arc<std::sync::Mutex<Vec<usize>>>,
}

impl im_core::mailbox::Mailbox for Probe {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        if matches!(operation, Operation::DeleteLog { .. }) {
            let mut vault =
                Vault::open_read_only(&self.path, common::PASSWORD)?;
            let state: Value = vault.transaction(|conn| {
                Ok(im_core::vault::record_get(conn, "client-state-v2")?
                    .unwrap())
            })?;
            let count = state["chats"].as_array().unwrap().len();
            self.chats.lock().unwrap().push(count);
        }
        self.inner.request(operation)
    }
}

#[test]
fn the_chat_is_deleted_before_the_refund_request() -> Result<()> {
    let fixture = Fixture::new()?;
    drop(registered(&fixture)?);
    let path = fixture.root.path().join("a");
    let chats = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut inner = fixture.connector();
    let probe = chats.clone();
    let connector = move |connection: &im_core::client::ConnectionInfo| {
        Ok(Box::new(Probe {
            inner: inner.connect(connection)?,
            path: path.clone(),
            chats: probe.clone(),
        }) as Box<dyn im_core::mailbox::Mailbox>)
    };
    let mut client = Client::open(
        Vault::open(&fixture.root.path().join("a"), common::PASSWORD)?,
        Box::new(connector),
    )?;
    client.create_contact(&named("Chat"))?;
    client.leave(first_chat(&client))?;
    assert_eq!(*chats.lock().unwrap(), [0]);
    assert_eq!(stock(&client), 50);
    Ok(())
}

const NO_ACCESS: &str =
    "You have no access to this server. Ask a member for access.";

/// Starts a profile from `code` in the new vault `name`.
fn from_code(
    fixture: &Fixture,
    name: &str,
    code: &str,
) -> Result<(Client, String)> {
    let vault =
        Vault::create(&fixture.root.path().join(name), common::PASSWORD)?;
    Client::initialize_from_code(vault, fixture.connector(), code)
}

fn assert_no_access(error: &anyhow::Error) {
    assert_eq!(Problem::from_error(error), Some(Problem::NoAccess));
    assert_eq!(error.to_string(), NO_ACCESS);
}

fn invite(kind: InviteKind, uses: u32, approval: bool) -> InviteOptions {
    InviteOptions { kind, uses, days: 7, approval }
}

fn setup_of(client: &Client, id: &str) -> Setup {
    client
        .snapshot()
        .unwrap()
        .chats
        .into_iter()
        .find(|chat| chat.id == id)
        .unwrap()
        .setup
}

#[test]
fn a_profile_starts_from_a_group_link_alone() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let group = alice.create_group("Team")?;
    let code = alice
        .create_invite(group.clone(), invite(InviteKind::Link, 3, true))?;
    let logs = fixture.shared.count("create_log");
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    alice.approve(group, 1)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    // the joiner made no log, and holds no secret
    assert_eq!(fixture.shared.count("create_log"), logs);
    let snapshot = bob.snapshot()?;
    assert!(!snapshot.has_self);
    assert!(!snapshot.has_access);
    assert!(!snapshot.chats[0].can_create);
    assert!(snapshot.devices.is_empty());
    assert!(!snapshot.gateways[0].registered);
    drop(bob);
    let state = fixture.read_state("b")?;
    assert!(state["gateways"][0]["registration"].is_null());
    assert!(state["gateways"][0]["enrollment"].is_null());
    assert!(state["own"].is_null());
    // the profile opens as a profile, not as an empty client
    let vault =
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_some());
    drop(vault);
    // each action that makes a log is refused with one text
    let mut bob = fixture.reopen("b")?;
    assert_no_access(&bob.create_contact(&named("Chat")).unwrap_err());
    assert_no_access(&bob.create_group("Mine").unwrap_err());
    assert_no_access(&bob.link_device(common::PASSWORD).unwrap_err());
    assert_eq!(fixture.shared.count("create_log"), logs);
    // the group works
    bob.send(chat.clone(), "hi")?;
    settle(&mut [&mut alice, &mut bob])?;
    Ok(())
}

#[test]
fn a_profile_starts_from_a_contact_code_alone() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let logs = fixture.shared.count("create_log");
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    let a_chat = only_chat(&alice)?;
    bob.send(chat.clone(), "hi")?;
    settle(&mut [&mut alice, &mut bob])?;
    assert!(common::devices::texts(&alice, &a_chat)?
        .contains(&("hi".to_owned(), false)));
    assert_eq!(fixture.shared.count("create_log"), logs);
    let snapshot = bob.snapshot()?;
    assert!(!snapshot.has_self);
    assert!(!snapshot.chats[0].can_create);
    assert_no_access(&bob.create_contact(&named("Chat")).unwrap_err());
    Ok(())
}

#[test]
fn a_later_voucher_makes_the_self_group() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert!(!bob.snapshot()?.has_self);
    let id = bob.redeem(&fixture.voucher())?;
    assert_eq!(id, 0);
    let snapshot = bob.snapshot()?;
    assert!(snapshot.has_self);
    assert!(snapshot.gateways[0].registered);
    assert!(snapshot.chats[0].can_create);
    // the chat survives, and the profile makes logs now
    assert_eq!(snapshot.chats[0].id, chat);
    bob.create_contact(&named("Chat"))?;
    bob.create_group("Mine")?;
    Ok(())
}

#[test]
fn a_code_of_another_type_starts_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(std::time::Duration::ZERO);
    let link = alice.link_device(common::PASSWORD)?;
    for code in [fixture.voucher(), link, "tnom:junk".to_owned()] {
        let error = from_code(&fixture, "b", &code).err().unwrap();
        assert_eq!(
            error.downcast_ref::<JoinProblem>().copied(),
            Some(JoinProblem::Invalid),
            "{}",
            &code[..12]
        );
        let path = fixture.root.path().join("b");
        let vault = Vault::open(&path, common::PASSWORD)?;
        assert!(Client::connection(&vault)?.is_none());
        drop(vault);
        std::fs::remove_dir_all(&path).ok();
        std::fs::remove_file(&path).ok();
    }
    Ok(())
}

#[test]
fn a_refused_code_leaves_no_profile_and_a_good_code_then_works(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut carol = fixture.client("c")?;
    let group = alice.create_group("Team")?;
    let used = alice.create_invite(
        group.clone(),
        invite(InviteKind::Once, 1, false),
    )?;
    carol.join(&used)?;
    settle(&mut [&mut alice, &mut carol])?;
    // a definite refusal of the server
    let error = from_code(&fixture, "b", &used).err().unwrap();
    assert!(error.downcast_ref::<JoinProblem>().is_some());
    let path = fixture.root.path().join("b");
    let vault = Vault::open(&path, common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    // a new code starts on the same vault
    let good = alice.create_contact(&named("Chat"))?;
    let (mut bob, chat) =
        Client::initialize_from_code(vault, fixture.connector(), &good)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    Ok(())
}

#[test]
fn a_server_refusal_of_a_group_post_leaves_no_profile() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let group = alice.create_group("Team")?;
    let code =
        alice.create_invite(group, invite(InviteKind::Link, 3, true))?;
    fixture.fault(Fault::PostUnavailable);
    let error = from_code(&fixture, "b", &code).err().unwrap();
    assert!(error
        .downcast_ref::<im_core::mailbox::ServiceError>()
        .is_some());
    fixture.fault(Fault::None);
    let vault =
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    Ok(())
}

#[test]
fn a_lost_group_post_reply_keeps_the_attempt() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let group = alice.create_group("Team")?;
    let code = alice
        .create_invite(group.clone(), invite(InviteKind::Link, 3, true))?;
    fixture.fault(Fault::LosePostReply);
    let error = from_code(&fixture, "b", &code).err().unwrap();
    assert!(error
        .downcast_ref::<im_core::mailbox::ServiceError>()
        .is_none());
    fixture.fault(Fault::None);
    // the attempt is a chat: the profile opens and goes on
    let mut bob = fixture.reopen("b")?;
    settle(&mut [&mut alice, &mut bob])?;
    alice.approve(group, 1)?;
    settle(&mut [&mut alice, &mut bob])?;
    let chat = only_chat(&bob)?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    Ok(())
}

#[test]
fn a_finished_profile_is_not_overwritten_by_a_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    drop(bob);
    let before = fixture.read_state("b")?;
    let other = alice.create_contact(&named("Chat"))?;
    let vault =
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?;
    let error =
        Client::initialize_from_code(vault, fixture.connector(), &other)
            .err()
            .unwrap();
    assert!(error.to_string().contains("profile could not open"));
    assert_eq!(fixture.read_state("b")?, before);
    Ok(())
}

#[test]
fn the_self_group_stays_on_its_gateway_after_a_voucher_on_a_lower_one(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let t = fixture.second()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(std::time::Duration::ZERO);
    let code = alice.create_contact(&named("Chat"))?;
    // S has id 0 and no secret
    let (mut bob, _) = from_code(&fixture, "b", &code)?;
    // a voucher on T (id 1) makes the self group there
    assert_eq!(bob.redeem(&t.voucher())?, 1);
    assert!(bob.snapshot()?.has_self);
    // a voucher on S (id 0) must not move the self group
    assert_eq!(bob.redeem(&fixture.voucher())?, 0);
    drop(bob);
    assert_eq!(fixture.read_state("b")?["own"]["gateway"], 1);
    let mut bob = fixture.reopen("b")?;
    // the link works on the gateway of the self group
    let link = bob.link_device(common::PASSWORD)?;
    assert!(!link.is_empty());
    assert_eq!(t.shared.count("create_join_box"), 1);
    assert_eq!(fixture.shared.count("create_join_box"), 1);
    bob.sync()?;
    Ok(())
}

#[test]
fn a_voucher_on_another_gateway_lets_a_code_start_make_logs() -> Result<()>
{
    let fixture = Fixture::new()?;
    let t = fixture.second()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let (mut bob, _) = from_code(&fixture, "b", &code)?;
    bob.redeem(&t.voucher())?;
    assert!(!bob.create_contact(&named("Chat"))?.is_empty());
    bob.create_group("Mine")?;
    // both logs are on T
    assert_eq!(t.shared.count("create_log"), 3);
    Ok(())
}

#[test]
fn a_sync_makes_the_self_group_that_a_first_try_missed() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let (mut bob, _) = from_code(&fixture, "b", &code)?;
    fixture.fault(Fault::CreateLogUnavailable);
    bob.redeem(&fixture.voucher())?;
    assert!(!bob.snapshot()?.has_self);
    fixture.fault(Fault::None);
    bob.sync()?;
    assert!(bob.snapshot()?.has_self);
    Ok(())
}

#[test]
fn a_code_start_that_leaves_its_only_chat_has_no_access() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    bob.leave(chat)?;
    let error = bob.create_contact(&named("Chat")).unwrap_err();
    assert_no_access(&error);
    Ok(())
}

#[test]
fn a_chat_of_a_linked_device_lands_on_the_self_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let t = fixture.second()?;
    let mut alice = fixture.client("a")?;
    let code = alice.create_contact(&named("Chat"))?;
    // D1: first gateway S (id 0), self group on T (id 1)
    let (mut d1, _) = from_code(&fixture, "b", &code)?;
    d1.set_link_pause(std::time::Duration::ZERO);
    assert_eq!(d1.redeem(&t.voucher())?, 1);
    let link = d1.link_device(common::PASSWORD)?;
    let (mut d2, _) = common::devices::from_link(&fixture, "b2", &link)?;
    d1.sync()?;
    d1.confirm_link(true)?;
    settle(&mut [&mut alice, &mut d1, &mut d2])?;
    // D2 makes a group on T; D1 reads it there and writes in it
    let group = d2.create_group("Club")?;
    settle(&mut [&mut alice, &mut d1, &mut d2])?;
    let chat = d1
        .snapshot()?
        .chats
        .into_iter()
        .find(|chat| chat.label == "Club")
        .expect("group on D1");
    assert_eq!(chat.gateway, d1.snapshot()?.gateways[1].name);
    d1.send(chat.id.clone(), "from D1")?;
    settle(&mut [&mut alice, &mut d1, &mut d2])?;
    assert!(common::devices::texts(&d2, &group)?
        .contains(&("from D1".to_owned(), true)));
    Ok(())
}

// Part 3 of stage C: an invitation token becomes a right.

/// A client of gateway 0 that has a voucher, and a new profile `b` of
/// another service with its own first gateway.
fn inviter_and_guest(
    fixture: &Fixture,
) -> Result<(Client, Client, common::Service)> {
    let alice = fixture.voucher_client("a")?;
    let other = fixture.second()?;
    let bob = fixture.client_on("b", &other)?;
    Ok((alice, bob, other))
}

#[test]
fn a_right_registers_a_new_profile_on_a_second_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _other) = inviter_and_guest(&fixture)?;
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    assert_eq!(right.endpoint, fixture.connection().endpoint);
    assert_eq!(right.pin, fixture.shared.pin());
    let id = bob.redeem_right(&right)?;
    assert_eq!(id, 1);
    let view = bob.snapshot()?;
    assert!(view.gateways[1].registered);
    assert_eq!(view.gateways[1].chat_tokens, 50);
    assert!(!bob.create_contact_on(1, &named("Chat"))?.is_empty());
    assert_eq!(seen(&fixture, "issue").len(), 1);
    assert_eq!(seen(&fixture, "make_right").len(), 1);
    assert_eq!(seen(&fixture, "redeem").len(), 2);
    // the right is one-time
    let third = fixture.second()?;
    let mut dave = fixture.client_on("d", &third)?;
    let error = dave.redeem_right(&right).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Used));
    Ok(())
}

#[test]
fn a_right_with_a_split_key_is_not_redeemed() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, _other) = inviter_and_guest(&fixture)?;
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    // a code that names another key for the same period
    for forged in [
        AccessRight {
            invite_key: im_wire::KeyId([9; 32]),
            ..right.clone()
        },
        AccessRight { chat_key: im_wire::KeyId([9; 32]), ..right.clone() },
    ] {
        let redeems = seen(&fixture, "redeem").len();
        let error = bob.redeem_right(&forged).unwrap_err();
        assert_eq!(redeem_problem(&error), Some(RedeemProblem::Split));
        assert_eq!(seen(&fixture, "redeem").len(), redeems);
        // the code is unsigned: nothing is halted or saved
        let view = bob.snapshot()?;
        assert_eq!(view.gateways.len(), 1);
        assert_eq!(view.gateways[0].halted, None);
    }
    // the true code still works
    assert_eq!(bob.redeem_right(&right)?, 1);
    assert_eq!(bob.snapshot()?.gateways[1].halted, None);
    Ok(())
}

#[test]
fn a_right_after_a_turnover_of_keys_is_redeemed() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { key_period: 100, ..AccessSettings::default() },
    );
    let (mut alice, mut bob, _other) = inviter_and_guest(&fixture)?;
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    // two periods later the named keys have left the list
    advance_server_clock(350);
    Client::advance_clock(350);
    assert_eq!(bob.redeem_right(&right)?, 1);
    let view = bob.snapshot()?;
    assert_eq!(view.gateways[1].halted, None);
    assert!(view.gateways[1].registered);
    Ok(())
}

#[test]
fn a_newer_key_than_the_right_names_is_not_a_split() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { key_period: 100, ..AccessSettings::default() },
    );
    let (mut alice, mut bob, _other) = inviter_and_guest(&fixture)?;
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    // the first keys end; the gateway shows a newer key and the old
    // one, which still verifies for one more period
    advance_server_clock(150);
    Client::advance_clock(150);
    assert_eq!(bob.redeem_right(&right)?, 1);
    let view = bob.snapshot()?;
    assert_eq!(view.gateways[1].halted, None);
    assert!(view.gateways[1].registered);
    Ok(())
}

#[test]
fn a_restart_before_make_right_sends_the_same_hash() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    fixture.fault(Fault::LoseMakeRightReply);
    assert!(alice.make_right(0, PERSONAL_LIFE).is_err());
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    let sent = seen(&fixture, "make_right");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["right_hash"], sent[1]["right_hash"]);
    assert_eq!(sent[0]["token"], sent[1]["token"]);
    // the answered right is the one that the server stored
    let other = fixture.second()?;
    let mut guest = fixture.client_on("b", &other)?;
    assert_eq!(guest.redeem_right(&right)?, 1);
    // one token is issued and spent for one right
    assert_eq!(seen(&fixture, "issue").len(), 1);
    Ok(())
}

#[test]
fn the_balance_comes_from_the_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    assert_eq!(alice.snapshot()?.gateways[0].invite_balance, None);
    let (before, _) = alice.balance(0)?;
    assert!(before > 0);
    alice.make_right(0, PERSONAL_LIFE)?;
    let (after, next_at) = alice.balance(0)?;
    assert_eq!(after, before - 1);
    assert_eq!(
        alice.snapshot()?.gateways[0].invite_balance,
        Some((after, next_at))
    );
    // a second read inside the hour is answered from memory
    let asked = seen(&fixture, "balance").len();
    assert_eq!(alice.refresh_balance(0)?, Some((after, next_at)));
    assert_eq!(seen(&fixture, "balance").len(), asked);
    Ok(())
}

#[test]
fn a_gateway_without_the_feature_needs_an_upgrade() -> Result<()> {
    struct Plain(common::Direct);
    impl im_core::mailbox::Mailbox for Plain {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let mut reply = self.0.request(operation)?;
            if let Reply::Hello { features, .. } = &mut reply {
                features.retain(|name| {
                    name != "make_right" && name != "balance"
                });
            }
            Ok(reply)
        }
    }
    let fixture = Fixture::new()?;
    let shared = fixture.shared.clone();
    let connector = move |_: &im_core::client::ConnectionInfo| {
        Ok(Box::new(Plain(common::Direct(shared.clone())))
            as Box<dyn im_core::mailbox::Mailbox>)
    };
    let vault =
        Vault::create(&fixture.root.path().join("a"), common::PASSWORD)?;
    let mut alice = Client::initialize_with_voucher(
        vault,
        Box::new(connector),
        &fixture.voucher(),
    )?;
    let error = alice.make_right(0, PERSONAL_LIFE).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Upgrade));
    let error = alice.balance(0).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Upgrade));
    assert!(seen(&fixture, "make_right").is_empty());
    assert!(seen(&fixture, "balance").is_empty());
    Ok(())
}

#[test]
fn a_right_registration_reads_its_delay() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    let (mut bob, _) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    bob.balance(0)?;
    alice.balance(0)?;
    assert!(bob.snapshot()?.gateways[0].invite_delayed);
    assert!(!alice.snapshot()?.gateways[0].invite_delayed);
    assert!(!seen(&fixture, "invite_state").is_empty());
    Ok(())
}

#[test]
fn a_gateway_without_invite_state_gets_no_such_request() -> Result<()> {
    struct Older(common::Direct);
    impl im_core::mailbox::Mailbox for Older {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let mut reply = self.0.request(operation)?;
            if let Reply::Hello { features, .. } = &mut reply {
                features.retain(|name| name != "invite_state");
            }
            Ok(reply)
        }
    }
    let fixture = Fixture::new()?;
    let shared = fixture.shared.clone();
    let connector = move |_: &im_core::client::ConnectionInfo| {
        Ok(Box::new(Older(common::Direct(shared.clone())))
            as Box<dyn im_core::mailbox::Mailbox>)
    };
    let vault =
        Vault::create(&fixture.root.path().join("a"), common::PASSWORD)?;
    let mut alice = Client::initialize_with_voucher(
        vault,
        Box::new(connector),
        &fixture.voucher(),
    )?;
    alice.balance(0)?;
    assert!(seen(&fixture, "invite_state").is_empty());
    assert!(!seen(&fixture, "balance").is_empty());
    assert!(!alice.snapshot()?.gateways[0].invite_delayed);
    Ok(())
}

#[test]
fn a_lost_right_of_one_life_is_kept_for_a_call_of_that_life() -> Result<()>
{
    for (first, second) in
        [(GRANT_LIFE, PERSONAL_LIFE), (PERSONAL_LIFE, GRANT_LIFE)]
    {
        let fixture = Fixture::new()?;
        let mut alice = fixture.voucher_client("a")?;
        fixture.fault(Fault::LoseMakeRightReply);
        assert!(alice.make_right(0, first).is_err());
        // a call of another life settles the first right, then makes
        // its own
        let other = alice.make_right(0, second)?;
        let sent = seen(&fixture, "make_right");
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0]["right_hash"], sent[1]["right_hash"]);
        assert_ne!(sent[0]["right_hash"], sent[2]["right_hash"]);
        // the first right is stored and comes to a call of its life
        let kept = alice.make_right(0, first)?;
        assert_eq!(seen(&fixture, "make_right").len(), 3);
        assert_ne!(kept.right, other.right);
        // two budget units, two tokens
        assert_eq!(seen(&fixture, "issue").len(), 2);
        let service = fixture.second()?;
        let mut guest = fixture.client_on("b", &service)?;
        assert_eq!(guest.redeem_right(&kept)?, 1);
        let service = fixture.second()?;
        let mut guest = fixture.client_on("c", &service)?;
        assert_eq!(guest.redeem_right(&other)?, 1);
    }
    Ok(())
}

#[test]
fn make_right_never_shares_a_connection_with_the_secret() -> Result<()> {
    use std::sync::{Arc, Mutex};
    struct Spy {
        inner: common::Direct,
        id: usize,
        log: Arc<Mutex<Vec<(usize, String)>>>,
    }
    impl im_core::mailbox::Mailbox for Spy {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let name = serde_json::to_value(&operation)?["op"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            self.log.lock().unwrap().push((self.id, name));
            self.inner.request(operation)
        }
    }
    let fixture = Fixture::new()?;
    let shared = fixture.shared.clone();
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen_log = log.clone();
    let mut count = 0;
    let connector = move |_: &im_core::client::ConnectionInfo| {
        count += 1;
        Ok(Box::new(Spy {
            inner: common::Direct(shared.clone()),
            id: count,
            log: seen_log.clone(),
        }) as Box<dyn im_core::mailbox::Mailbox>)
    };
    let vault =
        Vault::create(&fixture.root.path().join("a"), common::PASSWORD)?;
    let mut alice = Client::initialize_with_voucher(
        vault,
        Box::new(connector),
        &fixture.voucher(),
    )?;
    alice.balance(0)?;
    alice.make_right(0, PERSONAL_LIFE)?;
    alice.balance(0)?;
    alice.make_right(0, GRANT_LIFE)?;
    let log = log.lock().unwrap();
    let made: Vec<usize> = log
        .iter()
        .filter(|(_, name)| name == "make_right")
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(made.len(), 2);
    for id in made {
        let names: Vec<&str> = log
            .iter()
            .filter(|(one, _)| *one == id)
            .map(|(_, name)| name.as_str())
            .collect();
        assert_eq!(names, ["make_right"], "connection {id}");
    }
    Ok(())
}

#[test]
fn redeem_of_a_right_never_shares_a_connection() -> Result<()> {
    use std::sync::{Arc, Mutex};
    struct Spy {
        inner: Box<dyn im_core::mailbox::Mailbox>,
        id: usize,
        log: Arc<Mutex<Vec<(usize, String)>>>,
    }
    impl im_core::mailbox::Mailbox for Spy {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let name = serde_json::to_value(&operation)?["op"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            self.log.lock().unwrap().push((self.id, name));
            self.inner.request(operation)
        }
    }
    let fixture = Fixture::new()?;
    let (mut alice, bob, _other) = inviter_and_guest(&fixture)?;
    drop(bob);
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    let log = Arc::new(Mutex::new(Vec::new()));
    let seen_log = log.clone();
    let mut inner = fixture.connector();
    let mut count = 0;
    let connector = move |connection: &im_core::client::ConnectionInfo| {
        count += 1;
        Ok(Box::new(Spy {
            inner: inner.connect(connection)?,
            id: count,
            log: seen_log.clone(),
        }) as Box<dyn im_core::mailbox::Mailbox>)
    };
    let mut bob = Client::open(
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?,
        Box::new(connector),
    )?;
    // Chat traffic on the shared connection of the first gateway.
    bob.balance(0).ok();
    assert_eq!(bob.redeem_right(&right)?, 1);
    let log = log.lock().unwrap();
    let redeems: Vec<usize> = log
        .iter()
        .filter(|(_, name)| name == "redeem")
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(redeems.len(), 1);
    let names: Vec<&str> = log
        .iter()
        .filter(|(one, _)| *one == redeems[0])
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(names, ["redeem"], "the connection of the redeem");
    Ok(())
}

// ---- asks for access inside a chat ----

/// Each guest and its chat ID.
type Guests = Vec<(Client, String)>;

/// Alice (with a registration) owns a group; each name in `guests`
/// joins it from a one-time code alone, with no access.
fn group_with_guests(
    fixture: &Fixture,
    guests: &[&str],
) -> Result<(Client, String, Guests)> {
    let mut alice = fixture.voucher_client("a")?;
    let group = alice.create_group("Team")?;
    let mut joined = Vec::new();
    for name in guests {
        let code = alice.create_invite(group.clone(), once())?;
        let (guest, chat) = from_code(fixture, name, &code)?;
        joined.push((guest, chat));
        let mut all: Vec<&mut Client> = vec![&mut alice];
        all.extend(joined.iter_mut().map(|(client, _)| client));
        settle(&mut all)?;
    }
    Ok((alice, group, joined))
}

fn asks(client: &Client, chat: &str) -> Vec<AskView> {
    client
        .snapshot()
        .unwrap()
        .chats
        .into_iter()
        .find(|view| view.id == chat)
        .unwrap()
        .asks
}

#[test]
fn a_member_with_no_access_asks_and_gets_access() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    assert!(!bob.snapshot()?.gateways[0].registered);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    let mine = asks(&bob, &chat);
    assert_eq!(mine.len(), 1);
    assert!(mine[0].mine && mine[0].end.is_none());
    settle(&mut [&mut alice, &mut bob])?;
    let asked = asks(&alice, &group);
    assert_eq!(asked.len(), 1);
    assert!(!asked[0].mine && !asked[0].offer);
    assert_eq!(asked[0].id, mine[0].id);
    alice.answer_ask(&group, &asked[0].id, true)?;
    settle(&mut [&mut alice, &mut bob])?;
    let view = bob.snapshot()?;
    assert!(view.gateways[0].registered);
    assert!(view.has_self);
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Granted));
    assert_eq!(asks(&alice, &group)[0].end, Some(AskEnd::Granted));
    // both sides count the 7 days from the time of the record in the log
    assert_eq!(
        asks(&bob, &chat)[0].made_at,
        asks(&alice, &group)[0].made_at
    );
    assert_eq!(seen(&fixture, "make_right").len(), 1);
    // bob can now make logs on the gateway of the group
    assert!(!bob.create_contact(&named("Chat"))?.is_empty());
    // the one-time key of the ask is gone on the asker
    drop(bob);
    let state = fixture.read_state("b")?;
    let ask = &state["chats"][0]["asks"][0];
    assert!(ask["mine"].is_null());
    assert!(ask["grant"].is_null());
    Ok(())
}

#[test]
fn a_grant_opens_only_on_the_asking_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b", "c"])?;
    let (mut carol, carol_chat) = guests.remove(1);
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    carol.ask_access(&carol_chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    let asked = asks(&alice, &group);
    assert_eq!(asked.len(), 2);
    let bob_root = bob.root_of_chat(&chat)?;
    let of_bob = asked.iter().find(|ask| ask.from == bob_root).unwrap();
    alice.answer_ask(&group, &of_bob.id, true)?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    assert!(bob.snapshot()?.gateways[0].registered);
    // carol read the grant to bob: she has no key for it and her own
    // ask stays open
    let view = carol.snapshot()?;
    assert!(!view.gateways[0].registered);
    assert!(!view.has_self);
    let own = asks(&carol, &carol_chat);
    assert_eq!(own.len(), 1);
    assert!(own[0].mine && own[0].end.is_none());
    // one right, one redeem: the voucher of alice and the grant of bob
    assert_eq!(seen(&fixture, "make_right").len(), 1);
    assert_eq!(seen(&fixture, "redeem").len(), 2);
    Ok(())
}

#[test]
fn an_ask_for_a_gateway_with_a_registration_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, group, mut guests) = group_with_guests(&fixture, &["b"])?;
    let (bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    drop(bob);
    fixture.edit_state("b", |state| {
        state["gateways"][0]["registration"] =
            serde_json::to_value(im_wire::Fixed([8u8; 32])).unwrap();
    })?;
    let mut bob = fixture.reopen("b")?;
    let error = bob.ask_access(&chat, &to, None).unwrap_err();
    assert_eq!(
        Problem::from_error(&error),
        Some(Problem::HasAccess),
        "{error}"
    );
    assert_eq!(
        error.to_string(),
        "You already have access to this server"
    );
    // the same for the pin of that gateway
    let pin = fixture.connection().pin;
    let error = bob.ask_access(&chat, &to, Some(pin)).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::HasAccess));
    assert!(asks(&bob, &chat).is_empty());
    assert!(asks(&alice, &group).is_empty());
    Ok(())
}

#[test]
fn a_refused_ask_ends_with_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    // a member whose app named no `access-v1` cannot be asked
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["caps"] = serde_json::json!([]);
    })?;
    let mut bob = fixture.reopen("b")?;
    let error = bob.ask_access(&chat, &to, None).unwrap_err();
    assert_eq!(
        error.to_string(),
        "This member's app cannot give access yet"
    );
    assert!(asks(&bob, &chat).is_empty());
    // the next caps record of alice names it again
    drop(bob);
    fixture.edit_state("b", |state| {
        state["chats"][0]["caps"] = serde_json::json!([[
            serde_json::to_value(&to).unwrap(),
            ["access-v1", "devices-v1"]
        ]]);
    })?;
    let mut bob = fixture.reopen("b")?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    alice.answer_ask(&group, &id, false)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Refused));
    assert_eq!(asks(&alice, &group)[0].end, Some(AskEnd::Refused));
    assert!(!bob.snapshot()?.gateways[0].registered);
    assert!(seen(&fixture, "make_right").is_empty());
    // an ended ask takes no answer
    assert!(alice.answer_ask(&group, &id, true).is_err());
    Ok(())
}

fn access_lines(client: &Client, chat: &str) -> Vec<String> {
    common::devices::events(client, chat)
        .unwrap()
        .into_iter()
        .filter(|line| line.starts_with("You have access to"))
        .collect()
}

#[test]
fn a_redeemed_grant_says_access_now() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    alice.answer_ask(&group, &id, true)?;
    settle(&mut [&mut alice, &mut bob])?;
    // more passes add no second line
    settle(&mut [&mut alice, &mut bob])?;
    let lines = access_lines(&bob, &chat);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let server = bob.snapshot()?.gateways[0].name.clone();
    assert!(
        lines[0].starts_with(&format!("You have access to {server} now.")),
        "{}",
        lines[0]
    );
    // a registration from a right waits: the line names the day
    assert!(lines[0].contains("You can invite from "), "{}", lines[0]);
    assert!(access_lines(&alice, &group).is_empty());
    Ok(())
}

#[test]
fn a_grant_that_cannot_be_used_shows_its_end_to_the_asker() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    alice.answer_ask(&group, &id, true)?;
    alice.sync()?;
    // the server holds the right no longer when the asker redeems it
    advance_server_clock(GRANT_LIFE + 60);
    let _ = bob.sync();
    let _ = bob.sync();
    assert!(!bob.snapshot()?.gateways[0].registered);
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Unusable));
    assert!(access_lines(&bob, &chat).is_empty());
    Ok(())
}

#[test]
fn an_ask_ends_after_seven_days() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    advance_server_clock(GRANT_LIFE + 60);
    Client::advance_clock(GRANT_LIFE + 60);
    let _ = alice.sync();
    let _ = bob.sync();
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Expired));
    assert_eq!(asks(&alice, &group)[0].end, Some(AskEnd::Expired));
    assert!(alice.answer_ask(&group, &id, true).is_err());
    assert!(seen(&fixture, "make_right").is_empty());
    // the asker can ask again
    bob.ask_access(&chat, &to, None)?;
    assert_eq!(asks(&bob, &chat).len(), 2);
    Ok(())
}

#[test]
fn an_ask_ends_when_the_asked_person_leaves() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    // carol has access and joins too
    let mut carol = fixture.voucher_client("c")?;
    let code = alice.create_invite(group.clone(), once())?;
    let carol_chat = carol.join(&code)?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    let to = carol.root_of_chat(&carol_chat)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(asks(&carol, &carol_chat).len(), 1);
    carol.leave(carol_chat)?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Left));
    // the asker cancels nothing that ended, and can ask another member
    let id = asks(&bob, &chat)[0].id.clone();
    assert!(bob.cancel_ask(&chat, &id).is_err());
    let owner = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &owner, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(asks(&alice, &group).len(), 1);
    // a cancel ends the ask on both sides
    let id = asks(&alice, &group)[0].id.clone();
    bob.cancel_ask(&chat, &id)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(asks(&alice, &group)[0].end, Some(AskEnd::Cancelled));
    let own = asks(&bob, &chat);
    assert_eq!(
        own.iter().find(|a| a.id == id).unwrap().end,
        Some(AskEnd::Cancelled)
    );
    assert!(alice.answer_ask(&group, &id, true).is_err());
    Ok(())
}

#[test]
fn one_ask_gets_one_grant_from_two_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b", "d"])?;
    let (mut dave, dave_chat) = guests.remove(1);
    let (mut bob, chat) = guests.remove(0);
    alice.set_link_pause(std::time::Duration::ZERO);
    let code = alice.link_device(common::PASSWORD)?;
    let vault =
        Vault::create(&fixture.root.path().join("a2"), common::PASSWORD)?;
    let (mut phone, _) = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    alice.sync()?;
    alice.confirm_link(true)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    let phone_group = only_chat(&phone)?;
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    let id = asks(&phone, &phone_group)[0].id.clone();
    assert_eq!(asks(&alice, &group)[0].id, id);
    // the first device answers; the other sees the grant and stops
    alice.answer_ask(&group, &id, true)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    assert_eq!(asks(&phone, &phone_group)[0].end, Some(AskEnd::Granted));
    assert!(phone.answer_ask(&phone_group, &id, true).is_err());
    assert_eq!(seen(&fixture, "make_right").len(), 1);
    assert!(bob.snapshot()?.gateways[0].registered);
    // both devices answer before they read each other: the first grant
    // in the log counts, and the asker redeems once
    dave.ask_access(&dave_chat, &to, None)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    let dave_root = dave.root_of_chat(&dave_chat)?;
    let id = asks(&alice, &group)
        .into_iter()
        .find(|ask| ask.from == dave_root)
        .unwrap()
        .id;
    let redeems = seen(&fixture, "redeem").len();
    alice.answer_ask(&group, &id, true)?;
    phone.answer_ask(&phone_group, &id, true)?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut dave])?;
    assert!(dave.snapshot()?.gateways[0].registered);
    assert_eq!(seen(&fixture, "redeem").len(), redeems + 1);
    let own = asks(&dave, &dave_chat);
    assert_eq!(own[0].end, Some(AskEnd::Granted));
    Ok(())
}

#[test]
fn a_grant_survives_a_restart_before_its_send() -> Result<()> {
    for fault in [Fault::LoseMakeRightReply, Fault::Unavailable] {
        let fixture = Fixture::new()?;
        let (mut alice, group, mut guests) =
            group_with_guests(&fixture, &["b"])?;
        let (mut bob, chat) = guests.remove(0);
        let to = alice.root_of_chat(&group)?;
        bob.ask_access(&chat, &to, None)?;
        settle(&mut [&mut alice, &mut bob])?;
        let id = asks(&alice, &group)[0].id.clone();
        let lost = matches!(fault, Fault::LoseMakeRightReply);
        fixture.fault(fault);
        let answered = alice.answer_ask(&group, &id, true);
        if lost {
            // the reply of `MakeRight` is lost
            assert!(answered.is_err());
        } else {
            // the right is made, and the append of the grant fails
            answered?;
            assert!(alice.sync().is_err());
        }
        fixture.fault(Fault::None);
        drop(alice);
        // the grant waits in the outbox, next to its right
        let state = fixture.read_state("a")?;
        let outbox = state["outbox"].as_array().unwrap();
        let grants: Vec<_> = outbox
            .iter()
            .filter(|item| item["purpose"]["kind"] == "access_grant")
            .collect();
        assert_eq!(grants.len(), 1);
        let rights = state["gateways"][0]["rights"].as_array().unwrap();
        assert_eq!(rights.len(), 1);
        assert_eq!(rights[0]["stored"], !lost);
        let mut alice = fixture.reopen("a")?;
        settle(&mut [&mut alice, &mut bob])?;
        assert!(bob.snapshot()?.gateways[0].registered);
        let made = seen(&fixture, "make_right");
        if lost {
            assert_eq!(made.len(), 2);
            assert_eq!(made[0]["right_hash"], made[1]["right_hash"]);
        } else {
            assert_eq!(made.len(), 1);
        }
        drop(alice);
        let state = fixture.read_state("a")?;
        assert!(state["outbox"].as_array().unwrap().is_empty());
        assert!(state["gateways"][0]["rights"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    Ok(())
}

#[test]
fn an_offer_in_a_direct_chat_names_another_gateway() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let other = fixture.second()?;
    assert_eq!(alice.redeem(&voucher_of(&other))?, 1);
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact_on(0, &named("Chat"))?;
    let chat = bob.join(&code)?;
    common::pump(&mut alice, &mut bob)?;
    let alice_chat = first_chat(&alice);
    let to = bob.root_of_chat(&chat)?;
    alice.offer_access(
        &alice_chat,
        &to,
        Some(other.connection.pin.clone()),
    )?;
    settle(&mut [&mut alice, &mut bob])?;
    let offers = asks(&bob, &chat);
    assert_eq!(offers.len(), 1);
    assert!(offers[0].offer);
    assert_eq!(offers[0].pin, Some(other.connection.pin.clone()));
    // a yes asks with a fresh key, for the gateway of the offer
    bob.answer_ask(&chat, &offers[0].id, true)?;
    settle(&mut [&mut alice, &mut bob])?;
    let asked = asks(&alice, &alice_chat);
    let ask = asked.iter().find(|ask| !ask.offer).unwrap();
    assert_eq!(ask.pin, Some(other.connection.pin.clone()));
    alice.answer_ask(&alice_chat, &ask.id, true)?;
    settle(&mut [&mut alice, &mut bob])?;
    let view = bob.snapshot()?;
    assert_eq!(view.gateways.len(), 2);
    assert_eq!(view.gateways[1].endpoint, other.connection.endpoint);
    assert!(view.gateways[1].registered);
    Ok(())
}

/// Syncs each client a few times; errors of a gateway that is down do
/// not stop the rounds.
fn rounds(clients: &mut [&mut Client]) {
    for _ in 0..4 {
        for client in clients.iter_mut() {
            let _ = client.sync();
        }
    }
}

#[test]
fn a_grant_that_cannot_be_redeemed_stops_no_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    // bob is in a second group too
    let second = alice.create_group("Club")?;
    let code = alice.create_invite(second.clone(), once())?;
    let bob_second = bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    // alice offers her second gateway, which is down when bob redeems
    let other = fixture.second()?;
    assert_eq!(alice.redeem(&voucher_of(&other))?, 1);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, Some(other.connection.pin.clone()))?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    alice.answer_ask(&group, &id, true)?;
    other.shared.fault(Fault::Down);
    rounds(&mut [&mut alice, &mut bob]);
    assert_eq!(asks(&bob, &chat)[0].end, Some(AskEnd::Granted));
    // bob still writes in both chats
    bob.send(chat.clone(), "in the team")?;
    bob.send(bob_second.clone(), "in the club")?;
    rounds(&mut [&mut alice, &mut bob]);
    assert!(texts(&alice, &group).contains(&"in the team".to_owned()));
    assert!(texts(&alice, &second).contains(&"in the club".to_owned()));
    drop(bob);
    assert!(fixture.read_state("b")?["chats"][0]["asks"][0]["grant"]
        .is_string());
    // after the end of the right the grant goes
    let mut bob = fixture.reopen("b")?;
    advance_server_clock(GRANT_LIFE + 60);
    Client::advance_clock(GRANT_LIFE + 60);
    let _ = bob.sync();
    drop(bob);
    let state = fixture.read_state("b")?;
    let ask = &state["chats"][0]["asks"][0];
    assert!(ask["grant"].is_null());
    assert!(ask["mine"].is_null());
    Ok(())
}

#[test]
fn a_grant_with_no_invitation_left_is_refused_at_once() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { invite_start: 0, ..AccessSettings::default() },
    );
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    let error = alice.answer_ask(&group, &id, true).unwrap_err();
    assert_eq!(
        error.to_string(),
        "You have no invitations left on this server now"
    );
    assert!(seen(&fixture, "make_right").is_empty());
    assert!(asks(&alice, &group)[0].end.is_none());
    // nothing waits, and the chat still sends
    alice.send(group.clone(), "still here")?;
    settle(&mut [&mut alice, &mut bob])?;
    assert!(texts(&bob, &chat).contains(&"still here".to_owned()));
    drop(alice);
    let state = fixture.read_state("a")?;
    assert!(state["outbox"].as_array().unwrap().is_empty());
    assert!(state["gateways"][0]["rights"].as_array().unwrap().is_empty());
    Ok(())
}

#[test]
fn access_grant_failures_name_the_failed_step() -> Result<()> {
    struct FailStep {
        inner: Box<dyn im_core::mailbox::Mailbox>,
        step: usize,
        armed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }
    impl im_core::mailbox::Mailbox for FailStep {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let failed = match &operation {
                Operation::Balance { .. }
                | Operation::InviteState { .. } => self.step == 0,
                Operation::Issue { .. } => self.step == 1,
                Operation::MakeRight { .. } => self.step == 2,
                _ => false,
            };
            if failed
                && self.armed.load(std::sync::atomic::Ordering::SeqCst)
            {
                anyhow::bail!("private synthetic transport detail");
            }
            self.inner.request(operation)
        }
    }
    let messages = [
        "Could not check the invitation balance; try again",
        "Access is pending; the app will retry automatically",
        "Access is pending; the app will retry automatically",
    ];
    for (step, message) in messages.iter().enumerate() {
        let fixture = Fixture::new()?;
        let (mut alice, group, mut guests) =
            group_with_guests(&fixture, &["b"])?;
        let (mut bob, chat) = guests.remove(0);
        bob.ask_access(&chat, &alice.root_of_chat(&group)?, None)?;
        settle(&mut [&mut alice, &mut bob])?;
        let id = asks(&alice, &group)[0].id.clone();
        drop(alice);
        let mut inner = fixture.connector();
        let armed =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let signal = armed.clone();
        let connector = move |info: &im_core::client::ConnectionInfo| {
            Ok(Box::new(FailStep {
                inner: inner.connect(info)?,
                step,
                armed: signal.clone(),
            }) as Box<dyn im_core::mailbox::Mailbox>)
        };
        let mut alice = Client::open(
            Vault::open(&fixture.root.path().join("a"), common::PASSWORD)?,
            Box::new(connector),
        )?;
        let error = alice.answer_ask(&group, &id, true).unwrap_err();
        assert_eq!(error.to_string(), *message, "step {step}");
        assert_eq!(
            error.root_cause().to_string(),
            "private synthetic transport detail"
        );
        assert_eq!(
            asks(&alice, &group)[0].end,
            (step > 0).then_some(AskEnd::Granted)
        );
        armed.store(false, std::sync::atomic::Ordering::SeqCst);
        if step == 0 {
            alice.answer_ask(&group, &id, true)?;
        }
        // Once saved, the grant must complete without a second Accept.
        settle(&mut [&mut alice, &mut bob])?;
        assert!(bob.snapshot()?.gateways[0].registered);
    }
    Ok(())
}

#[test]
fn a_refused_make_right_opens_the_ask_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let id = asks(&alice, &group)[0].id.clone();
    fixture.fault(Fault::RefuseMakeRight);
    let error = alice.answer_ask(&group, &id, true).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::Refused));
    fixture.fault(Fault::None);
    assert!(asks(&alice, &group)[0].end.is_none());
    let view = alice.snapshot()?;
    let chat_view = view.chats.iter().find(|c| c.id == group).unwrap();
    assert_eq!(chat_view.problem, Some(Problem::Refused));
    assert_eq!(
        Problem::Refused.description(),
        "The server refused the invitation; try again later"
    );
    drop(alice);
    let state = fixture.read_state("a")?;
    assert!(state["outbox"].as_array().unwrap().is_empty());
    assert!(state["gateways"][0]["rights"].as_array().unwrap().is_empty());
    // the ask is open: a second yes gives access
    let mut alice = fixture.reopen("a")?;
    alice.answer_ask(&group, &id, true)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert!(bob.snapshot()?.gateways[0].registered);
    Ok(())
}

#[test]
fn a_new_ask_after_an_unseen_expiry_reaches_the_asked_person() -> Result<()>
{
    let fixture = Fixture::new()?;
    let (mut alice, group, mut guests) =
        group_with_guests(&fixture, &["b"])?;
    let (mut bob, chat) = guests.remove(0);
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    advance_server_clock(GRANT_LIFE + 60);
    Client::advance_clock(GRANT_LIFE + 60);
    // only bob syncs and asks again; alice reads the new ask in the
    // first sync that sees the end of the old one
    let _ = bob.sync();
    bob.ask_access(&chat, &to, None)?;
    let _ = bob.sync();
    let _ = alice.sync();
    let asked = asks(&alice, &group);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].end, Some(AskEnd::Expired));
    assert!(asked[1].end.is_none());
    assert_eq!(asked[1].id, asks(&bob, &chat)[1].id);
    Ok(())
}

// Part 5 of stage C: a personal invitation code.

#[test]
fn a_new_person_starts_from_a_personal_invitation() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let (before, _) = alice.balance(0)?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    let snapshot = bob.snapshot()?;
    assert!(snapshot.gateways[0].registered);
    assert!(snapshot.has_self);
    assert!(snapshot.has_access);
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    assert_eq!(seen(&fixture, "make_right").len(), 1);
    // the new person makes logs now
    bob.create_contact(&named("Chat"))?;
    // the budget of the inviter went down by one
    let (after, _) = alice.balance(0)?;
    assert_eq!(after, before - 1);
    // the two talk
    bob.send(chat.clone(), "hi")?;
    settle(&mut [&mut alice, &mut bob])?;
    let a_chat = alice.snapshot()?.chats[0].id.clone();
    assert!(common::devices::texts(&alice, &a_chat)?
        .contains(&("hi".to_owned(), false)));
    Ok(())
}

#[test]
fn a_registered_person_joins_and_does_not_redeem() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    let redeems = seen(&fixture, "redeem").len();
    let chat = bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    assert_eq!(seen(&fixture, "redeem").len(), redeems);
    Ok(())
}

#[test]
fn a_used_right_still_gives_the_chat_with_a_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    // another profile uses the right first
    let right =
        im_core::group::contact::ContactCode::read(&code)?.right.unwrap();
    let mut dave = fixture.client("d")?;
    dave.redeem_right(&right)?;
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    let snapshot = bob.snapshot()?;
    assert!(!snapshot.gateways[0].registered);
    assert!(!snapshot.has_access);
    assert_no_access(&bob.create_contact(&named("Chat")).unwrap_err());
    Ok(())
}

#[test]
fn a_personal_invitation_with_no_budget_is_refused_before_a_log(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let (left, _) = alice.balance(0)?;
    for _ in 0..left {
        alice.make_right(0, GRANT_LIFE)?;
    }
    let logs = fixture.shared.count("create_log");
    let error = alice.create_invitation_on(0, &named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoBudget));
    assert_eq!(fixture.shared.count("create_log"), logs);
    assert!(alice.snapshot()?.chats.is_empty());
    Ok(())
}

#[test]
fn a_kept_right_with_little_life_is_not_given_out_again() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    fixture.fault(Fault::LoseMakeRightReply);
    assert!(alice.make_right(0, PERSONAL_LIFE).is_err());
    // more than half of the life passes
    advance_server_clock(PERSONAL_LIFE * 6 / 10);
    Client::advance_clock(PERSONAL_LIFE * 6 / 10);
    let right = alice.make_right(0, PERSONAL_LIFE)?;
    let sent = seen(&fixture, "make_right");
    // the first right is settled, then a new one is made
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[0]["right_hash"], sent[1]["right_hash"]);
    assert_ne!(sent[0]["right_hash"], sent[2]["right_hash"]);
    assert!(right.expires_at > sent[0]["expires_at"].as_u64().unwrap());
    Ok(())
}

#[test]
fn a_refused_redeem_stops_the_join_and_a_retry_works() -> Result<()> {
    let fixture = Fixture::new()?;
    settings(
        &fixture,
        AccessSettings { daily_registrations: 1, ..Default::default() },
    );
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    // a first start: no profile, no chat, setup resumes
    let error = from_code(&fixture, "b", &code).err().unwrap();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Full));
    let path = fixture.root.path().join("b");
    let vault = Vault::open(&path, common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    drop(vault);
    let state = fixture.read_state("b")?;
    assert!(state["gateways"][0]["registration"].is_null());
    assert!(state["chats"].as_array().unwrap().is_empty());
    // a profile that has a gateway entry but no registration: the
    // join stops the same way and makes no chat
    let mut dave = fixture.client("d")?;
    let error = dave.join(&code).unwrap_err();
    assert_eq!(redeem_problem(&error), Some(RedeemProblem::Full));
    assert!(dave.snapshot()?.chats.is_empty());
    // the same code works when the gateway takes people again
    settings(&fixture, AccessSettings::default());
    let vault = Vault::open(&path, common::PASSWORD)?;
    let (mut bob, chat) =
        Client::initialize_from_code(vault, fixture.connector(), &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    assert!(bob.snapshot()?.gateways[0].registered);
    Ok(())
}

#[test]
fn a_registered_profile_stays_open_when_the_join_is_refused() -> Result<()>
{
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    fixture.fault(Fault::PostUnavailable);
    let vault =
        Vault::create(&fixture.root.path().join("b"), common::PASSWORD)?;
    let (bob, joined) =
        Client::start_from_code(vault, fixture.connector(), &code)?;
    fixture.fault(Fault::None);
    assert!(joined.is_err());
    let snapshot = bob.snapshot()?;
    assert!(snapshot.chats.is_empty());
    assert!(snapshot.gateways[0].registered);
    assert!(snapshot.has_self);
    drop(bob);
    // the profile opens as a profile, and joins with the same code
    let vault =
        Vault::open(&fixture.root.path().join("b"), common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_some());
    drop(vault);
    let mut bob = fixture.reopen("b")?;
    let chat = bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    Ok(())
}

#[test]
fn a_registered_profile_stays_open_when_the_join_gets_no_reply(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let code = alice.create_invitation_on(0, &named("Chat"))?;
    fixture.fault(Fault::LosePostReply);
    let vault =
        Vault::create(&fixture.root.path().join("b"), common::PASSWORD)?;
    let (mut bob, joined) =
        Client::start_from_code(vault, fixture.connector(), &code)?;
    fixture.fault(Fault::None);
    // the profile is registered and open; a direct join keeps no
    // attempt, so the error of the join is given
    assert!(joined.is_err());
    let snapshot = bob.snapshot()?;
    assert!(snapshot.gateways[0].registered);
    assert!(snapshot.has_self);
    // the profile works: it joins with a new code
    let next = alice.create_contact(&named("Chat"))?;
    let chat = bob.join(&next)?;
    settle(&mut [&mut alice, &mut bob])?;
    assert_eq!(setup_of(&bob, &chat), Setup::Ready);
    Ok(())
}

#[test]
fn an_enrolled_profile_cannot_invite_and_saves_nothing() -> Result<()> {
    const TEXT: &str = "Invitations need a registration on this server; \
                        redeem a voucher";
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    assert!(!alice.snapshot()?.gateways[0].registered);
    let group = alice.create_group("Team")?;
    let code = alice.create_invite(group.clone(), once())?;
    let (mut bob, chat) = from_code(&fixture, "b", &code)?;
    settle(&mut [&mut alice, &mut bob])?;
    let to = alice.root_of_chat(&group)?;
    bob.ask_access(&chat, &to, None)?;
    settle(&mut [&mut alice, &mut bob])?;
    let ask = asks(&alice, &group)[0].id.clone();
    let logs = fixture.shared.count("create_log");
    let chats = alice.snapshot()?.chats.len();
    let error = alice.answer_ask(&group, &ask, true).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoRegistration));
    assert_eq!(error.to_string(), TEXT);
    // the ask is still open, and nothing went to the server
    assert_eq!(asks(&alice, &group)[0].end, None);
    let error = alice.create_invitation_on(0, &named("Chat")).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoRegistration));
    let error = alice.make_right(0, PERSONAL_LIFE).unwrap_err();
    assert_eq!(Problem::from_error(&error), Some(Problem::NoRegistration));
    assert_eq!(fixture.shared.count("create_log"), logs);
    assert_eq!(alice.snapshot()?.chats.len(), chats);
    assert!(seen(&fixture, "make_right").is_empty());
    assert!(seen(&fixture, "balance").is_empty());
    Ok(())
}
