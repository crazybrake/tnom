//! The backup of a profile: what an archive holds and what it does not.
mod common;
use anyhow::Result;
use common::devices::{contact, group_of, sync_all};
use common::{Fixture, PASSWORD};
use im_core::backup::{BackupKeys, Reader, RecoveryKey};
use im_core::client::Client;
use im_core::vault::{record_get, record_keys, record_put, Vault};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn keys() -> BackupKeys {
    RecoveryKey::from_bytes([7; 32]).keys()
}

fn archive(client: &Client) -> Result<Vec<u8>> {
    client.archive_job(keys())?.write(Vec::new())
}

fn parts(file: &[u8]) -> Result<Vec<Value>> {
    Reader::new(file, &keys())
        .unwrap()
        .map(|part| Ok(serde_json::from_slice(&part.unwrap())?))
        .collect()
}

/// The chats of an archive.
fn chats(parts: &[Value]) -> Vec<&Value> {
    parts.iter().filter_map(|part| part.get("chat")).collect()
}

/// The texts of the history of one group ID, in the order of the file.
fn texts<'a>(parts: &'a [Value], gid: &Value) -> Vec<&'a str> {
    parts
        .iter()
        .filter_map(|part| part.get("history"))
        .filter(|part| part["gid"] == *gid)
        .flat_map(|part| part["entries"].as_array().unwrap())
        .filter(|entry| entry["event"].is_null())
        .map(|entry| entry["text"].as_str().unwrap())
        .collect()
}

fn vault(fixture: &Fixture, name: &str) -> Result<Vault> {
    Vault::open(&fixture.root.path().join(name), PASSWORD)
}

/// The state and the stored history of a closed profile.
fn stored(fixture: &Fixture, name: &str) -> Result<Vec<Value>> {
    vault(fixture, name)?.transaction(|conn| {
        let mut found =
            vec![record_get(conn, "client-state-v2")?.unwrap()];
        for key in record_keys(conn, "history/")? {
            found.push(record_get(conn, &key)?.unwrap());
        }
        Ok(found)
    })
}

/// Each text in a JSON value, with the name of its nearest field.
fn leaves(value: &Value, field: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::String(text) => {
            found.push((field.to_owned(), text.clone()));
        }
        Value::Array(list) => {
            list.iter().for_each(|one| leaves(one, field, found));
        }
        Value::Object(map) => {
            for (name, one) in map {
                leaves(one, name, found);
            }
        }
        _ => {}
    }
}

#[test]
fn an_archive_holds_each_chat_and_its_names() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, bob_direct) = contact(&fixture, &mut alice, "b")?;
    let direct = alice.snapshot()?.chats[0].id.clone();
    alice.send(direct, "hello")?;
    bob.send(bob_direct, "hi")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), Some("Bob himself"))?;
    bob.send(ids[1].clone(), "to all")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let snapshot = alice.snapshot()?;
    let group = snapshot.chats.iter().find(|c| c.id == ids[0]).unwrap();
    let member = group.members.iter().find(|m| !m.own).unwrap();
    alice.set_alias(ids[0].clone(), &member.id, Some("Bobby"))?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "buy milk")?;

    let parts = parts(&archive(&alice)?)?;
    assert_eq!(parts[0]["manifest"]["chats"], 3);
    assert!(parts[0]["manifest"]["made_at"].as_u64().unwrap() > 0);
    let chats = chats(&parts);
    assert_eq!(chats.len(), 3);
    let named = |label: &str| {
        *chats.iter().find(|chat| chat["label"] == label).unwrap()
    };
    let direct = named("Chat");
    assert_eq!(texts(&parts, &direct["gid"]), ["hello", "hi"]);
    let team = named("Team");
    assert_eq!(texts(&parts, &team["gid"]), ["to all"]);
    let has = |list: &str, name: &str| {
        team[list].as_array().unwrap().iter().any(|one| one[1] == name)
    };
    assert!(has("aliases", "Bobby") && has("own_names", "Bob himself"));
    let notes = chats.iter().find(|chat| chat["saved"] == true).unwrap();
    assert_eq!(texts(&parts, &notes["gid"]), ["buy milk"]);
    Ok(())
}

