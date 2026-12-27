//! The restored client: it comes back into its chats by itself, with
//! the file and the words only.

use super::common::devices::{once, sync_all};
use super::common::{named, Fixture, PASSWORD};
use super::{both_talk, view, wait};
use anyhow::Result;
use im_core::backup::RecoveryKey;
use im_core::client::{
    restore, ChatView, Client, Restore, ReturnState, Verification,
};
use im_core::vault::Vault;

mod access;
mod full;
mod lies;
mod old_devices;
mod proof;
mod renew;
mod repeat;
mod rivals;
mod start;

const GAP: &str =
    "Messages between the last backup and your return are not here";

/// The words of a recovery key of a test.
fn words(byte: u8) -> RecoveryKey {
    RecoveryKey::from_bytes([byte; 32])
}

/// An archive of this moment with the keys of the device.
fn file_of(client: &Client) -> Result<Vec<u8>> {
    let keys = client.backup_keys()?.expect("a recovery key");
    client.archive_job(keys)?.write(Vec::new())
}

fn new_vault(fixture: &Fixture, name: &str) -> Result<Vault> {
    Vault::create(&fixture.root.path().join(name), PASSWORD)
}

/// A new profile `name` with a restored file. No server is asked.
fn restored(
    fixture: &Fixture,
    name: &str,
    file: &[u8],
    words: &RecoveryKey,
) -> Result<(Client, Restore)> {
    let mut vault = new_vault(fixture, name)?;
    let done = restore(&mut vault, file, words)?;
    Ok((Client::open(vault, fixture.connector())?, done))
}

/// The one chat with this label.
fn named_chat(client: &Client, label: &str) -> Result<ChatView> {
    let mut chats = client.snapshot()?.chats;
    chats.retain(|chat| chat.label == label);
    assert_eq!(chats.len(), 1, "{label}");
    Ok(chats.remove(0))
}

/// The texts of a chat, with no system line.
fn said(chat: &ChatView) -> Vec<&str> {
    let texts = chat.messages.iter().filter(|m| m.event.is_none());
    texts.map(|m| m.text.as_str()).collect()
}

/// Alice with a registration and the words, and Bob, who has a direct
/// chat with her. Each has the ID of the chat.
struct Pair {
    alice: Client,
    bob: Client,
    a: String,
    b: String,
}

fn pair(fixture: &Fixture) -> Result<Pair> {
    pair_of(fixture, true)
}

/// Alice made the chat, or she joined it.
fn pair_of(fixture: &Fixture, maker: bool) -> Result<Pair> {
    let mut alice = fixture.voucher_client("a")?;
    let mut bob = fixture.client("b")?;
    let (a, b) = if maker {
        let code = alice.create_contact(&named("Bob"))?;
        let b = bob.join(&code)?;
        (named_chat(&alice, "Bob")?.id, b)
    } else {
        let code = bob.create_contact(&named("Alice"))?;
        let a = alice.join(&code)?;
        (a, named_chat(&bob, "Alice")?.id)
    };
    sync_all(&mut [&mut alice, &mut bob])?;
    if !maker {
        alice.rename(a.clone(), "Bob")?;
    }
    alice.send(a.clone(), "one")?;
    alice.sync()?;
    bob.sync()?;
    bob.send(b.clone(), "two")?;
    alice.set_recovery_key(&words(7))?;
    sync_all(&mut [&mut alice, &mut bob])?;
    Ok(Pair { alice, bob, a, b })
}
