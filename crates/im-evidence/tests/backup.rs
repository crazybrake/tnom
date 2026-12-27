//! The backup of a profile: what an archive holds and what it does not.
mod common;
use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use common::devices::{contact, group_of, link, once, settle, sync_all};
use common::{Fixture, PASSWORD};
use im_core::backup::{
    BackupKeys, FileError, Reader, RecoveryKey, Writer,
};
use im_core::client::{open_key_copy, restore, restored_views, ChatView};
use im_core::client::{Client, DeviceProblem, MessageView};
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
    parts_with(file, &keys())
}

fn parts_with(file: &[u8], keys: &BackupKeys) -> Result<Vec<Value>> {
    Reader::new(file, keys)
        .unwrap()
        .map(|part| Ok(serde_json::from_slice(&part.unwrap())?))
        .collect()
}

/// The sealed copy of the roots in an archive that the device writes
/// now with its own keys.
fn copy_of(client: &Client) -> Result<Option<Value>> {
    let keys = client.backup_keys()?.unwrap();
    let file = client.archive_job(keys.clone())?.write(Vec::new())?;
    let parts = parts_with(&file, &keys)?;
    let mut copies = parts.iter().filter_map(|part| part.get("keys"));
    let copy = copies.next().cloned();
    assert!(copies.next().is_none(), "one copy in a file");
    Ok(copy)
}

/// The copy of `copy_of`, opened with the words of `key(byte)`.
fn opened(client: &Client, byte: u8) -> Result<Value> {
    let copy = copy_of(client)?.expect("a copy");
    open_key_copy(&serde_json::to_vec(&copy)?, &key(byte))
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
    alice.set_recovery_key(&key(7))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let parts = parts(&archive(&alice)?)?;
    let copy = opened(&alice, 7)?;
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
        "members",
        "names",
        "own",
        "own_names",
        "peer",
        "sealed",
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
    let mut secrets: BTreeSet<_> = in_state
        .iter()
        .filter(|(field, text)| secret(field) && text.len() > 8)
        .map(|(_, text)| text.as_str())
        .collect();
    let roots = copy["chats"].as_array().unwrap();
    assert_eq!(roots.len(), 2);
    secrets.extend(roots.iter().map(|c| c["root"].as_str().unwrap()));
    assert!(secrets.len() > 6, "{}", secrets.len());
    let plain = serde_json::to_string(&parts)?;
    assert!(plain.contains("a text to find"));
    // the sealed bytes of the copy hold no secret as it is
    let sealed = parts.iter().find_map(|part| part.get("keys")).unwrap();
    let sealed = &sealed["sealed"];
    let sealed = URL_SAFE_NO_PAD.decode(sealed.as_str().unwrap())?;
    let holds = |secret: &[u8]| {
        sealed.windows(secret.len()).any(|part| part == secret)
    };
    for text in secrets {
        assert!(!plain.contains(text), "a secret is in the archive");
        assert!(!holds(text.as_bytes()), "a secret is in the copy");
        if let Ok(bytes) = URL_SAFE_NO_PAD.decode(text) {
            assert!(!holds(&bytes), "a secret is in the copy");
        }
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
fn an_archive_has_a_message_once() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, _bob, file) = full_profile(&fixture)?;
    drop(alice);
    // a chat is live again, but its old entries still wait
    let mut other = new_vault(&fixture, "new")?;
    restore(&mut other, &file[..], &key(7))?;
    let records = other.transaction(|conn| {
        let read = |key: String| -> Result<(String, Value)> {
            let value = record_get(conn, &key)?.unwrap();
            Ok((key, value))
        };
        let keys = record_keys(conn, "restored/")?.into_iter();
        keys.map(read).collect::<Result<Vec<_>>>()
    })?;
    vault(&fixture, "a")?.transaction(|conn| {
        records.iter().try_for_each(|(k, v)| record_put(conn, k, v))
    })?;
    let alice = fixture.reopen("a")?;
    let parts = parts(&archive(&alice)?)?;
    let direct = chats(&parts).into_iter().find(|c| c["label"] == "Chat");
    assert_eq!(texts(&parts, &direct.unwrap()["gid"]), ["one", "two"]);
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
    phone.set_recovery_key_with_loss(&key(8))?;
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
fn the_old_files_go_after_the_first_file_with_the_new_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, ..) = fixture.pair()?;
    let at = unix_now();
    let old = |client: &Client| -> Result<bool> {
        Ok(client.backup_view_at(at)?.destroy_old)
    };
    alice.set_recovery_key(&key(7))?;
    alice.archive_written(&key(7).keys().id, at, None)?;
    assert!(!old(&alice)?, "the first key has no old files");
    alice.set_recovery_key(&key(8))?;
    alice.set_backup_folder(Path::new("/backups"))?;
    assert!(!old(&alice)?, "no file with the new key");
    // the client can stop before the file is there
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    alice.archive_written(&key(7).keys().id, at, None)?;
    assert!(!old(&alice)?, "a late file of the old key");
    alice.archive_written(&key(8).keys().id, at, None)?;
    assert!(old(&alice)?);
    alice.archive_written(&key(8).keys().id, at + 1, None)?;
    assert!(!old(&alice)?, "one time");
    // after a loss the old files are the only way to some chats, also
    // when later keys lose nothing
    assert!(!alice.backup_view_at(at)?.keep_old);
    alice.set_recovery_key_with_loss(&key(9))?;
    for (number, byte) in [(2, 9), (3, 10), (4, 11)] {
        if byte > 9 {
            alice.set_recovery_key(&key(byte))?;
        }
        alice.archive_written(&key(byte).keys().id, at + number, None)?;
        assert!(!old(&alice)?, "key {byte}");
        assert!(alice.backup_view_at(at)?.keep_old, "key {byte}");
        drop(alice);
        alice = fixture.reopen("a")?;
    }
    Ok(())
}

