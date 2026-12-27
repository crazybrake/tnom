//! Stored samples of release data (`samples/<version>/`): a server
//! vault, profiles, and the requests that the clients sent. Each build
//! opens each sample, migrates it, and works with it (release.md,
//! scenarios 12 and 14). `make_samples` writes a new one at a release.
mod common;
use anyhow::{ensure, Context, Result};
use common::devices::{from_link, group_of, settle, texts};
use common::{named, set_server_clock_at, Fixture, PASSWORD};
use im_core::backup::{FileError, Reader, RecoveryKey};
use im_core::client::{
    open_key_copy, restore, restored_views, ChatView, Client, ReturnState,
};
use im_core::vault::Vault;
use im_server::QueueService;
use im_wire::{Code, Fixed, Operation, Outcome, Request, Token};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The unix seconds of the server clock when a sample was made.
fn made_at(sample: &Path) -> Result<u64> {
    let made: serde_json::Value =
        serde_json::from_slice(&fs::read(sample.join("sample.json"))?)?;
    made["made_at"].as_u64().context("made_at")
}

fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples")
}

fn samples() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(samples_dir())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.join("sample.json").is_file())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

// Copies a tree; the copy is private (0700 and 0600), as a vault wants,
// since git keeps no file mode.
fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    fs::set_permissions(to, fs::Permissions::from_mode(0o700))?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else if entry.file_name() != "profile.lock" {
            fs::copy(entry.path(), &target)?;
            fs::set_permissions(
                &target,
                fs::Permissions::from_mode(0o600),
            )?;
        }
    }
    Ok(())
}

fn open(fixture: &Fixture, root: &Path, name: &str) -> Result<Client> {
    let path = root.join("profiles").join(name);
    Client::open(Vault::open(&path, PASSWORD)?, fixture.connector())
        .with_context(|| format!("profile {name}"))
}

fn chat_named(client: &Client, label: &str) -> Result<String> {
    client
        .snapshot()?
        .chats
        .iter()
        .find(|chat| chat.label == label)
        .map(|chat| chat.id.clone())
        .with_context(|| format!("no chat {label}"))
}

// The rows of each table of a server vault, after its steps ran.
fn table_rows(server: &Path) -> Result<BTreeMap<String, i64>> {
    drop(QueueService::new(Vault::open(server, PASSWORD)?, None)?);
    let mut vault = Vault::open(server, PASSWORD)?;
    vault.transaction(|conn| {
        let mut statement = conn.prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             ORDER BY name",
        )?;
        let names = statement
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut rows = BTreeMap::new();
        for name in names {
            let count: i64 = conn.query_row(
                &format!("SELECT count(*) FROM \"{name}\""),
                [],
                |row| row.get(0),
            )?;
            rows.insert(name, count);
        }
        Ok(rows)
    })
}

// After its steps, the server vault is at version 2 and the table
// `daily` has the traffic columns.
fn has_traffic_columns(server: &Path) -> Result<()> {
    let mut vault = Vault::open(server, PASSWORD)?;
    vault.transaction(|conn| {
        let version: i64 =
            conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(version == 2, "server schema {version}");
        conn.query_row(
            "SELECT coalesce(sum(new_logs + appends), 0) FROM daily",
            [],
            |row| row.get::<_, i64>(0),
        )?;
        Ok(())
    })
}

fn has_text(client: &Client, chat: &str, text: &str) -> Result<bool> {
    Ok(texts(client, chat)?.iter().any(|(t, _)| t == text))
}

