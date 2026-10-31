use super::{state::*, Client, ClientProblem, Delivery, Problem, Setup};
use crate::chat_crypto::{self, KeyChange, PendingEpoch};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Operation, Reply, MAX_TEXT};
use openmls::prelude::MlsMessageIn;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use tls_codec::Deserialize;
use zeroize::Zeroizing;

impl Client {
    pub(super) fn flush(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let now = now()?;
            for chat in &mut state.chats {
                if chat.setup == Setup::Pending && chat.expires_at <= now {
                    chat.setup = Setup::Expired;
                }
            }
            state.outbox.retain(|item| {
                !item.posted
                    || item.expires_at > now
                    || matches!(item.purpose, Purpose::Text { .. })
            });
            state.save(conn)
        })?;
        let state = self.state()?;
        self.retry_at.retain(|id, _| {
            state.outbox.iter().any(|item| &item.id == id)
        });
        let start = self
            .post_after
            .as_ref()
            .and_then(|id| {
                state.outbox.iter().position(|item| &item.id == id)
            })
            .map_or(0, |index| index + 1);
        let mut attempts = 0;
        for item in state
            .outbox
            .iter()
            .cycle()
            .skip(start)
            .take(state.outbox.len())
        {
            if item.posted
                || self
                    .retry_at
                    .get(&item.id)
                    .is_some_and(|at| *at > Instant::now())
            {
                continue;
            }
            let chat = &state.chats[state.chat_index(&item.chat)?];
            if chat.candidate.is_some() || chat.setup == Setup::Expired {
                continue;
            }
            if matches!(
                chat.delivery_problem(now()?),
                Some(
                    Problem::Unauthorized
                        | Problem::Expired
                        | Problem::RetentionExpired
                        | Problem::Conflict
                )
            ) {
                continue;
            }
            if attempts >= 8 {
                break;
            }
            attempts += 1;
            self.post_after = Some(item.id.clone());
            if item.expires_at <= now()? {
                self.delivery_failure(
                    &item.chat,
                    Problem::RetentionExpired,
                )?;
                return Err(
                    ClientProblem(Problem::RetentionExpired).into()
                );
            }
            match self.mailbox.request(Operation::Put {
                queue: item.route.queue.clone(),
                write: item.route.write.clone(),
                envelope_id: item.id.clone(),
                payload: item.payload.clone(),
            }) {
                Ok(Reply::Accepted { .. }) => {
                    self.vault.transaction(|conn| {
                        let mut state = State::load(conn)?;
                        let entry = state
                            .outbox
                            .iter_mut()
                            .find(|entry| entry.id == item.id)
                            .ok_or_else(|| anyhow!("outbox missing"))?;
                        entry.posted = true;
                        let chat_index = state.chat_index(&item.chat)?;
                        state.chats[chat_index].problem = None;
                        if let Purpose::Text { message } = &item.purpose {
                            let index = state.chat_index(&item.chat)?;
                            if let Some(record) = state.chats[index]
                                .messages
                                .iter_mut()
                                .find(|entry| {
                                    entry.outgoing && &entry.id == message
                                })
                            {
                                if record.delivery == Delivery::Queued {
                                    record.delivery =
                                        Delivery::ServerAccepted;
                                }
                            }
                        }
                        state.save(conn)
                    })?;
                }
                Ok(_) => return Err(anyhow!("unexpected reply")),
                Err(error) => {
                    self.retry_at.insert(
                        item.id.clone(),
                        Instant::now() + Duration::from_secs(1),
                    );
                    if let Some(problem) = Problem::from_error(&error) {
                        self.delivery_failure(&item.chat, problem)?;
                    }
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    fn delivery_failure(
        &mut self,
        id: &str,
        problem: Problem,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            state.chats[index].problem = Some(problem);
            state.save(conn)
        })
    }

    pub(super) fn receive(&mut self, payload: &[u8]) -> Result<bool> {
        let hash = hex::encode(Sha256::digest(payload));
        let result = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(seen) =
                state.processed.iter().find(|seen| seen.hash == hash)
            {
                for item in &mut state.outbox {
                    if seen.reply.as_ref() == Some(&item.id) {
                        item.posted = false;
                    }
                }
                state.save(conn)?;
                return Ok(());
            }
            let envelope: Envelope =
                serde_json::from_slice(payload).map_err(|_| invalid())?;
            match envelope {
                Envelope::Setup { welcome, control } => {
                    setup(
                        conn,
                        &mut state,
                        welcome.data(),
                        control.data(),
                        &hash,
                    )?;
                }
                Envelope::Mls { body } => {
                    incoming(conn, &mut state, body.data(), &hash)?;
                }
            }
            state.processed(hash.clone(), None);
            state.save(conn)
        });
        match result {
            Ok(()) => Ok(true),
            Err(error) if error.is::<PendingEpoch>() => Ok(false),
            Err(error) if error.is::<chat_crypto::InvalidPacket>() => {
                self.reject(hash, None)?;
                Ok(true)
            }
            Err(error) if error.is::<KeyChange>() => {
                let change = error.downcast_ref::<KeyChange>().unwrap();
                let envelope: Envelope = serde_json::from_slice(payload)?;
                let Envelope::Mls { body } = envelope else {
                    return Err(anyhow!("unexpected replacement context"));
                };
                let gid = group_id(body.data())?;
                self.reject(hash, Some((gid, change.candidate.clone())))?;
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    fn reject(
        &mut self,
        hash: String,
        change: Option<(String, im_wire::Token)>,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let reason = if let Some((id, candidate)) = change {
                let index = state.chat_index(&id)?;
                state.chats[index].candidate = Some(candidate);
                state.chats[index].verified = None;
                "authenticated key change"
            } else {
                "invalid packet"
            };
            state.processed(hash, Some(reason));
            state.save(conn)
        })
    }
}