/// The words of a key with a loss open a copy that knows of the loss.
#[test]
fn a_restore_still_keeps_the_files_of_before_a_loss() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, ..) = fixture.pair()?;
    alice.set_recovery_key(&key(7))?;
    alice.set_recovery_key_with_loss(&key(8))?;
    let job = alice.archive_job(alice.backup_keys()?.unwrap())?;
    let file = job.write(Vec::new())?;
    drop(alice);
    let mut vault = new_vault(&fixture, "new")?;
    assert!(restore(&mut vault, &file[..], &key(8))?.profile);
    let mut client = Client::open(vault, fixture.connector())?;
    assert!(client.backup_view()?.keep_old);
    client.set_recovery_key(&key(9))?;
    client.archive_written(&key(9).keys().id, unix_now(), None)?;
    let view = client.backup_view()?;
    assert!(view.keep_old && !view.destroy_old);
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

#[test]
fn an_archive_keeps_the_history_before_a_removal() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.send(ids[1].clone(), "before")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let team = chat_named(&alice.snapshot()?.chats, "Team");
    let member = team.members.iter().find(|m| !m.own).unwrap();
    alice.remove_member(ids[0].clone(), &member.id)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let code = alice.create_invite(ids[0].clone(), once())?;
    let again = bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    bob.send(again, "after")?;
    let parts = parts(&archive(&bob)?)?;
    let team = chats(&parts);
    assert_eq!(team.len(), 1);
    assert_eq!(texts(&parts, &team[0]["gid"]), ["before", "after"]);
    Ok(())
}

#[test]
fn a_removed_device_does_not_end_the_weekly_reminder() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    remove(&mut alice, false)?;
    settle(&mut [&mut alice, &mut bob])?;
    let at = unix_now();
    assert!(alice.backup_view_at(at)?.offer);
    alice.backup_later_at(at)?;
    assert!(!alice.backup_view_at(at + WEEK - 1)?.remind);
    assert!(alice.backup_view_at(at + WEEK)?.remind);
    alice.backup_later_at(at + WEEK)?;
    assert!(alice.backup_view_at(at + 2 * WEEK)?.remind);
    alice.backup_later_at(at + 2 * WEEK)?;
    assert!(!alice.backup_view_at(at + 3 * WEEK - 1)?.remind);
    assert!(alice.backup_view_at(at + 3 * WEEK)?.remind);
    Ok(())
}