/// Writes a sample to `TNOM_SAMPLES_OUT`, with `TNOM_SAMPLES_VERSION`
/// and `TNOM_SAMPLES_COMMIT`. Run at a release (docs/release.md).
#[test]
#[ignore]
fn make_samples() -> Result<()> {
    let out = PathBuf::from(
        std::env::var("TNOM_SAMPLES_OUT").context("TNOM_SAMPLES_OUT")?,
    );
    ensure!(!out.exists(), "{} exists", out.display());
    let fixture = Fixture::new()?;
    // each person starts by a voucher, as in release 0.1
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.voucher_client("b")?;
    let code = alice.create_contact(&named("Chat"))?;
    let b_chat = bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    let a_chat = chat_named(&alice, "Chat")?;
    alice.send(a_chat.clone(), "hello bob")?;
    let gone = alice.send(a_chat.clone(), "a deleted text")?;
    alice.sync()?;
    bob.sync()?;
    bob.send(b_chat.clone(), "hi alice")?;
    alice.delete_message(a_chat.clone(), &gone)?;
    alice.rename(a_chat.clone(), "Bob")?;
    let mut carol = fixture.voucher_client("c")?;
    let groups = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.set_own_name(groups[0].clone(), Some("Alice"))?;
    alice.send(groups[0].clone(), "hello club")?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "a saved note")?;
    settle(&mut [&mut alice, &mut bob, &mut carol])?;
    alice.set_link_pause(Duration::ZERO);
    let code = alice.link_device(PASSWORD)?;
    let (mut phone, _) = from_link(&fixture, "a2", &code)?;
    alice.sync()?;
    alice.confirm_link(true)?;
    for _ in 0..3 {
        settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    }
    ensure!(has_text(&phone, &chat_named(&phone, "Bob")?, "hello bob")?);
    let frames: Vec<String> = fixture.shared.seen.lock().unwrap().clone();
    drop((alice, bob, carol, phone));
    fs::create_dir_all(out.join("server"))?;
    fixture.write_identity(&out.join("server/identity.json"))?;
    let root = fixture.into_root();
    copy(&root.path().join("s"), &out.join("server/vault"))?;
    for (from, to) in [("a", "alice"), ("b", "bob"), ("c", "carol")]
        .into_iter()
        .chain([("a2", "alice-2")])
    {
        copy(&root.path().join(from), &out.join("profiles").join(to))?;
    }
    fs::write(
        out.join("frames.json"),
        serde_json::to_vec_pretty(&frames)?,
    )?;
    let tables = table_rows(&out.join("server/vault"))?;
    let var = |name: &str| {
        std::env::var(name).unwrap_or_else(|_| "unknown".into())
    };
    let made = serde_json::json!({
        "version": var("TNOM_SAMPLES_VERSION"),
        "commit": var("TNOM_SAMPLES_COMMIT"),
        "made_at": common::server_now(),
        "tables": tables,
    });
    fs::write(out.join("sample.json"), serde_json::to_vec_pretty(&made)?)?;
    Ok(())
}

/// The recovery key of the stored archives: a value for tests only.
fn archive_key() -> RecoveryKey {
    RecoveryKey::from_bytes([7; 32])
}

/// Writes a stored archive to the file `TNOM_ARCHIVE_OUT`. Run when the
/// version or the parts of the archive change (docs/release.md). Its
/// keys and tokens belong to a test server that ends with this test.
#[test]
#[ignore]
fn make_archive() -> Result<()> {
    let out = PathBuf::from(
        std::env::var("TNOM_ARCHIVE_OUT").context("TNOM_ARCHIVE_OUT")?,
    );
    ensure!(!out.exists(), "{} exists", out.display());
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.client("b")?;
    let code = alice.create_contact(&named("Bob"))?;
    let b_chat = bob.join(&code)?;
    settle(&mut [&mut alice, &mut bob])?;
    alice.send(chat_named(&alice, "Bob")?, "hello bob")?;
    alice.sync()?;
    bob.sync()?;
    bob.send(b_chat, "hi alice")?;
    let groups = group_of(&mut [&mut alice, &mut bob])?;
    bob.set_own_name(groups[1].clone(), Some("Bob himself"))?;
    bob.send(groups[1].clone(), "hello team")?;
    settle(&mut [&mut alice, &mut bob])?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "a saved note")?;
    alice.set_recovery_key(&archive_key())?;
    settle(&mut [&mut alice, &mut bob])?;
    let keys = alice.backup_keys()?.context("a recovery key")?;
    let job = alice.archive_job(keys)?;
    fs::write(out, job.write(Vec::new())?)?;
    Ok(())
}

