//! The backup of a profile: what an archive holds and what it does not.
mod common;
use anyhow::Result;
use common::devices::{contact, group_of, link, settle, sync_all};
use common::{Fixture, PASSWORD};
use im_core::backup::{BackupKeys, Reader, RecoveryKey};
use im_core::client::{Client, DeviceProblem};
use im_core::vault::{record_get, record_keys, record_put, Vault};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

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

fn unix_now() -> u64 {
    let now = std::time::SystemTime::now();
    now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

const WEEK: u64 = 7 * 24 * 3600;

/// Alice with a contact and a linked phone.
fn two_devices(fixture: &Fixture) -> Result<(Client, Client, Client)> {
    let mut alice = fixture.client("a")?;
    let (mut bob, _) = contact(fixture, &mut alice, "b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    Ok((alice, phone, bob))
}

fn key(byte: u8) -> RecoveryKey {
    RecoveryKey::from_bytes([byte; 32])
}

/// The key ID that a device has, and if it has the key of the roots.
fn held(client: &Client) -> Result<Option<([u8; 8], bool)>> {
    let keys = client.backup_keys()?;
    Ok(keys.map(|keys| (keys.id, keys.roots.is_some())))
}

fn remove(by: &mut Client, primary: bool) -> Result<()> {
    let devices = by.snapshot()?.devices;
    let gone = devices.iter().find(|d| d.primary == primary).unwrap();
    by.remove_device(&gone.leaf, PASSWORD)
}

#[test]
fn each_own_device_gets_the_archive_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let id = key(7).keys().id;
    assert_eq!(held(&phone)?, Some((id, false)));
    let mut tablet = fixture.client("a3")?;
    link(&mut alice, &mut tablet, &mut [&mut phone, &mut bob], "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(held(&tablet)?, Some((id, false)));
    // the key of the phone opens what the phone writes
    let job = phone.archive_job(phone.backup_keys()?.unwrap())?;
    assert!(!parts(&job.write(Vec::new())?)?.is_empty());
    Ok(())
}

#[test]
fn the_roots_key_stays_on_the_primary() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(held(&alice)?.map(|one| one.1), Some(true));
    assert_eq!(held(&phone)?.map(|one| one.1), Some(false));
    Ok(())
}

#[test]
fn only_the_primary_makes_the_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, mut phone, _bob) = two_devices(&fixture)?;
    let error = phone.set_recovery_key(&key(7)).unwrap_err();
    assert_eq!(
        error.downcast_ref::<DeviceProblem>(),
        Some(&DeviceProblem::NotPrimary)
    );
    assert_eq!(held(&phone)?, None);
    let main = alice.snapshot()?.devices[0].name.clone();
    assert_eq!(phone.backup_view()?.primary, Some(main));
    assert_eq!(alice.backup_view()?.primary, None);
    Ok(())
}

#[test]
fn a_device_goes_on_after_the_primary_is_lost() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    drop(alice);
    let job = phone.archive_job(phone.backup_keys()?.unwrap())?;
    assert!(!parts(&job.write(Vec::new())?)?.is_empty());
    remove(&mut phone, true)?;
    settle(&mut [&mut phone, &mut bob])?;
    let view = phone.backup_view()?;
    assert!(view.offer && view.key, "a removed device knows the key");
    phone.set_recovery_key(&key(8))?;
    assert_eq!(held(&phone)?, Some((key(8).keys().id, true)));
    assert!(!phone.backup_view()?.offer);
    Ok(())
}

#[test]
fn a_removal_by_another_device_offers_a_new_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    let mut tablet = fixture.client("a3")?;
    link(&mut alice, &mut tablet, &mut [&mut phone, &mut bob], "Tablet")?;
    let all = &mut [&mut alice, &mut phone, &mut tablet, &mut bob];
    settle(all)?;
    assert!(!alice.backup_view()?.offer);
    let devices = phone.snapshot()?.devices;
    let gone = devices.iter().find(|d| d.name == "Tablet").unwrap();
    phone.remove_device(&gone.leaf, PASSWORD)?;
    settle(&mut [&mut phone, &mut alice, &mut bob])?;
    assert!(alice.backup_view()?.offer);
    assert!(!phone.backup_view()?.offer, "only the primary can do it");
    Ok(())
}

#[test]
fn an_archive_of_one_device_stops_the_reminder_of_the_other() -> Result<()>
{
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let at = unix_now();
    assert!(phone.backup_view_at(at)?.remind);
    alice.archive_written(&key(7).keys().id, at, None)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let view = phone.backup_view_at(at + 60)?;
    assert_eq!((view.remind, view.last), (false, Some(at)));
    assert!(phone.backup_view_at(at + WEEK)?.remind);
    // an archive of another device does not take the place of an own one
    phone.set_backup_folder(Path::new("/backups"))?;
    assert!(phone.backup_view_at(at + 60)?.due);
    Ok(())
}

#[test]
fn a_new_archive_is_due_after_a_week() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, ..) = fixture.pair()?;
    let at = unix_now();
    let folder = Path::new("/backups");
    alice.set_backup_folder(folder)?;
    assert!(!alice.backup_view_at(at)?.due, "no key");
    alice.set_recovery_key(&key(7))?;
    assert!(alice.backup_view_at(at)?.due);
    let file = "tnom-a.tnombackup".to_owned();
    let id = key(7).keys().id;
    alice.archive_written(&id, at, Some(vec![file.clone()]))?;
    assert_eq!(alice.backup_files()?, [file]);
    assert!(!alice.backup_view_at(at + WEEK - 1)?.due);
    assert!(alice.backup_view_at(at + WEEK)?.due);
    assert!(alice.backup_view_at(at - 60)?.due, "the clock went back");
    // an archive of the old key says nothing about the new key
    alice.set_recovery_key(&key(8))?;
    alice.archive_written(&id, at, Some(vec!["old".into()]))?;
    assert!(alice.backup_view_at(at)?.due);
    assert!(alice.backup_files()?.is_empty());
    Ok(())
}

#[test]
fn the_offer_comes_after_the_first_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.saved_chat()?;
    assert!(!alice.backup_view()?.offer);
    contact(&fixture, &mut alice, "b")?;
    let view = alice.backup_view()?;
    assert!(view.offer && !view.key && !view.remind);
    alice.set_recovery_key(&key(7))?;
    assert!(!alice.backup_view()?.offer);
    Ok(())
}

#[test]
fn later_reminds_one_time_after_a_week() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, ..) = fixture.pair()?;
    let at = unix_now();
    let seen = |client: &Client, now: u64| -> Result<(bool, bool)> {
        let view = client.backup_view_at(now)?;
        Ok((view.offer, view.remind))
    };
    assert_eq!(seen(&alice, at)?, (true, false));
    alice.backup_later_at(at)?;
    assert_eq!(seen(&alice, at + WEEK - 1)?, (false, false));
    assert_eq!(seen(&alice, at + WEEK)?, (false, true));
    alice.backup_later_at(at + WEEK)?;
    assert_eq!(seen(&alice, at + 9 * WEEK)?, (false, false));
    Ok(())
}