#[test]
fn a_device_that_updates_later_gets_the_archive_key() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    drop(phone);
    // an old build dropped the event and has no such record
    vault(&fixture, "a2")?
        .transaction(|conn| record_put(conn, "backup", &json!({})))?;
    let mut phone = fixture.reopen("a2")?;
    settle(&mut [&mut phone, &mut alice, &mut bob])?;
    assert_eq!(held(&phone)?, Some((key(7).keys().id, false)));
    Ok(())
}

fn new_vault(fixture: &Fixture, name: &str) -> Result<Vault> {
    Vault::create(&fixture.root.path().join(name), PASSWORD)
}

/// All record keys of a vault.
fn record_names(vault: &mut Vault) -> Result<Vec<String>> {
    vault.transaction(|conn| record_keys(conn, ""))
}

/// What a person reads of a message.
fn read(message: &MessageView) -> impl PartialEq + std::fmt::Debug {
    (
        (message.id.clone(), message.text.clone(), message.outgoing),
        (message.timestamp, message.sender.clone()),
        (message.sender_own_name.clone(), message.event.clone()),
    )
}

fn chat_named(chats: &[ChatView], label: &str) -> ChatView {
    let found = chats.iter().find(|chat| chat.label == label);
    found.unwrap_or_else(|| panic!("no chat {label}")).clone()
}

fn lines(chat: &ChatView) -> Vec<String> {
    let texts = chat.messages.iter().filter(|m| m.event.is_none());
    texts.map(|m| m.text.clone()).collect()
}

/// Alice with a direct chat, a group with names, and a note; and her
/// archive.
fn full_profile(fixture: &Fixture) -> Result<(Client, Client, Vec<u8>)> {
    let mut alice = fixture.client("a")?;
    let (mut bob, bob_direct) = contact(fixture, &mut alice, "b")?;
    let direct = alice.snapshot()?.chats[0].id.clone();
    alice.send(direct, "one")?;
    alice.sync()?;
    bob.sync()?;
    bob.send(bob_direct, "two")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(ids[1].clone(), Some("Bob himself"))?;
    bob.send(ids[1].clone(), "to all")?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "buy milk")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let group = chat_named(&alice.snapshot()?.chats, "Team");
    let member = group.members.iter().find(|m| !m.own).unwrap();
    alice.set_alias(ids[0].clone(), &member.id, Some("Bobby"))?;
    let file = archive(&alice)?;
    Ok((alice, bob, file))
}

#[test]
fn a_restore_gives_the_history_with_no_server() -> Result<()> {
    let fixture = Fixture::new()?;
    let (alice, _bob, file) = full_profile(&fixture)?;
    let mut vault = new_vault(&fixture, "new")?;
    assert_eq!(restore(&mut vault, &file[..], &key(7))?.chats, 3);
    drop(vault);
    let vault = self::vault(&fixture, "new")?;
    let restored = restored_views(&vault)?;
    let before = alice.snapshot()?.chats;
    assert_eq!(restored.len(), 3);
    for label in ["Chat", "Team", "Saved messages"] {
        let (old, new) =
            (chat_named(&before, label), chat_named(&restored, label));
        assert!(new.restored && !old.restored);
        assert_eq!((old.kind, &old.title), (new.kind, &new.title));
        let all = |chat: &ChatView| {
            chat.messages.iter().map(read).collect::<Vec<_>>()
        };
        assert_eq!(all(&old), all(&new), "{label}");
        assert!(!lines(&new).is_empty());
    }
    let team = chat_named(&restored, "Team");
    let said = team.messages.iter().find(|m| m.text == "to all").unwrap();
    assert_eq!(said.sender.as_deref(), Some("Bobby"));
    Ok(())
}

