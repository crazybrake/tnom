use super::{ClientProblem, ConnectionInfo, Delivery, Problem, Setup};
use crate::{
    chat_crypto,
    identity::verification_code,
    vault::{random_bytes, record_get, record_put},
};
use anyhow::{anyhow, Result};
use im_wire::{Blob, Fixed, QueueId, Token};
use openmls::prelude::Ciphersuite;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

pub(super) const STATE: &str = "client-state-v1";
pub(super) const RETENTION: u64 = 7 * 24 * 60 * 60;
pub(super) const INVITE_LIFETIME: u64 = 24 * 60 * 60;
pub(super) const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub connection: ConnectionInfo,
    pub queue: QueueId,
    pub read: Token,
    pub own: Token,
    pub invitations: Vec<InviteRecord>,
    pub chats: Vec<Chat>,
    pub outbox: Vec<Outgoing>,
    pub processed: Vec<Seen>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seen {
    pub hash: String,
    pub reply: Option<Token>,
    pub rejection: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InviteRecord {
    pub id: Token,
    pub key_ref: Vec<u8>,
    pub expires_at: u64,
    pub used: bool,
    pub grant: Route,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    pub grant_id: Option<QueueId>,
    pub queue: QueueId,
    pub write: Token,
    pub expires_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Chat {
    pub id: String,
    pub peer: Token,
    pub creator: Token,
    pub setup: Setup,
    pub setup_id: Token,
    pub invitation_id: Token,
    pub expires_at: u64,
    pub route: Route,
    pub incoming: Route,
    pub verified: Option<Compared>,
    pub candidate: Option<Token>,
    pub messages: Vec<History>,
    pub draft: String,
    #[serde(default)]
    pub problem: Option<Problem>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub read_count: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Compared {
    pub own: Token,
    pub peer: Token,
    pub version: u16,
    pub at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    pub id: String,
    pub outgoing: bool,
    pub text: String,
    pub timestamp: u64,
    pub delivery: Delivery,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outgoing {
    pub id: Token,
    pub chat: String,
    pub route: Route,
    pub payload: Blob,
    pub purpose: Purpose,
    pub posted: bool,
    pub trigger: Option<String>,
    pub expires_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Purpose {
    Setup,
    Accepted,
    Text { message: String },
    Receipt { message: String },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Envelope {
    Setup { welcome: Blob, control: Blob },
    Mls { body: Blob },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum App {
    Setup {
        version: u16,
        message_id: Token,
        setup_id: Token,
        invitation_id: Token,
        creator: Token,
        queue: QueueId,
        write: Token,
        expires_at: u64,
    },
    SetupAccepted {
        version: u16,
        message_id: Token,
        setup_id: Token,
    },
    Text {
        version: u16,
        message_id: Token,
        text: String,
        timestamp: u64,
    },
    Receipt {
        version: u16,
        message_id: Token,
        acknowledged: Token,
    },
}

impl State {
    pub fn load(conn: &Connection) -> Result<Self> {
        record_get(conn, STATE)?
            .ok_or_else(|| anyhow!("stored client missing"))
    }

    pub fn save(&self, conn: &Connection) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(self)?);
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(ClientProblem(Problem::ProfileFull).into());
        }
        record_put(conn, STATE, self)
    }

    pub fn chat_index(&self, id: &str) -> Result<usize> {
        self.chats
            .iter()
            .position(|chat| chat.id == id)
            .ok_or_else(|| anyhow!("chat missing"))
    }

    pub fn enqueue(
        &mut self,
        chat: &Chat,
        envelope: Envelope,
        purpose: Purpose,
        trigger: Option<String>,
    ) -> Result<()> {
        if self.outbox.iter().filter(|item| !item.posted).count() >= 1000 {
            return Err(ClientProblem(Problem::OutboxFull).into());
        }
        let payload = Blob::new(serde_json::to_vec(&envelope)?)?;
        self.outbox.push(Outgoing {
            id: token()?,
            chat: chat.id.clone(),
            route: chat.route.clone(),
            payload,
            purpose,
            trigger,
            posted: false,
            expires_at: now()? + RETENTION,
        });
        Ok(())
    }

    pub fn processed(&mut self, hash: String, rejection: Option<&str>) {
        if self.processed.len() >= 10000 {
            self.processed.remove(0);
        }
        let reply = self
            .outbox
            .iter()
            .find(|item| item.trigger.as_ref() == Some(&hash))
            .map(|item| item.id.clone());
        self.processed.push(Seen {
            hash,
            reply,
            rejection: rejection.map(str::to_owned),
        });
    }
}

impl Chat {
    // Index of the first message that the user has not read.
    fn read_index(&self) -> usize {
        let count = self.read_count.unwrap_or(u64::MAX);
        usize::try_from(count)
            .unwrap_or(usize::MAX)
            .min(self.messages.len())
    }

    pub fn first_unread(&self) -> Option<usize> {
        let start = self.read_index();
        self.messages[start..]
            .iter()
            .position(|message| !message.outgoing)
            .map(|offset| start + offset)
    }

    pub fn unread(&self) -> usize {
        self.messages[self.read_index()..]
            .iter()
            .filter(|message| !message.outgoing)
            .count()
    }

    pub fn delivery_problem(&self, now: u64) -> Option<Problem> {
        if self.route.expires_at != 0 && self.route.expires_at <= now {
            Some(Problem::Expired)
        } else {
            self.problem
        }
    }
}

pub(super) fn token() -> Result<Token> {
    Ok(Fixed(random_bytes()?))
}

pub(super) fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

pub(super) fn code(own: &Token, peer: &Token) -> Result<String> {
    verification_code(&own.0, &peer.0)
}

pub(super) fn seal(
    conn: &Connection,
    gid: &[u8],
    app: &App,
) -> Result<Blob> {
    let plaintext = Zeroizing::new(serde_json::to_vec(app)?);
    Blob::new(chat_crypto::seal(conn, gid, &plaintext)?)
}

pub(super) fn invalid() -> anyhow::Error {
    chat_crypto::InvalidPacket.into()
}

pub(super) fn decode(bytes: &[u8]) -> Result<App> {
    serde_json::from_slice(bytes).map_err(|_| invalid())
}
