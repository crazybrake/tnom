mod processing;
mod state;

use crate::{
    chat_crypto,
    identity::load_identity,
    invite::Invitation,
    mailbox::{Mailbox, ServiceError},
    mls::Provider,
    vault::{record_get, Vault},
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Fixed, Operation, Reply, Token, MAX_TEXT};
use openmls::prelude::*;
use openmls_traits::OpenMlsProvider;
use serde::{Deserialize, Serialize};
use state::*;
use std::{
    collections::HashMap,
    fmt,
    time::{Duration, Instant},
};
use tls_codec::Serialize as TlsSerialize;

pub type ChatId = String;
pub type MessageId = String;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionInfo {
    pub endpoint: String,
    pub pin: Token,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Verification {
    Unverified,
    Verified,
    KeyChanged,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Delivery {
    Queued,
    ServerAccepted,
    PeerReceived,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Setup {
    Pending,
    Ready,
    Expired,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Problem {
    Unauthorized,
    Expired,
    Quota,
    Unavailable,
    Invalid,
    Conflict,
    RetentionExpired,
    ProfileFull,
    OutboxFull,
}

impl Problem {
    pub fn description(self) -> &'static str {
        match self {
            Self::Unauthorized => "Write permission rejected",
            Self::Expired => "Write grant expired; create a new chat",
            Self::Quota => "Service quota reached",
            Self::Unavailable => "Service unavailable",
            Self::Invalid => "Service rejected request",
            Self::Conflict => "Envelope conflict; delivery stopped",
            Self::RetentionExpired => "Outbox retention expired",
            Self::ProfileFull => "Local profile capacity reached",
            Self::OutboxFull => "Local outbox is full",
        }
    }

    pub fn from_error(error: &anyhow::Error) -> Option<Self> {
        if let Some(ClientProblem(problem)) = error.downcast_ref() {
            return Some(*problem);
        }
        error.downcast_ref::<ServiceError>().map(|error| match &error.0 {
            im_wire::Code::Unauthorized => Self::Unauthorized,
            im_wire::Code::Expired => Self::Expired,
            im_wire::Code::Quota => Self::Quota,
            im_wire::Code::Unavailable => Self::Unavailable,
            im_wire::Code::Invalid => Self::Invalid,
            im_wire::Code::Conflict => Self::Conflict,
        })
    }
}

#[derive(Debug)]
pub struct ClientProblem(pub Problem);

impl fmt::Display for ClientProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.description())
    }
}

impl std::error::Error for ClientProblem {}

#[derive(Clone)]
pub struct MessageView {
    pub id: MessageId,
    pub outgoing: bool,
    pub text: String,
    pub timestamp: u64,
    pub delivery: Delivery,
}

#[derive(Clone)]
pub struct ChatView {
    pub id: ChatId,
    pub label: String,
    pub setup: Setup,
    pub verification: Verification,
    pub verification_code: String,
    pub messages: Vec<MessageView>,
    pub draft: String,
    pub problem: Option<Problem>,
    pub unread: usize,
    pub first_unread: Option<usize>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub chats: Vec<ChatView>,
    pub own_label: String,
    pub server: String,
}

pub const MAX_LABEL: usize = 64;

/// Why an invitation cannot be used. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinProblem {
    Invalid,
    OwnInvitation,
    OtherService,
}

impl JoinProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::Invalid => {
                "Invitation is damaged or expired; ask for a new code"
            }
            Self::OwnInvitation => {
                "This is your own invitation; use it in the other client"
            }
            Self::OtherService => {
                "Invitation is for another endpoint or pin; \
                 both clients must use the same values"
            }
        }
    }
}

impl std::fmt::Display for JoinProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for JoinProblem {}