#[test]
fn a_cut_file_changes_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, _bob, file) = full_profile(&fixture)?;
    let mut vault = new_vault(&fixture, "new")?;
    let before = record_names(&mut vault)?;
    for size in [4, 30, 60, file.len() / 2, file.len() - 1] {
        assert!(restore(&mut vault, &file[..size], &key(7)).is_err());
        assert_eq!(record_names(&mut vault)?, before, "{size}");
    }
    Ok(())
}

#[test]
fn each_failure_has_its_text() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut vault = new_vault(&fixture, "new")?;
    let file = archive(&fixture.client("a")?)?;
    let mut failure = |file: &[u8], words: u8| {
        let error = restore(&mut vault, file, &key(words)).unwrap_err();
        let problem = *error.downcast_ref::<FileError>().unwrap();
        (problem, error.to_string())
    };
    assert_eq!(
        failure(b"a holiday picture", 7),
        (FileError::NotABackup, "Not a tnom backup file".into())
    );
    let mut newer = file.clone();
    newer[9] = 2;
    let update = "This backup is from a newer tnom. Update tnom first";
    assert_eq!(failure(&newer, 7), (FileError::Newer, update.into()));
    let other = "These words are of another backup";
    assert_eq!(failure(&file, 8), (FileError::OtherKey, other.into()));
    let damaged = "The backup file is damaged or not complete";
    let cut = &file[..file.len() - 1];
    assert_eq!(failure(cut, 7), (FileError::Damaged, damaged.into()));
    Ok(())
}

/// An archive of these parts.
fn made_of(parts: &[Value]) -> Result<Vec<u8>> {
    let mut writer = Writer::new(Vec::new(), &keys())?;
    for part in parts {
        writer.part(&serde_json::to_vec(part)?)?;
    }
    writer.finish()
}

#[test]
fn a_part_of_a_later_version_is_skipped_or_asks_for_an_update(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, _bob, file) = full_profile(&fixture)?;
    let mut parts = parts(&file)?;
    parts[0]["manifest"]["later"] = json!(1);
    parts.insert(1, json!({"later": {"a": 1}}));
    let mut vault = new_vault(&fixture, "new")?;
    assert_eq!(
        restore(&mut vault, &made_of(&parts)?[..], &key(7))?.chats,
        3
    );
    let history = parts.iter_mut().find(|p| p.get("history").is_some());
    history.unwrap()["history"]["entries"][0]["event"] =
        json!({"Later": 1});
    let error =
        restore(&mut vault, &made_of(&parts)?[..], &key(7)).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&FileError::Newer));
    assert_eq!(restored_views(&vault)?.len(), 3, "the first one stays");
    Ok(())
}

#[test]
fn the_setup_goes_on_after_a_restore() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, file) = full_profile(&fixture)?;
    let restored = |name: &str| -> Result<Vault> {
        let mut vault = new_vault(&fixture, name)?;
        restore(&mut vault, &file[..], &key(7))?;
        Ok(vault)
    };
    let client = Client::initialize_with_voucher(
        restored("n1")?,
        fixture.connector(),
        &fixture.voucher(),
    )?;
    let chats = client.snapshot()?.chats;
    assert_eq!(chats.iter().filter(|chat| chat.restored).count(), 3);
    let code = alice.create_contact(&common::named("New"))?;
    let (client, joined) = Client::start_from_code(
        restored("n2")?,
        fixture.connector(),
        &code,
    )?;
    joined?;
    let chats = client.snapshot()?.chats;
    assert_eq!(chats.iter().filter(|chat| chat.restored).count(), 3);
    assert_eq!(chats.len(), 4);
    assert!(!client.backup_view()?.key, "the old key does not come");
    Ok(())
}

/// A new profile of a voucher with the restored chats of `file`.
fn restored_client(fixture: &Fixture, file: &[u8]) -> Result<Client> {
    let mut vault = new_vault(fixture, "new")?;
    restore(&mut vault, file, &key(7))?;
    let voucher = fixture.voucher();
    Client::initialize_with_voucher(vault, fixture.connector(), &voucher)
}

