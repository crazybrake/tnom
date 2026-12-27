//! What a restore writes, before any server answers.

use super::*;
use im_core::backup::{FileError, Reader, Writer};
use im_core::client::restored_views;
use im_wire::Fixed;

#[test]
fn a_restore_writes_a_profile_that_opens_with_no_network() -> Result<()> {
    let fixture = Fixture::new()?;
    let Pair { alice, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let mut vault = new_vault(&fixture, "new")?;
    let done = restore(&mut vault, &file[..], &words(7))?;
    assert_eq!((done.chats, done.returning), (1, 1));
    let views = restored_views(&vault)?;
    assert_eq!(views[0].returning, Some(ReturnState::Waiting));
    let connection = Client::connection(&vault)?;
    assert_eq!(connection.unwrap().endpoint, "127.0.0.1:1");
    let requests = fixture.shared.requests();
    let client = Client::open(vault, fixture.connector())?;
    let chat = named_chat(&client, "Bob")?;
    assert!(chat.restored);
    assert_eq!(chat.returning, Some(ReturnState::Waiting));
    assert_eq!(said(&chat), ["one", "two"]);
    assert_eq!(client.returning()?, 1);
    let keys = client.backup_keys()?.expect("the keys of the words");
    assert!(keys.id == words(7).keys().id && keys.roots.is_some());
    assert!(client.backup_view()?.stale);
    assert_eq!(fixture.shared.requests(), requests);
    // the profile starts again with no words
    drop(client);
    assert_eq!(fixture.reopen("new")?.returning()?, 1);
    Ok(())
}

#[test]
fn a_file_of_part_1_gives_the_history_only() -> Result<()> {
    let fixture = Fixture::new()?;
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let sample = samples.join("../../samples/archive-1.tnombackup");
    let file = std::fs::read(sample)?;
    let mut vault = new_vault(&fixture, "new")?;
    let done = restore(&mut vault, &file[..], &words(7))?;
    assert_eq!((done.chats, done.returning), (3, 0));
    // the setup asks for a server
    assert!(Client::connection(&vault)?.is_none());
    let views = restored_views(&vault)?;
    assert!(views.iter().all(|chat| chat.returning.is_none()));
    drop(vault);
    assert!(fixture.reopen("new").is_err(), "no state");
    Ok(())
}

/// A client with a server and a recovery key, and with no chat.
fn no_chats(fixture: &Fixture) -> Result<Vec<u8>> {
    let mut alice = fixture.voucher_client("a")?;
    alice.set_recovery_key(&words(7))?;
    let saved = alice.saved_chat()?;
    alice.send(saved, "a note")?;
    alice.sync()?;
    file_of(&alice)
}

#[test]
fn a_file_with_a_server_and_no_chat_makes_a_profile() -> Result<()> {
    let fixture = Fixture::new()?;
    let file = no_chats(&fixture)?;
    let mut vault = new_vault(&fixture, "new")?;
    let done = restore(&mut vault, &file[..], &words(7))?;
    assert_eq!((done.returning, done.profile), (0, true));
    let mut client = Client::open(vault, fixture.connector())?;
    client.sync()?;
    let snapshot = client.snapshot()?;
    assert!(snapshot.gateways.len() == 1 && snapshot.guide.is_none());
    // a file with no keys makes none
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let sample = samples.join("../../samples/archive-1.tnombackup");
    let mut vault = new_vault(&fixture, "old")?;
    let sample = std::fs::read(sample)?;
    assert!(!restore(&mut vault, &sample[..], &words(7))?.profile);
    Ok(())
}

#[test]
fn a_setup_changes_no_profile_that_is_there() -> Result<()> {
    let fixture = Fixture::new()?;
    let file = no_chats(&fixture)?;
    let link = fixture.client("other")?.link_device(PASSWORD)?;
    drop(restored(&fixture, "new", &file, &words(7))?);
    let path = fixture.root.path().join("new");
    let stored = || -> Result<serde_json::Value> {
        Vault::open(&path, PASSWORD)?.transaction(|conn| {
            let state = im_core::vault::record_get(conn, STATE)?;
            Ok(state.expect("the state"))
        })
    };
    let before = stored()?;
    let new = |vault| {
        let (to, token) = (fixture.connection(), Fixed([8; 32]));
        Client::initialize(vault, fixture.connector(), to, token)
    };
    assert!(new(Vault::open(&path, PASSWORD)?).is_err());
    assert_eq!(stored()?, before);
    let vault = Vault::open(&path, PASSWORD)?;
    let to = fixture.connector();
    let linked = Client::initialize_from_link(vault, to, &link, "Phone");
    assert!(linked.is_err());
    assert_eq!(stored()?, before);
    // the good secret changes nothing too
    let vault = Vault::open(&path, PASSWORD)?;
    let (to, token) = (fixture.connection(), fixture.enrollment.clone());
    let again = Client::initialize(vault, fixture.connector(), to, token);
    assert!(again.is_err());
    assert_eq!(stored()?, before);
    Ok(())
}

const STATE: &str = "client-state-v2";

#[test]
fn the_guide_waits_until_the_person_closes_it() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, .. } = pair(&fixture)?;
    assert_eq!(alice.snapshot()?.guide, None);
    let file = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
    let snapshot = back.snapshot()?;
    assert!(snapshot.guide == Some(true) && !snapshot.replaced);
    assert_eq!(snapshot.returning, 1);
    // the chats are back, and the person did not read it yet
    sync_all(&mut [&mut back, &mut bob])?;
    let snapshot = back.snapshot()?;
    assert_eq!(snapshot.guide, Some(true));
    assert_eq!(snapshot.returning, 0);
    drop(back);
    let mut back = fixture.reopen("new")?;
    assert_eq!(back.snapshot()?.guide, Some(true));
    back.close_guide()?;
    assert_eq!(back.snapshot()?.guide, Some(false));
    drop(back);
    let back = fixture.reopen("new")?;
    assert_eq!(back.snapshot()?.guide, Some(false));
    Ok(())
}