fn group_id(body: &[u8]) -> Result<String> {
    let message = MlsMessageIn::tls_deserialize_exact(body)
        .map_err(|_| invalid())?
        .try_into_protocol_message()
        .map_err(|_| invalid())?;
    if message.group_id().as_slice().len() != 32 {
        return Err(invalid());
    }
    Ok(hex::encode(message.group_id().as_slice()))
}

fn setup(
    conn: &Connection,
    state: &mut State,
    welcome: &[u8],
    control: &[u8],
    hash: &str,
) -> Result<()> {
    let refs = chat_crypto::welcome_refs(welcome)?;
    let now = now()?;
    let invitation = state
        .invitations
        .iter()
        .position(|invite| {
            !invite.used
                && invite.expires_at > now
                && refs.contains(&invite.key_ref)
        })
        .ok_or_else(invalid)?;
    let (gid, peer) = chat_crypto::join(conn, welcome, &state.own)?;
    let plaintext = Zeroizing::new(
        chat_crypto::open(conn, &gid, &state.own, &peer, &peer, control)?
            .ok_or_else(invalid)?,
    );
    let App::Setup {
        version: 1,
        setup_id,
        invitation_id,
        creator,
        queue,
        write,
        expires_at,
        ..
    } = decode(&plaintext)?
    else {
        return Err(invalid());
    };
    if invitation_id != state.invitations[invitation].id
        || creator != peer
        || expires_at <= now
        || expires_at > now.saturating_add(RETENTION)
        || state.chats.iter().any(|chat| chat.id == hex::encode(&gid))
    {
        return Err(invalid());
    }
    ensure!(state.chats.len() < 128, "chat limit");
    let chat = Chat {
        id: hex::encode(&gid),
        peer: peer.clone(),
        creator: peer,
        setup: Setup::Ready,
        setup_id: setup_id.clone(),
        invitation_id,
        expires_at: state.invitations[invitation].expires_at,
        route: Route { grant_id: None, queue, write, expires_at },
        incoming: state.invitations[invitation].grant.clone(),
        verified: None,
        candidate: None,
        messages: Vec::new(),
        draft: String::new(),
        label: None,
        read_count: Some(0),
        problem: None,
    };
    let body = seal(
        conn,
        &gid,
        &App::SetupAccepted { version: 1, message_id: token()?, setup_id },
    )?;
    state.enqueue(
        &chat,
        Envelope::Mls { body },
        Purpose::Accepted,
        Some(hash.to_owned()),
    )?;
    state.invitations[invitation].used = true;
    state.chats.push(chat);
    Ok(())
}

fn incoming(
    conn: &Connection,
    state: &mut State,
    body: &[u8],
    hash: &str,
) -> Result<()> {
    let id = group_id(body)?;
    let Some(index) = state.chats.iter().position(|chat| chat.id == id)
    else {
        return Err(PendingEpoch.into());
    };
    let chat = state.chats[index].clone();
    if chat.candidate.is_some() {
        return Err(invalid());
    }
    let gid = hex::decode(&id)?;
    let plaintext = chat_crypto::open(
        conn,
        &gid,
        &state.own,
        &chat.peer,
        &chat.creator,
        body,
    )?;
    let Some(plaintext) = plaintext else {
        return Ok(());
    };
    let plaintext = Zeroizing::new(plaintext);
    match decode(&plaintext)? {
        App::SetupAccepted { version: 1, setup_id, .. }
            if chat.creator == state.own && setup_id == chat.setup_id =>
        {
            if chat.setup != Setup::Expired {
                state.chats[index].setup = Setup::Ready;
            }
            state.outbox.retain(|item| {
                item.chat != id || !matches!(item.purpose, Purpose::Setup)
            });
        }
        App::Text { version: 1, message_id, text, timestamp }
            if text.len() <= MAX_TEXT && !text.is_empty() =>
        {
            if chat.setup == Setup::Pending {
                return Err(PendingEpoch.into());
            }
            if chat.setup != Setup::Ready {
                return Err(invalid());
            }
            let message = hex::encode(message_id.0);
            if !chat
                .messages
                .iter()
                .any(|entry| !entry.outgoing && entry.id == message)
            {
                state.chats[index].messages.push(History {
                    id: message.clone(),
                    outgoing: false,
                    text,
                    timestamp,
                    delivery: Delivery::PeerReceived,
                });
                let body = seal(
                    conn,
                    &gid,
                    &App::Receipt {
                        version: 1,
                        message_id: token()?,
                        acknowledged: message_id,
                    },
                )?;
                state.enqueue(
                    &chat,
                    Envelope::Mls { body },
                    Purpose::Receipt { message },
                    Some(hash.to_owned()),
                )?;
            } else if let Some(item) =
                state.outbox.iter_mut().find(|item| {
                    item.chat == id
                        && matches!(&item.purpose,
                    Purpose::Receipt { message: value }
                        if value == &message)
                })
            {
                item.posted = false;
                item.trigger = Some(hash.to_owned());
            }
        }
        App::Receipt { version: 1, acknowledged, .. }
            if chat.setup == Setup::Ready =>
        {
            let message = hex::encode(acknowledged.0);
            if let Some(entry) = state.chats[index]
                .messages
                .iter_mut()
                .find(|entry| entry.outgoing && entry.id == message)
            {
                entry.delivery = Delivery::PeerReceived;
                state.outbox.retain(|item| {
                    item.chat != id
                        || !matches!(&item.purpose,
                        Purpose::Text { message: value }
                            if value == &message)
                });
            }
        }
        _ => return Err(invalid()),
    }
    Ok(())
}