#[test]
fn a_restored_chat_sends_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, _bob, file) = full_profile(&fixture)?;
    let mut client = restored_client(&fixture, &file)?;
    client.sync()?;
    let shape = |chats: &[ChatView]| -> Vec<_> {
        let one = |c: &ChatView| (c.id.clone(), c.label.clone(), lines(c));
        chats.iter().map(one).collect()
    };
    let before = client.snapshot()?.chats;
    let team = chat_named(&before, "Team");
    let id = team.id.clone();
    let message = team.messages.last().unwrap().id.clone();
    assert!(client.send(id.clone(), "hello?").is_err());
    assert!(client.delete_message(id.clone(), &message).is_err());
    assert!(client.rename(id.clone(), "Other").is_err());
    let once = common::devices::once();
    assert!(client.create_invite(id.clone(), once).is_err());
    assert_eq!(shape(&client.snapshot()?.chats), shape(&before));
    // the person can remove it here
    client.delete_here(id.clone())?;
    let left = client.snapshot()?.chats;
    assert!(left.iter().all(|chat| chat.id != id));
    assert_eq!(left.len(), before.len() - 1);
    drop(client);
    let names = record_names(&mut vault(&fixture, "new")?)?;
    assert!(names.iter().all(|name| !name.contains(&id)));
    Ok(())
}

#[test]
fn a_linked_chat_takes_its_restored_history() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, file) = full_profile(&fixture)?;
    alice.set_link_pause(Duration::ZERO);
    let direct = chat_named(&alice.snapshot()?.chats, "Chat");
    // only the archive still has this one
    let first = direct.messages.iter().position(|m| m.text == "one");
    alice.delete_here_entry(&direct.id, first.unwrap())?;
    alice.send(direct.id, "after the archive")?;
    let mut vault = new_vault(&fixture, "new")?;
    restore(&mut vault, &file[..], &key(7))?;
    let code = alice.link_device(PASSWORD)?;
    let (mut phone, _) = Client::initialize_from_link(
        vault,
        fixture.connector(),
        &code,
        "Phone",
    )?;
    assert_eq!(phone.snapshot()?.chats.len(), 3);
    alice.sync()?;
    alice.confirm_link(true)?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
    }
    let chats = phone.snapshot()?.chats;
    let labels: Vec<_> = chats.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(chats.len(), 3, "{labels:?}");
    assert!(chats.iter().all(|chat| !chat.restored));
    let direct = chat_named(&chats, "Chat");
    assert_eq!(lines(&direct), ["one", "two", "after the archive"]);
    assert_eq!(lines(&chat_named(&chats, "Team")), ["to all"]);
    let notes = chat_named(&chats, "Saved messages");
    assert_eq!(lines(&notes), ["buy milk"]);
    drop(phone);
    let names = record_names(&mut self::vault(&fixture, "new")?)?;
    assert!(names.iter().all(|name| !name.starts_with("restored/")));
    Ok(())
}

#[test]
fn restored_notes_move_into_the_saved_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, _bob, file) = full_profile(&fixture)?;
    let mut client = restored_client(&fixture, &file)?;
    let saved = client.saved_chat()?;
    client.send(saved, "a new note")?;
    client.sync()?;
    let chats = client.snapshot()?.chats;
    let notes: Vec<_> =
        chats.iter().filter(|c| c.label == "Saved messages").collect();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].saved && !notes[0].restored);
    assert_eq!(lines(notes[0]), ["buy milk", "a new note"]);
    // the other two chats stay as they are
    assert_eq!(chats.iter().filter(|chat| chat.restored).count(), 2);
    Ok(())
}