#[test]
fn an_archive_holds_no_secret() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let direct = alice.snapshot()?.chats[0].id.clone();
    alice.send(direct, "a text to find")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(ids[0].clone(), "one more")?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "a note")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let parts = parts(&archive(&alice)?)?;
    drop(alice);

    // only these fields may hold a text of the archive
    let allowed = [
        "aliases",
        "checked",
        "delivery",
        "device",
        "entries",
        "event",
        "gid",
        "id",
        "kind",
        "label",
        "names",
        "own",
        "own_names",
        "peer",
        "sender",
        "text",
        "title",
    ];
    let mut in_file = Vec::new();
    parts.iter().for_each(|part| leaves(part, "", &mut in_file));
    let fields: BTreeSet<_> =
        in_file.iter().map(|(field, _)| field.as_str()).collect();
    let open: BTreeSet<_> = in_file
        .iter()
        .filter(|(field, _)| {
            let events = ["Joined", "Left", "Removed", "Title", "Role"];
            !allowed.contains(&field.as_str())
                && !events.contains(&field.as_str())
        })
        .collect();
    assert!(open.is_empty(), "{open:?} of {fields:?}");

    // and no secret of the profile is in it under another name
    let mut in_state = Vec::new();
    for value in stored(&fixture, "a")? {
        leaves(&value, "", &mut in_state);
    }
    let secret = |field: &str| {
        ["read", "write", "manage", "secret", "record_token", "pin"]
            .contains(&field)
            || ["endpoint", "enrollment", "name"].contains(&field)
    };
    let secrets: BTreeSet<_> = in_state
        .iter()
        .filter(|(field, text)| secret(field) && text.len() > 8)
        .map(|(_, text)| text.as_str())
        .collect();
    assert!(secrets.len() > 6, "{}", secrets.len());
    let plain = serde_json::to_string(&parts)?;
    assert!(plain.contains("a text to find"));
    for text in secrets {
        assert!(!plain.contains(text), "a secret is in the archive");
    }
    Ok(())
}

#[test]
fn a_deleted_message_and_a_draft_stay_out() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let chat = alice.snapshot()?.chats[0].id.clone();
    alice.send(chat.clone(), "stays")?;
    let gone = alice.send(chat.clone(), "goes away")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    alice.delete_message(chat.clone(), &gone)?;
    alice.set_draft(chat, "not sent")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let parts = parts(&archive(&alice)?)?;
    let gid = &chats(&parts)[0]["gid"];
    assert_eq!(texts(&parts, gid), ["stays"]);
    let plain = serde_json::to_string(&parts)?;
    assert!(!plain.contains("goes away") && !plain.contains("not sent"));
    Ok(())
}

/// Puts a restored chat of an earlier backup into a closed profile.
fn put_restored(fixture: &Fixture, name: &str, text: &str) -> Result<()> {
    let member = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
    vault(fixture, name)?.transaction(|conn| {
        let chat = json!({
            "id": "restored-1", "gid": "b2xk", "saved": false,
            "kind": "direct", "label": "Old friend", "title": "",
            "own": member, "peer": null, "names": [], "own_names": [],
            "aliases": [], "verified": false, "checked": [],
        });
        record_put(conn, "restored/list", &json!([chat]))?;
        let entry = json!({
            "id": "m1", "outgoing": true, "text": text,
            "timestamp": 1, "delivery": "PeerReceived",
        });
        record_put(conn, "restored/restored-1/0", &json!([entry]))
    })
}

#[test]
fn an_archive_keeps_the_restored_chats() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    contact(&fixture, &mut alice, "b")?;
    drop(alice);
    put_restored(&fixture, "a", "long ago")?;
    let alice = fixture.reopen("a")?;
    let parts = parts(&archive(&alice)?)?;
    assert_eq!(parts[0]["manifest"]["chats"], 2);
    let chats = chats(&parts);
    let old = chats.iter().find(|c| c["label"] == "Old friend").unwrap();
    assert_eq!(texts(&parts, &old["gid"]), ["long ago"]);
    Ok(())
}

#[test]
fn a_quiet_sync_decodes_no_restored_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    contact(&fixture, &mut alice, "b")?;
    drop(alice);
    put_restored(&fixture, "a", "long ago")?;
    let mut alice = fixture.reopen("a")?;
    alice.sync()?;
    let before = alice.restored_io();
    alice.sync()?;
    assert_eq!(alice.restored_io(), before);
    Ok(())
}