// The history of each stored archive.
fn shows_the_history(chats: &[ChatView]) {
    let lines = |label: &str| -> Vec<(String, Option<String>)> {
        let chat = chats.iter().find(|chat| chat.label == label);
        let texts = chat.unwrap().messages.iter();
        texts
            .filter(|line| line.event.is_none())
            .map(|line| (line.text.clone(), line.sender_own_name.clone()))
            .collect()
    };
    let texts = |label: &str| -> Vec<String> {
        lines(label).into_iter().map(|line| line.0).collect()
    };
    assert_eq!(texts("Bob"), ["hello bob", "hi alice"]);
    assert_eq!(texts("Saved messages"), ["a saved note"]);
    assert_eq!(texts("Team"), ["hello team"]);
    assert_eq!(lines("Team")[0].1.as_deref(), Some("Bob himself"));
}

// Each later client reads an archive of version 1, with no server. A
// file of part 1 gives no return.
#[test]
fn the_sample_archive_of_version_1_reads() -> Result<()> {
    let file = fs::read(samples_dir().join("archive-1.tnombackup"))?;
    let root = tempfile::tempdir()?;
    let mut vault = Vault::create(&root.path().join("new"), PASSWORD)?;
    let done = restore(&mut vault, &file[..], &archive_key())?;
    assert_eq!((done.chats, done.returning), (3, 0));
    shows_the_history(&restored_views(&vault)?);
    Ok(())
}

// Whether `value` holds 32 bytes that are not all zero. A failure must
// not print a key, so it gives a bool.
fn is_a_key(value: &serde_json::Value) -> bool {
    serde_json::from_value::<Token>(value.clone())
        .is_ok_and(|key| key != Fixed([0; 32]))
}

// Each later client opens the copy of the keys of part 2 too: the
// servers, the chats, and their keys. The restored client then waits
// for its chats, with no server.
#[test]
fn the_sample_archive_of_part_2_reads() -> Result<()> {
    let file = fs::read(samples_dir().join("archive-1-keys.tnombackup"))?;
    let keys = archive_key().keys();
    let mut copies = Vec::new();
    for part in Reader::new(&file[..], &keys)? {
        let part: serde_json::Value = serde_json::from_slice(&part?)?;
        copies.extend(part.get("keys").cloned());
    }
    assert_eq!(copies.len(), 1, "one copy of the keys");
    let sealed = serde_json::to_vec(&copies[0])?;
    let other = RecoveryKey::from_bytes([8; 32]);
    let error = open_key_copy(&sealed, &other).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&FileError::OtherKey));
    let copy = open_key_copy(&sealed, &archive_key())?;
    let servers = copy["servers"].as_array().context("servers")?;
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0]["endpoint"], "127.0.0.1:1");
    assert!(is_a_key(&servers[0]["pin"]), "the pin");
    assert!(is_a_key(&servers[0]["registration"]), "the registration");
    let chats = copy["chats"].as_array().context("chats")?;
    assert_eq!(chats.len(), 2);
    for (chat, direct) in chats.iter().zip([true, false]) {
        assert_eq!(chat["server"], 0);
        assert!(is_a_key(&chat["root"]), "the root key");
        for token in ["log", "read", "write"] {
            assert!(is_a_key(&chat["log"][token]), "{token}");
        }
        assert!(is_a_key(&chat["manage"]), "the manage token");
        assert_eq!(chat["peer"].is_string(), direct, "the peer");
        assert!(chat["creator"].is_string(), "the creator");
    }
    let fixture = Fixture::new()?;
    let path = fixture.root.path().join("new");
    let mut vault = Vault::create(&path, PASSWORD)?;
    let done = restore(&mut vault, &file[..], &archive_key())?;
    assert_eq!((done.chats, done.returning), (3, 2));
    shows_the_history(&restored_views(&vault)?);
    let requests = fixture.shared.requests();
    let client = Client::open(vault, fixture.connector())?;
    assert_eq!(client.returning()?, 2);
    let chats = client.snapshot()?.chats;
    shows_the_history(&chats);
    for chat in &chats {
        // saved messages have no chat to come back into
        let waits = (chat.label != "Saved messages")
            .then_some(ReturnState::Waiting);
        assert_eq!(chat.returning, waits, "{}", chat.label);
    }
    assert_eq!(fixture.shared.requests(), requests);
    Ok(())
}

#[test]
fn samples_exist() {
    assert!(!samples().is_empty(), "no sample in {:?}", samples_dir());
}