#[test]
fn each_own_device_writes_the_copy_of_the_primary() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    alice.set_link_pause(Duration::ZERO);
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    group_of(&mut [&mut alice, &mut bob])?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "a note")?;
    alice.set_recovery_key(&key(7))?;
    alice.sync()?;
    let mut phone = fixture.client("a2")?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;

    // the copy came with the archive key, as nothing changed since
    assert_eq!(held(&phone)?, Some((key(7).keys().id, false)));
    let sealed = copy_of(&phone)?.expect("a copy");
    assert_eq!(copy_of(&alice)?.as_ref(), Some(&sealed));
    let sealed = serde_json::to_vec(&sealed)?;
    let error = open_key_copy(&sealed, &key(8)).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&FileError::OtherKey));

    let copy = opened(&phone, 7)?;
    let copied = copy["chats"].as_array().unwrap();
    assert_eq!(copied.len(), 2, "the notes are no chat to come back to");
    let file = archive(&phone)?;
    let mut new = new_vault(&fixture, "new")?;
    assert_eq!(restore(&mut new, &file[..], &key(7))?.chats, 3);
    let parts = parts(&file)?;
    for chat in chats(&parts).iter().filter(|c| c["saved"] == false) {
        let one = copied.iter().find(|c| c["gid"] == chat["gid"]).unwrap();
        assert_eq!(one["public"], chat["own"], "the root of the person");
        assert_eq!(one["kind"], chat["kind"]);
        assert_eq!(one["peer"], chat["peer"]);
        assert_eq!(one["server"], 0);
    }
    drop(alice);
    let state = fixture.read_state("a")?;
    let list = state["chats"].as_array().unwrap();
    for (chat, one) in
        list.iter().filter(|c| c["saved"] == false).zip(copied)
    {
        for field in ["log", "manage", "creator"] {
            assert!(chat[field] == one[field], "{field}");
        }
    }
    let (server, gateway) = (&copy["servers"][0], &state["gateways"][0]);
    assert!(server["registration"].is_string());
    assert!(server["registration"] == gateway["registration"]);
    assert!(server["pin"] == gateway["connection"]["pin"]);
    assert_eq!(server["endpoint"], gateway["connection"]["endpoint"]);
    Ok(())
}

