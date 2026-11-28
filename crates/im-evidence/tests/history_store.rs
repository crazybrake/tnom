//! The history of each chat in records of its own, out of the state.
mod common;
use anyhow::Result;
use common::{pump, Fixture, PASSWORD};
use im_core::client::Client;
use im_core::vault::{self, Vault};

const STATE: &str = "client-state-v2";

fn texts(client: &Client, id: &str) -> Result<Vec<String>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id);
    let chat = chat.ok_or_else(|| anyhow::anyhow!("no chat"))?;
    Ok(chat.messages.iter().map(|m| m.text.clone()).collect())
}

fn numbered(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("t{n}")).collect()
}

fn stored_state(
    fixture: &Fixture,
    name: &str,
) -> Result<serde_json::Value> {
    let path = fixture.root.path().join(name);
    let mut vault = Vault::open(&path, PASSWORD)?;
    vault.transaction(|c| Ok(vault::record_get(c, STATE)?.unwrap()))
}

/// Writes the history of a chat back into the state JSON, as a state
/// of before the history records holds it, and removes its records.
fn inline_history(
    fixture: &Fixture,
    name: &str,
    chat: &str,
) -> Result<()> {
    let path = fixture.root.path().join(name);
    let mut vault = Vault::open(&path, PASSWORD)?;
    vault.transaction(|c| {
        let mut state: serde_json::Value =
            vault::record_get(c, STATE)?.unwrap();
        let mut entries = Vec::new();
        for n in 0.. {
            let key = format!("history/{chat}/{n}");
            let Some(chunk): Option<Vec<serde_json::Value>> =
                vault::record_get(c, &key)?
            else {
                break;
            };
            entries.extend(chunk);
        }
        let chats = state["chats"].as_array_mut().unwrap();
        let one = chats.iter_mut().find(|c| c["id"] == chat).unwrap();
        one["messages"] = serde_json::Value::Array(entries);
        vault::record_put(c, STATE, &state)?;
        vault::record_delete_prefix(c, &format!("history/{chat}/"))
    })
}

#[test]
fn the_history_is_out_of_the_state_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    alice.push_history(&chat, 300, 0)?;
    let before = texts(&alice, &chat)?;
    drop(alice);
    let state = stored_state(&fixture, "a")?;
    assert!(state["chats"][0].get("messages").is_none());
    let alice = fixture.reopen("a")?;
    assert_eq!(texts(&alice, &chat)?, before);
    assert!(before.ends_with(&numbered(300)));
    Ok(())
}

#[test]
fn an_old_state_with_inline_history_moves_it_out() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, mut bob, chat, b_chat) = fixture.pair()?;
    alice.push_history(&chat, 300, 0)?;
    let before = texts(&alice, &chat)?;
    drop(alice);
    inline_history(&fixture, "a", &chat)?;
    let state = stored_state(&fixture, "a")?;
    assert!(state["chats"][0].get("messages").is_some());
    let mut alice = fixture.reopen("a")?;
    assert_eq!(texts(&alice, &chat)?, before);
    bob.send(b_chat, "new")?;
    pump(&mut alice, &mut bob)?;
    drop(alice);
    let state = stored_state(&fixture, "a")?;
    assert!(state["chats"][0].get("messages").is_none());
    let alice = fixture.reopen("a")?;
    let after = texts(&alice, &chat)?;
    assert!(after.starts_with(&before));
    assert_eq!(after.last().map(String::as_str), Some("new"));
    Ok(())
}

#[test]
fn a_long_history_does_not_fill_the_profile() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    // 600 texts of 32 KiB: about 19 MiB, over the 16 MiB of a state.
    alice.push_history(&chat, 600, 32 * 1024)?;
    alice.send(chat.clone(), "after")?;
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert!(texts(&alice, &chat)?.len() > 600);
    Ok(())
}

#[test]
fn a_change_of_an_old_entry_writes_its_chunk() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    alice.push_history(&chat, 600, 0)?;
    let before: Vec<_> =
        (0..3).map(|n| alice.history_io(&chat, n).writes).collect();
    alice.delete_here_entry(&chat, 10)?;
    let after: Vec<_> =
        (0..3).map(|n| alice.history_io(&chat, n).writes).collect();
    let written: Vec<_> =
        after.iter().zip(&before).map(|(a, b)| a - b).collect();
    assert_eq!(written, vec![1, 0, 0]);
    Ok(())
}

#[test]
fn a_deleted_chat_leaves_no_history() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    alice.push_history(&chat, 300, 0)?;
    assert!(!alice.history_keys(&chat)?.is_empty());
    alice.delete_here(chat.clone())?;
    assert!(alice.history_keys(&chat)?.is_empty());
    Ok(())
}

#[test]
fn a_failed_save_keeps_the_old_history() -> Result<()> {
    let fixture = Fixture::new()?;
    let (mut alice, _bob, chat, _) = fixture.pair()?;
    alice.push_history(&chat, 10, 0)?;
    let before = texts(&alice, &chat)?;
    assert!(alice.save_then_fail(&chat).is_err());
    assert_eq!(texts(&alice, &chat)?, before);
    drop(alice);
    let alice = fixture.reopen("a")?;
    assert_eq!(texts(&alice, &chat)?, before);
    Ok(())
}