// Characters that can change how a terminal or a list shows nearby text.
pub fn unsafe_display_char(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{061c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

pub struct Client {
    vault: Vault,
    mailbox: Box<dyn Mailbox>,
    fetch_after: u64,
    post_after: Option<Token>,
    retry_at: HashMap<Token, Instant>,
}

impl Client {
    pub fn connection(vault: &Vault) -> Result<Option<ConnectionInfo>> {
        Ok(vault.get::<State>(STATE)?.map(|state| state.connection))
    }

    pub fn initialize(
        mut vault: Vault,
        mut mailbox: Box<dyn Mailbox>,
        connection: ConnectionInfo,
        enrollment: Token,
    ) -> Result<Self> {
        ensure!(
            vault.get::<State>(STATE)?.is_none(),
            "client already initialized"
        );
        ensure!(
            vault.get::<Vec<u8>>("server.enrollment.hash")?.is_none(),
            "profile belongs to a service"
        );
        ensure!(
            !connection.endpoint.is_empty()
                && connection.endpoint.len() <= 1024,
            "invalid endpoint"
        );
        let Reply::Queue { queue, read } =
            mailbox.request(Operation::CreateQueue { enrollment })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        vault.transaction(|conn| {
            let signer = load_identity(conn)?;
            let own = Fixed(signer.public().try_into()?);
            let state = State {
                connection,
                queue,
                read,
                own,
                invitations: Vec::new(),
                chats: Vec::new(),
                outbox: Vec::new(),
                processed: Vec::new(),
            };
            state.save(conn)
        })?;
        Ok(Self {
            vault,
            mailbox,
            fetch_after: 0,
            post_after: None,
            retry_at: HashMap::new(),
        })
    }

    pub fn open(
        mut vault: Vault,
        mailbox: Box<dyn Mailbox>,
    ) -> Result<Self> {
        vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let public: Vec<u8> = record_get(conn, "identity-public")?
                .ok_or_else(|| anyhow!("stored identity missing"))?;
            ensure!(public == state.own.0, "stored identity mismatch");
            ensure!(
                load_identity(conn)?.public() == state.own.0,
                "stored signer mismatch"
            );
            // Messages from before read markers count as read.
            let mut changed = false;
            for chat in &mut state.chats {
                if chat.read_count.is_none() {
                    chat.read_count = Some(chat.messages.len() as u64);
                    changed = true;
                }
            }
            if changed {
                state.save(conn)?;
            }
            Ok(())
        })?;
        Ok(Self {
            vault,
            mailbox,
            fetch_after: 0,
            post_after: None,
            retry_at: HashMap::new(),
        })
    }

    pub fn create_invitation(&mut self) -> Result<String> {
        let state = self.state()?;
        ensure!(state.invitations.len() < 256, "invitation limit");
        let now = now()?;
        let route = self.grant(&state, now)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let provider = Provider::new(conn);
            let signer = load_identity(conn)?;
            let credential = CredentialWithKey {
                credential: BasicCredential::new(signer.to_public_vec())
                    .into(),
                signature_key: signer.to_public_vec().into(),
            };
            let bundle = KeyPackage::builder()
                .key_package_lifetime(Lifetime::new(RETENTION))
                .build(SUITE, &provider, &signer, credential)?;
            let package = bundle.key_package();
            let id = token()?;
            let expires_at = now + INVITE_LIFETIME;
            let invitation = Invitation::issue(
                crate::invite::InviteFields {
                    id: id.clone(),
                    issued_at: now,
                    expires_at,
                    endpoint: state.connection.endpoint.clone(),
                    pin: state.connection.pin.clone(),
                    queue: state.queue.clone(),
                    write: route.write.clone(),
                    key_package: package.tls_serialize_detached()?,
                },
                &signer,
            )?;
            state.invitations.push(InviteRecord {
                id,
                expires_at,
                used: false,
                grant: route,
                key_ref: package
                    .hash_ref(provider.crypto())?
                    .as_slice()
                    .to_vec(),
            });
            state.save(conn)?;
            invitation.encode()
        })
    }

    pub fn import_invitation(&mut self, text: &str) -> Result<ChatId> {
        let now = now()?;
        let invite = Invitation::decode(text, now)
            .map_err(|_| JoinProblem::Invalid)?;
        let state = self.state()?;
        ensure!(invite.identity != state.own, JoinProblem::OwnInvitation);
        ensure!(
            invite.fields.endpoint == state.connection.endpoint
                && invite.fields.pin == state.connection.pin,
            JoinProblem::OtherService
        );
        if let Some(chat) = state.chats.iter().find(|chat| {
            chat.creator == state.own
                && chat.invitation_id == invite.fields.id
        }) {
            return Ok(chat.id.clone());
        }
        ensure!(state.chats.len() < 128, "chat limit");
        let return_route = self.grant(&state, now)?;
        let package = invite.key_package()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let (gid, welcome) = chat_crypto::create(conn, &package)?;
            let id = hex::encode(&gid);
            let setup_id = token()?;
            let app = App::Setup {
                version: 1,
                message_id: token()?,
                setup_id: setup_id.clone(),
                invitation_id: invite.fields.id.clone(),
                creator: state.own.clone(),
                queue: state.queue.clone(),
                write: return_route.write.clone(),
                expires_at: return_route.expires_at,
            };
            let control = seal(conn, &gid, &app)?;
            let envelope = Envelope::Setup {
                welcome: im_wire::Blob::new(welcome)?,
                control,
            };
            let chat = Chat {
                id: id.clone(),
                peer: invite.identity.clone(),
                creator: state.own.clone(),
                setup: Setup::Pending,
                setup_id,
                invitation_id: invite.fields.id.clone(),
                expires_at: invite.fields.expires_at,
                route: Route {
                    grant_id: None,
                    queue: invite.fields.queue.clone(),
                    write: invite.fields.write.clone(),
                    expires_at: 0,
                },
                incoming: return_route,
                verified: None,
                candidate: None,
                messages: Vec::new(),
                draft: String::new(),
                label: None,
                read_count: Some(0),
                problem: None,
            };
            state.enqueue(&chat, envelope, Purpose::Setup, None)?;
            state.chats.push(chat);
            state.save(conn)?;
            Ok(id)
        })
    }

    pub fn sync(&mut self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        self.mailbox.set_deadline(Some(deadline));
        let result = self.sync_until(deadline);
        self.mailbox.set_deadline(None);
        result
    }

    fn sync_until(&mut self, deadline: Instant) -> Result<()> {
        let state = self.state()?;
        let Reply::Items { entries } =
            self.mailbox.request(Operation::Fetch {
                queue: state.queue.clone(),
                read: state.read.clone(),
                limit: 32,
                after_position: self.fetch_after,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        ensure!(entries.len() <= 32, "fetch limit exceeded");
        let mut cursor = self.fetch_after;
        let empty = entries.is_empty();
        for entry in entries {
            if Instant::now() >= deadline {
                break;
            }
            ensure!(entry.position > cursor, "invalid queue order");
            cursor = entry.position;
            if self.receive(entry.payload.data())? {
                ensure!(
                    matches!(
                        self.mailbox.request(Operation::Ack {
                            queue: state.queue.clone(),
                            read: state.read.clone(),
                            envelope_id: entry.envelope_id,
                        })?,
                        Reply::Done
                    ),
                    "unexpected service response"
                );
            }
        }
        self.fetch_after = if empty { 0 } else { cursor };
        if Instant::now() < deadline {
            self.flush()?;
        }
        Ok(())
    }

    pub fn send(&mut self, id: ChatId, text: &str) -> Result<MessageId> {
        ensure!(!text.is_empty() && text.len() <= MAX_TEXT, "text limit");
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            if let Some(problem) = chat.delivery_problem(now()?) {
                if matches!(
                    problem,
                    Problem::Unauthorized
                        | Problem::Expired
                        | Problem::RetentionExpired
                        | Problem::Conflict
                ) {
                    return Err(ClientProblem(problem).into());
                }
            }
            ensure!(
                chat.setup == Setup::Ready && chat.candidate.is_none(),
                "chat is not ready for sending"
            );
            let message_id = token()?;
            let message = hex::encode(message_id.0);
            let body = seal(
                conn,
                &hex::decode(&id)?,
                &App::Text {
                    version: 1,
                    message_id,
                    text: text.to_owned(),
                    timestamp: now()?,
                },
            )?;
            let chat = chat.clone();
            state.enqueue(
                &chat,
                Envelope::Mls { body },
                Purpose::Text { message: message.clone() },
                None,
            )?;
            state.chats[index].messages.push(History {
                id: message.clone(),
                outgoing: true,
                text: text.to_owned(),
                timestamp: now()?,
                delivery: Delivery::Queued,
            });
            state.chats[index].draft.clear();
            state.save(conn)?;
            Ok(message)
        })
    }

    pub fn verify(&mut self, id: ChatId, snapshot: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &state.chats[index];
            ensure!(
                chat.setup == Setup::Ready
                    && chat.candidate.is_none()
                    && code(&state.own, &chat.peer)? == snapshot,
                "displayed identity is no longer current"
            );
            state.chats[index].verified = Some(Compared {
                own: state.own.clone(),
                peer: chat.peer.clone(),
                version: 1,
                at: now()?,
            });
            state.save(conn)
        })
    }

    pub fn set_draft(&mut self, id: ChatId, text: &str) -> Result<()> {
        ensure!(text.len() <= MAX_TEXT, "draft limit");
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            state.chats[index].draft = text.to_owned();
            state.save(conn)
        })
    }

    pub fn rename(&mut self, id: ChatId, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.len() <= MAX_LABEL
                && !name.chars().any(unsafe_display_char),
            "invalid chat name"
        );
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            state.chats[index].label = Some(name.to_owned());
            state.save(conn)
        })
    }

    pub fn mark_read(&mut self, id: ChatId) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(&id)?;
            let chat = &mut state.chats[index];
            chat.read_count = Some(chat.messages.len() as u64);
            state.save(conn)
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let state = self.state()?;
        let mut chats = Vec::new();
        for chat in &state.chats {
            let verification = if chat.candidate.is_some() {
                Verification::KeyChanged
            } else if chat.verified.as_ref().is_some_and(|record| {
                record.version == 1
                    && record.own == state.own
                    && record.peer == chat.peer
            }) {
                Verification::Verified
            } else {
                Verification::Unverified
            };
            chats.push(ChatView {
                id: chat.id.clone(),
                label: chat.label.clone().unwrap_or_else(|| {
                    format!("peer {}", hex::encode(&chat.peer.0[..4]))
                }),
                setup: chat.setup,
                verification,
                verification_code: code(&state.own, &chat.peer)?,
                messages: chat
                    .messages
                    .iter()
                    .map(|message| MessageView {
                        id: message.id.clone(),
                        outgoing: message.outgoing,
                        text: message.text.clone(),
                        timestamp: message.timestamp,
                        delivery: message.delivery,
                    })
                    .collect(),
                draft: chat.draft.clone(),
                problem: chat.delivery_problem(now()?),
                unread: chat.unread(),
                first_unread: chat.first_unread(),
            });
        }
        Ok(Snapshot {
            chats,
            own_label: format!("id {}", hex::encode(&state.own.0[..4])),
            server: state.connection.endpoint.clone(),
        })
    }

    fn state(&self) -> Result<State> {
        self.vault
            .get(STATE)?
            .ok_or_else(|| anyhow!("stored client missing"))
    }

    fn grant(&mut self, state: &State, now: u64) -> Result<Route> {
        let Reply::Grant { grant_id, write, expires_at } =
            self.mailbox.request(Operation::CreateGrant {
                queue: state.queue.clone(),
                read: state.read.clone(),
                expires_at: now + RETENTION,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        ensure!(
            expires_at >= now + INVITE_LIFETIME
                && expires_at <= now + RETENTION,
            "invalid grant expiry"
        );
        Ok(Route {
            grant_id: Some(grant_id),
            queue: state.queue.clone(),
            write,
            expires_at,
        })
    }
}