#[test]
fn a_new_copy_comes_after_a_change() -> Result<()> {
    let fixture = Fixture::new()?;
    let second = fixture.second()?;
    let mut alice = fixture.voucher_client("a")?;
    alice.set_recovery_key(&key(7))?;
    let (mut bob, bob_direct) = contact(&fixture, &mut alice, "b")?;
    let direct = alice.snapshot()?.chats[0].id.clone();
    let mut carol = fixture.client("c")?;
    let mut last = copy_of(&alice)?;
    // true when the file has another copy than at the last look
    let mut changed = |alice: &Client| -> Result<bool> {
        let copy = copy_of(alice)?;
        let later = copy.as_ref().unwrap()["at"].as_u64()
            > last.as_ref().unwrap()["at"].as_u64();
        assert_eq!(copy != last, later, "a new copy has a later time");
        last = copy;
        Ok(later)
    };

    alice.send(direct.clone(), "hello")?;
    bob.send(bob_direct, "hi")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(!changed(&alice)?, "a message");

    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    assert!(changed(&alice)?, "a new chat");
    let write = |alice: &Client| -> Result<Value> {
        Ok(opened(alice, 7)?["chats"][1]["log"]["write"].clone())
    };
    let before = write(&alice)?;

    let gone = carol.root_of_chat(&ids[2])?;
    alice.remove_member(ids[0].clone(), &gone)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    assert!(changed(&alice)?, "new tokens");
    assert!(write(&alice)? != before);

    alice.redeem(&second.voucher())?;
    alice.sync()?;
    assert!(changed(&alice)?, "a second server");
    let servers = opened(&alice, 7)?["servers"].clone();
    assert_eq!(servers.as_array().unwrap().len(), 2);
    assert_eq!(servers[1]["endpoint"], second.connection.endpoint);

    alice.leave(direct)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert!(changed(&alice)?, "a left chat");
    assert_eq!(opened(&alice, 7)?["chats"].as_array().unwrap().len(), 1);

    alice.set_recovery_key(&key(8))?;
    assert_eq!(opened(&alice, 8)?["chats"].as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn the_copy_has_the_highest_number_of_the_own_links() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    alice.set_link_pause(Duration::ZERO);
    let (mut bob, _) = contact(&fixture, &mut alice, "b")?;
    let chat = alice.snapshot()?.chats[0].id.clone();
    alice.set_recovery_key(&key(7))?;
    let number = |client: &Client| -> Result<u64> {
        Ok(opened(client, 7)?["chats"][0]["number"].as_u64().unwrap())
    };
    assert_eq!(number(&alice)?, 0);
    let mut phone = fixture.client("a2")?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let first = number(&alice)?;
    assert!(first > 0);
    assert_eq!(alice.link_numbers(&chat)?, [0, first]);
    // the clock went back, so only the number tells of the new link
    Client::set_clock_at(first - 1000);
    let mut tablet = fixture.client("a3")?;
    let others = &mut [&mut phone, &mut bob];
    link(&mut alice, &mut tablet, others, "Tablet")?;
    settle(&mut [&mut alice, &mut phone, &mut tablet, &mut bob])?;
    assert_eq!(alice.link_numbers(&chat)?, [0, first, first + 1]);
    for device in [&alice, &phone, &tablet] {
        assert_eq!(number(device)?, first + 1);
    }
    // a pass with no new link makes no new copy
    let copy = copy_of(&alice)?;
    alice.sync()?;
    assert_eq!(copy_of(&alice)?, copy);
    Ok(())
}

const HOUR: u64 = 3600;

#[test]
fn a_file_is_due_soon_after_a_new_chat() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, ..) = fixture.pair()?;
    let id = key(7).keys().id;
    alice.set_recovery_key(&key(7))?;
    alice.sync()?;
    // with no folder the person gets a reminder
    let at = unix_now() + 10;
    alice.archive_written(&id, at, None)?;
    assert!(!alice.backup_view_at(at + WEEK - 1)?.remind);
    Client::advance_clock(20);
    contact(&fixture, &mut alice, "c")?;
    let view = alice.backup_view_at(at + 20)?;
    assert!(view.remind && view.late);

    let folder = Path::new("/backups");
    alice.set_backup_folder(folder)?;
    let at = unix_now() + 40;
    alice.archive_written(&id, at, Some(vec!["one".into()]))?;
    assert!(!alice.backup_view_at(at + WEEK - 1)?.due, "no change");
    Client::advance_clock(40);
    contact(&fixture, &mut alice, "d")?;
    assert!(!alice.backup_view_at(at + HOUR - 60)?.due);
    assert!(alice.backup_view_at(at + HOUR)?.due);
    alice.archive_written(&id, at + HOUR, Some(vec!["two".into()]))?;
    alice.sync()?;
    assert!(!alice.backup_view_at(at + HOUR + WEEK - 1)?.due);
    Ok(())
}

#[test]
fn a_new_chat_counts_on_each_own_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    let id = key(7).keys().id;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let at = unix_now() + 10;
    phone.archive_written(&id, at, None)?;
    assert!(!phone.backup_view_at(at + 60)?.remind);
    Client::advance_clock(20);
    let (mut carol, _) = contact(&fixture, &mut alice, "c")?;
    // the phone writes a file before it reads of the new copy
    phone.set_backup_folder(Path::new("/backups"))?;
    phone.archive_written(&id, at + 30, Some(vec!["one".into()]))?;
    Client::advance_clock(40);
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert!(!phone.backup_view_at(at + 30 + HOUR - 60)?.due);
    assert!(phone.backup_view_at(at + 30 + HOUR)?.due);
    assert_eq!(copy_of(&phone)?, copy_of(&alice)?);
    // and the Mac that has no folder reminds of the chat
    let mut dave = fixture.client("d")?;
    alice.archive_written(&id, at + 70, None)?;
    Client::advance_clock(60);
    let code = phone.create_contact(&common::named("Dave"))?;
    dave.join(&code)?;
    let all = &mut [&mut alice, &mut phone, &mut dave];
    settle(all)?;
    assert!(alice.backup_view_at(at + 120)?.remind);
    Ok(())
}