// Each sample: the server and each profile open with this build, show
// what the sample holds, sync, and a new text goes from alice to bob.
#[test]
fn each_sample_opens_and_syncs() -> Result<()> {
    for sample in samples() {
        let made_at = made_at(&sample)?;
        let root = tempfile::tempdir()?;
        copy(&sample, root.path())?;
        set_server_clock_at(made_at);
        Client::set_clock_at(made_at);
        let path = root.path().to_path_buf();
        // after its steps, the server keeps each row of the sample
        let made: serde_json::Value = serde_json::from_slice(&fs::read(
            sample.join("sample.json"),
        )?)?;
        let stored: BTreeMap<String, i64> =
            serde_json::from_value(made["tables"].clone())
                .context("tables of the sample")?;
        ensure!(!stored.is_empty(), "no table in {}", sample.display());
        let rows = table_rows(&path.join("server/vault"))?;
        for (table, count) in &stored {
            ensure!(
                rows.get(table) == Some(count),
                "{table}: {count} rows in the sample, {:?} now",
                rows.get(table)
            );
        }
        has_traffic_columns(&path.join("server/vault"))?;
        let fixture = Fixture::open_server(root, &path.join("server"))
            .with_context(|| format!("server of {}", sample.display()))?;
        let mut alice = open(&fixture, &path, "alice")?;
        let mut bob = open(&fixture, &path, "bob")?;
        let mut carol = open(&fixture, &path, "carol")?;
        let mut phone = open(&fixture, &path, "alice-2")?;
        let a_chat = chat_named(&alice, "Bob")?;
        ensure!(has_text(&alice, &a_chat, "hello bob")?);
        ensure!(!has_text(&alice, &a_chat, "a deleted text")?);
        ensure!(has_text(
            &phone,
            &chat_named(&phone, "Bob")?,
            "hi alice"
        )?);
        let saved = alice.saved_chat()?;
        ensure!(has_text(&alice, &saved, "a saved note")?);
        let club = chat_named(&carol, "Team")?;
        ensure!(has_text(&carol, &club, "hello club")?);
        settle(&mut [&mut alice, &mut bob, &mut carol, &mut phone])?;
        alice.send(a_chat, "after the update")?;
        settle(&mut [&mut alice, &mut bob])?;
        let b_chat = bob.snapshot()?.chats[0].id.clone();
        let found = bob.snapshot()?.chats.iter().any(|chat| {
            has_text(&bob, &chat.id, "after the update").unwrap()
        });
        ensure!(found, "bob did not get the new text ({b_chat})");
    }
    Ok(())
}

// Each stored request still parses, keeps its form, and gets a reply
// (docs/protocol.md, "rules of protocol changes").
#[test]
fn each_stored_frame_parses_and_gets_a_reply() -> Result<()> {
    for sample in samples() {
        let made_at = made_at(&sample)?;
        let frames: Vec<String> = serde_json::from_slice(&fs::read(
            sample.join("frames.json"),
        )?)?;
        ensure!(!frames.is_empty(), "no frame in {}", sample.display());
        // the start by a voucher is in each sample
        ensure!(frames.iter().any(|frame| frame.contains("\"redeem\"")));
        let root = tempfile::tempdir()?;
        copy(&sample, root.path())?;
        set_server_clock_at(made_at);
        let path = root.path().to_path_buf();
        let fixture = Fixture::open_server(root, &path.join("server"))?;
        for frame in &frames {
            let operation: Operation = serde_json::from_str(frame)
                .with_context(|| format!("frame {frame}"))?;
            ensure!(serde_json::to_string(&operation)? == *frame);
            let request = Request {
                version: im_wire::PROTOCOL_VERSION,
                request_id: 1,
                operation,
            };
            let body = serde_json::to_vec(&request)?;
            let reply = fixture
                .shared
                .service
                .lock()
                .unwrap()
                .handle_frame(&body)?;
            // a replay can be refused (a spent token), but never for its
            // form or its version
            ensure!(
                !matches!(
                    reply.outcome,
                    Outcome::Error(Code::Invalid | Code::Upgrade)
                ),
                "frame {frame}: {:?}",
                reply.outcome
            );
        }
    }
    Ok(())
}
