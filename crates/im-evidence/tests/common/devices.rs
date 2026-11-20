//! Helpers of the tests of linked devices.

use super::{named, Fixture, PASSWORD};
use anyhow::Result;
use im_core::client::{Client, InviteOptions};
use im_core::group::InviteKind;
use im_core::vault::Vault;

pub fn sync_all(clients: &mut [&mut Client]) -> Result<()> {
    for _ in 0..3 {
        for client in clients.iter_mut() {
            client.sync()?;
        }
    }
    Ok(())
}

/// The SAS that D1 shows for the waiting request, with its name.
pub fn request_of(client: &Client) -> Option<(String, String)> {
    client.snapshot().unwrap().link.and_then(|link| link.request)
}

/// Links `new` to `first` and gives the SAS of `new`.
pub fn link(
    first: &mut Client,
    new: &mut Client,
    others: &mut [&mut Client],
    name: &str,
) -> Result<String> {
    let code = first.link_device(PASSWORD)?;
    let sas = new.join_device(&code, name)?;
    first.sync()?;
    assert_eq!(request_of(first), Some((name.to_owned(), sas.clone())));
    first.confirm_link(true)?;
    let mut all: Vec<&mut Client> = vec![first, new];
    all.extend(others.iter_mut().map(|client| &mut **client));
    sync_all(&mut all)?;
    Ok(sas)
}

/// Enough rounds for a device to finish its transfers.
pub fn settle(clients: &mut [&mut Client]) -> Result<()> {
    for _ in 0..8 {
        for client in clients.iter_mut() {
            client.sync()?;
        }
    }
    Ok(())
}

/// The texts of a chat, with the outgoing flag.
pub fn texts(client: &Client, id: &str) -> Result<Vec<(String, bool)>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    Ok(chat
        .messages
        .iter()
        .filter(|message| message.event.is_none())
        .map(|message| (message.text.clone(), message.outgoing))
        .collect())
}

pub fn events(client: &Client, id: &str) -> Result<Vec<String>> {
    let snapshot = client.snapshot()?;
    let chat = snapshot.chats.iter().find(|chat| chat.id == id).unwrap();
    Ok(chat.messages.iter().filter_map(|m| m.event.clone()).collect())
}

/// A ready direct chat of `alice` with a new client `name`.
pub fn contact(
    fixture: &Fixture,
    alice: &mut Client,
    name: &str,
) -> Result<(Client, String)> {
    let mut peer = fixture.client(name)?;
    let code = alice.create_contact(&named("Chat"))?;
    let id = peer.join(&code)?;
    for _ in 0..4 {
        alice.sync()?;
        peer.sync()?;
    }
    Ok((peer, id))
}

/// A group of `clients[0]` (owner) and the others, each joined by a
/// one-time code. The result holds the chat ID of each client.
pub fn group_of(clients: &mut [&mut Client]) -> Result<Vec<String>> {
    let group = clients[0].create_group("Team")?;
    let mut ids = vec![group.clone()];
    for index in 1..clients.len() {
        let code = clients[0].create_invite(group.clone(), once())?;
        ids.push(clients[index].join(&code)?);
        sync_all(clients)?;
    }
    sync_all(clients)?;
    Ok(ids)
}

pub fn once() -> InviteOptions {
    InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    }
}

/// The only chat of a new device.
pub fn only_chat(client: &Client) -> Result<String> {
    let chats = client.snapshot()?.chats;
    assert_eq!(chats.len(), 1);
    Ok(chats[0].id.clone())
}

/// A profile with no enrollment, made from a link code.
pub fn from_link(
    fixture: &Fixture,
    name: &str,
    code: &str,
) -> Result<(Client, String)> {
    let vault = Vault::create(&fixture.root.path().join(name), PASSWORD)?;
    Client::initialize_from_link(vault, fixture.connector(), code, "Phone")
}

/// The chat tokens of a closed profile, one text for each token.
pub fn stock_of(
    fixture: &Fixture,
    name: &str,
    gateway: usize,
) -> Vec<String> {
    let state = fixture.read_state(name).unwrap();
    state["gateways"][gateway]["chat"]
        .as_array()
        .map(|list| list.iter().map(|token| token.to_string()).collect())
        .unwrap_or_default()
}