/// Changes the stored backup record of a closed profile.
fn edit_backup(
    fixture: &Fixture,
    name: &str,
    change: impl FnOnce(&mut Value),
) -> Result<()> {
    vault(fixture, name)?.transaction(|conn| {
        let mut record: Value = record_get(conn, "backup")?.unwrap();
        change(&mut record);
        record_put(conn, "backup", &record)
    })
}

#[test]
fn a_copy_of_an_old_key_goes_into_no_file() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    alice.set_recovery_key(&key(7))?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert!(copy_of(&phone)?.is_some());
    alice.set_recovery_key(&key(8))?;
    drop(alice);
    // with no key of the roots the primary sends only the archive key
    let mut roots = Value::Null;
    edit_backup(&fixture, "a", |record| {
        roots = record["keys"]["roots"].take();
        record["copy"].take();
        record["copy_of"].take();
    })?;
    let mut alice = fixture.reopen("a")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(held(&phone)?, Some((key(8).keys().id, false)));
    assert!(copy_of(&phone)?.is_none());
    drop(alice);
    edit_backup(&fixture, "a", |record| record["keys"]["roots"] = roots)?;
    let mut alice = fixture.reopen("a")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    assert_eq!(opened(&phone, 8)?["chats"].as_array().unwrap().len(), 1);
    Ok(())
}

#[test]
fn the_first_file_after_a_new_key_has_the_copy() -> Result<()> {
    // one device
    let fixture = Fixture::new()?;
    let (mut alice, ..) = fixture.pair()?;
    let count = |copy: Value| copy["chats"].as_array().unwrap().len();
    for byte in [7, 8] {
        alice.set_recovery_key(&key(byte))?;
        assert_eq!(count(opened(&alice, byte)?), 1);
    }
    // two devices: the other one gets the key first, then the copy
    let fixture = Fixture::new()?;
    let (mut alice, mut phone, mut bob) = two_devices(&fixture)?;
    for byte in [7, 8] {
        alice.set_recovery_key(&key(byte))?;
        assert_eq!(count(opened(&alice, byte)?), 1);
        settle(&mut [&mut alice, &mut phone, &mut bob])?;
        assert_eq!(count(opened(&phone, byte)?), 1);
        assert_eq!(copy_of(&phone)?, copy_of(&alice)?);
    }
    Ok(())
}

#[test]
fn a_file_of_the_second_of_a_new_chat_is_not_enough() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, ..) = fixture.pair()?;
    let id = key(7).keys().id;
    alice.set_recovery_key(&key(7))?;
    // the chats of before the key are not new
    let at = unix_now();
    alice.archive_written(&id, at, None)?;
    assert!(!alice.backup_view_at(at + 60)?.remind);
    contact(&fixture, &mut alice, "c")?;
    drop(alice);
    let mut times = [0; 2];
    edit_backup(&fixture, "a", |record| {
        times =
            ["chat_at", "copy_at"].map(|f| record[f].as_u64().unwrap());
        record["last_any"].take();
    })?;
    let [chat, copy] = times;
    let mut alice = fixture.reopen("a")?;
    let remind = |alice: &Client| -> Result<bool> {
        Ok(alice.backup_view_at(chat + 60)?.remind)
    };
    alice.archive_written(&id, chat, None)?;
    assert!(remind(&alice)?);
    alice.archive_written(&id, chat + 1, None)?;
    assert!(!remind(&alice)?);
    alice.set_backup_folder(Path::new("/backups"))?;
    let due = |alice: &Client, at: u64| -> Result<bool> {
        Ok(alice.backup_view_at(at + HOUR)?.due)
    };
    alice.archive_written(&id, copy, Some(vec!["one".into()]))?;
    assert!(due(&alice, copy)?);
    alice.archive_written(&id, copy + 1, Some(vec!["two".into()]))?;
    assert!(!due(&alice, copy + 1)?);
    Ok(())
}