#[test]
fn a_stop_before_the_first_sync_goes_on() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop(alice);
    let mut vault = new_vault(&fixture, "new")?;
    restore(&mut vault, &file[..], &words(7))?;
    // the program stops before a client opened
    drop(vault);
    let back = fixture.reopen("new")?;
    assert_eq!(back.returning()?, 1);
    // and again after it opened
    drop(back);
    let mut back = fixture.reopen("new")?;
    sync_all(&mut [&mut back, &mut bob])?;
    assert_eq!(back.returning()?, 0);
    let id = named_chat(&back, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut back, &id))
}

/// All record keys of a vault.
fn records(vault: &mut Vault) -> Result<Vec<String>> {
    vault.transaction(|conn| im_core::vault::record_keys(conn, ""))
}

#[test]
fn a_profile_with_a_server_refuses_a_restore() -> Result<()> {
    let fixture = Fixture::new()?;
    let Pair { alice, bob, .. } = pair(&fixture)?;
    let file = file_of(&alice)?;
    drop((alice, bob));
    let mut vault = Vault::open(&fixture.root.path().join("b"), PASSWORD)?;
    let before = records(&mut vault)?;
    assert!(restore(&mut vault, &file[..], &words(7)).is_err());
    assert_eq!(records(&mut vault)?, before);
    // a restored profile has its servers too
    let mut vault = new_vault(&fixture, "new")?;
    restore(&mut vault, &file[..], &words(7))?;
    let before = records(&mut vault)?;
    assert!(restore(&mut vault, &file[..], &words(7)).is_err());
    assert_eq!(records(&mut vault)?, before);
    Ok(())
}

#[test]
fn a_bad_copy_of_the_keys_changes_nothing() -> Result<()> {
    let fixture = Fixture::new()?;
    let Pair { alice, .. } = pair(&fixture)?;
    let keys = words(7).keys();
    let parts: Vec<serde_json::Value> =
        Reader::new(&file_of(&alice)?[..], &keys)
            .unwrap()
            .map(|part| serde_json::from_slice(&part.unwrap()).unwrap())
            .collect();
    let with = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut writer = Writer::new(Vec::new(), &keys).unwrap();
        for part in &parts {
            let mut part = part.clone();
            if let Some(copy) = part.get_mut("keys") {
                change(copy);
            }
            writer.part(&serde_json::to_vec(&part).unwrap()).unwrap();
        }
        writer.finish().unwrap()
    };
    let mut vault = new_vault(&fixture, "new")?;
    let before = records(&mut vault)?;
    let damaged = with(&|copy| copy["at"] = 1.into());
    let foreign = with(&|copy| copy["id"][0] = 1.into());
    for file in [damaged, foreign] {
        let error = restore(&mut vault, &file[..], &words(7)).unwrap_err();
        assert_eq!(error.downcast_ref(), Some(&FileError::Damaged));
        assert_eq!(records(&mut vault)?, before);
    }
    let done = restore(&mut vault, &with(&|_| {})[..], &words(7))?;
    assert_eq!(done.returning, 1);
    Ok(())
}
