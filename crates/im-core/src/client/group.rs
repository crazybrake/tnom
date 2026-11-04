//! Groups: create, invite, approve, and the group part of sync.

use super::state::*;
use super::{create_log, ChatId, Client, Problem};
use crate::{
    chat_crypto::{self, Opened, Plan},
    group::{
        contact::{open_request, ContactCode, LIFETIME, MAX_LINK_LIFE},
        load_signer, new_identity, GroupKind, GroupState, InviteKind,
        InviteRecord, LogRef, MemberId, Rights, Role,
    },
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{Blob, Fixed, LogId, Operation, Reply, Token, MAX_FETCH};
use openmls::prelude::KeyPackage;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::Zeroizing;

/// The start of a welcome record in a reply log of a group joiner. The
/// log number of the add commit follows, so the joiner starts there.
const WELCOME_MAGIC: &[u8; 4] = b"IMW1";
const DAY: u64 = 24 * 60 * 60;
const MAX_LINK_USES: u32 = 1000;

/// Why a group action is refused. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupProblem {
    NotAllowed,
    Busy,
    Ended,
}

impl GroupProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::NotAllowed => "You do not have this right",
            Self::Busy => "Another group change is in progress; try again",
            Self::Ended => "This invitation is used up or expired",
        }
    }
}

impl fmt::Display for GroupProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for GroupProblem {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InviteOptions {
    pub kind: InviteKind,
    pub uses: u32,
    pub days: u32,
    pub approval: bool,
}

/// The tokens that the rights of one member need.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Access {
    read: Token,
    write: Option<Token>,
    manage: Option<Token>,
}

/// The join secret of an invitation. Each member can compute it, but
/// only a manager can fetch the requests it seals, and only a code
/// holder has the write token of the join box.
pub(super) fn invite_secret(id: &Token) -> Token {
    let mut hash = Sha256::new();
    hash.update(b"im-invite-secret-v1\0");
    hash.update(id.0);
    Fixed(hash.finalize().into())
}

fn own_rights(chat: &Chat) -> Rights {
    chat.group_state
        .as_ref()
        .map_or(Rights(0), |state| state.rights_of(&chat.own))
}

fn group_chat(state: &State, id: &str) -> Result<usize> {
    let index = state.chat_index(id)?;
    let chat = &state.chats[index];
    ensure!(
        chat.kind == GroupKind::Group && chat.ready(),
        "not a ready group"
    );
    Ok(index)
}

fn need(chat: &Chat, right: u8) -> Result<()> {
    ensure!(own_rights(chat).has(right), GroupProblem::NotAllowed);
    ensure!(chat.pending_commit.is_none(), GroupProblem::Busy);
    Ok(())
}

/// Makes a commit with the plan and saves it as pending.
fn start_commit(
    conn: &Connection,
    chat: &mut Chat,
    plan: Plan,
    replies: Vec<LogRef>,
    close: Vec<LogId>,
    user: bool,
) -> Result<()> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let signer = load_signer(conn, &chat.own)?;
    let access = plan
        .adds
        .iter()
        .map(|package| {
            super::sync::member(
                package.leaf_node().signature_key().as_slice(),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let (commit, welcome) =
        chat_crypto::commit(conn, &gid, &signer, plan)?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: None,
        welcome: welcome.map(Blob::new).transpose()?,
        replies,
        access,
        close,
        user,
    });
    Ok(())
}

/// A new state with the requests added: each uses one use of its
/// invitation, and a used-up invitation goes away with its join box.
fn with_adds(
    state: &GroupState,
    requests: &[StoredRequest],
) -> (GroupState, Vec<LogId>) {
    let mut next = state.clone();
    let mut close = Vec::new();
    for request in requests {
        next.roles.insert(request.member.clone(), Role::Member);
        if let Some(record) = next
            .invites
            .iter_mut()
            .find(|record| record.id == request.invite)
        {
            record.uses_left = record.uses_left.saturating_sub(1);
        }
    }
    next.invites.retain(|record| {
        if record.uses_left == 0 {
            close.push(record.join_box.clone());
        }
        record.uses_left > 0
    });
    (next, close)
}

fn package(request: &StoredRequest) -> Result<KeyPackage> {
    super::sync::valid_package(request.package.data())
}

impl Client {
    pub fn create_group(&mut self, title: &str) -> Result<ChatId> {
        let state = self.state()?;
        ensure!(
            state.chats.len() < MAX_CHATS,
            super::ClientProblem(Problem::ProfileFull)
        );
        ensure!(crate::group::valid_title(title), "invalid group title");
        let (log, manage) =
            create_log(self.mailbox.as_mut(), &state.enrollment)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let (signer, credential, own) = new_identity(conn)?;
            let group_state = GroupState::group(
                log.log.clone(),
                log.read.clone(),
                title,
                own.clone(),
            )?;
            let gid = chat_crypto::create_group(
                conn,
                &signer,
                credential,
                &group_state,
            )?;
            let mut chat = Chat::new(own.clone(), Stage::Ready)?;
            chat.kind = GroupKind::Group;
            chat.group = Some(gid);
            chat.creator = Some(own);
            chat.log = Some(log.clone());
            chat.manage = Some(manage.clone());
            chat.group_state = Some(group_state);
            let id = chat.id.clone();
            state.chats.push(chat);
            state.save(conn)?;
            Ok(id)
        })
    }

    /// Creates an invitation code. The invitation works after its commit
    /// merges.
    pub fn create_invite(
        &mut self,
        id: ChatId,
        options: InviteOptions,
    ) -> Result<String> {
        let (uses, life) = match options.kind {
            InviteKind::Once => (1, LIFETIME),
            InviteKind::Link => {
                ensure!(
                    (1..=MAX_LINK_USES).contains(&options.uses)
                        && (1..=30).contains(&options.days),
                    "invalid invitation options"
                );
                (options.uses, u64::from(options.days) * DAY)
            }
        };
        let state = self.state()?;
        let index = group_chat(&state, &id)?;
        let chat = &state.chats[index];
        need(chat, Rights::INVITE)?;
        let manage =
            chat.manage.clone().ok_or(GroupProblem::NotAllowed)?;
        let log = chat.log.clone().ok_or_else(invalid)?;
        let title = chat
            .group_state
            .as_ref()
            .map(|state| state.title.clone())
            .ok_or_else(invalid)?;
        let Reply::JoinBox { join_box, write } =
            self.mailbox.request(Operation::CreateJoinBox {
                enrollment: state.enrollment.clone(),
                log: log.log.clone(),
                manage,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        let invite = token()?;
        let secret = invite_secret(&invite);
        let expires_at = now()? + life.min(MAX_LINK_LIFE);
        let code = ContactCode {
            endpoint: state.connection.endpoint.clone(),
            pin: state.connection.pin.clone(),
            join_box: join_box.clone(),
            write,
            secret: Zeroizing::new(secret.0),
            expires_at,
            kind: GroupKind::Group,
            title: Some(title),
        };
        let text = code.encode()?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let chat = &mut state.chats[index];
            need(chat, Rights::INVITE)?;
            let mut next = chat.group_state.clone().ok_or_else(invalid)?;
            next.invites.push(InviteRecord {
                id: invite.clone(),
                kind: options.kind,
                uses_left: uses,
                expires_at,
                approval: options.approval,
                join_box: join_box.clone(),
                creator: chat.own.clone(),
            });
            let plan = Plan {
                adds: Vec::new(),
                removes: Vec::new(),
                state: Some(next),
            };
            start_commit(conn, chat, plan, Vec::new(), Vec::new(), true)?;
            state.save(conn)
        })?;
        Ok(text.to_string())
    }

    /// Ends an invitation. `number` counts from 1 in the list of
    /// invitations.
    pub fn revoke_invite(
        &mut self,
        id: ChatId,
        number: usize,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let chat = &mut state.chats[index];
            need(chat, Rights::INVITE)?;
            let mut next = chat.group_state.clone().ok_or_else(invalid)?;
            ensure!(
                (1..=next.invites.len()).contains(&number),
                "no such invitation"
            );
            let record = next.invites.remove(number - 1);
            let plan = Plan {
                adds: Vec::new(),
                removes: Vec::new(),
                state: Some(next),
            };
            start_commit(
                conn,
                chat,
                plan,
                Vec::new(),
                vec![record.join_box],
                true,
            )?;
            state.save(conn)
        })
    }

    /// Adds the person of a waiting request. `number` counts from 1.
    pub fn approve(&mut self, id: ChatId, number: usize) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let chat = &mut state.chats[index];
            need(chat, Rights::INVITE)?;
            let waiting: Vec<_> = chat
                .requests
                .iter()
                .filter(|r| !r.auto)
                .cloned()
                .collect();
            ensure!(
                (1..=waiting.len()).contains(&number),
                "no such request"
            );
            let request = waiting[number - 1].clone();
            let current = chat.group_state.clone().ok_or_else(invalid)?;
            let live = current.invites.iter().any(|record| {
                record.id == request.invite
                    && record.uses_left > 0
                    && record.expires_at > now().unwrap_or(u64::MAX)
            });
            if !live {
                chat.requests.retain(|r| r.member != request.member);
                state.save(conn)?;
                return Err(GroupProblem::Ended.into());
            }
            let (next, close) =
                with_adds(&current, std::slice::from_ref(&request));
            let plan = Plan {
                adds: vec![package(&request)?],
                removes: Vec::new(),
                state: Some(next),
            };
            start_commit(
                conn,
                chat,
                plan,
                vec![request.reply],
                close,
                true,
            )?;
            state.save(conn)
        })
    }

    /// Drops a waiting request. `number` counts from 1.
    pub fn reject(&mut self, id: ChatId, number: usize) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let chat = &mut state.chats[index];
            ensure!(
                own_rights(chat).has(Rights::INVITE),
                GroupProblem::NotAllowed
            );
            let waiting: Vec<_> = chat
                .requests
                .iter()
                .filter(|r| !r.auto)
                .cloned()
                .collect();
            ensure!(
                (1..=waiting.len()).contains(&number),
                "no such request"
            );
            let member = waiting[number - 1].member.clone();
            chat.requests.retain(|r| r.member != member);
            state.save(conn)
        })
    }

    /// The group part of sync: append a waiting commit, read the log,
    /// and read the join boxes.
    pub(super) fn sync_group(&mut self, id: &str) -> Result<()> {
        self.append_commit(id)?;
        self.read_log(id)?;
        self.read_boxes(id)?;
        self.append_commit(id)?;
        self.read_log(id)?;
        self.close_boxes(id)
    }

    fn append_commit(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        let Some(pending) = chat.pending_commit.clone() else {
            return Ok(());
        };
        if pending.seq.is_some() {
            return Ok(());
        }
        let log = chat.log.clone().ok_or_else(invalid)?;
        let Reply::Appended { seq } =
            self.mailbox.request(Operation::Append {
                log: log.log,
                write: log.write,
                record: pending.commit.clone(),
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            if let Some(pending) = chat.pending_commit.as_mut() {
                pending.seq = Some(seq);
            }
            chat.note_own_record(seq);
            state.save(conn)
        })
    }

    /// A manager reads the join box of each invitation. A request for an
    /// invitation without approval is added at once by its creator.
    fn read_boxes(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = state.chats[index].clone();
        let (Some(manage), Some(log), Some(group)) = (
            chat.manage.clone(),
            chat.log.clone(),
            chat.group_state.clone(),
        ) else {
            return Ok(());
        };
        if !own_rights(&chat).has(Rights::INVITE) {
            return Ok(());
        }
        let now = now()?;
        for record in &group.invites {
            if record.expires_at <= now {
                continue;
            }
            let mut after = chat
                .box_cursors
                .iter()
                .find(|(invite, _)| *invite == record.id)
                .map_or(0, |(_, after)| *after);
            loop {
                let Reply::Joins { requests } =
                    self.mailbox.request(Operation::FetchJoins {
                        log: log.log.clone(),
                        manage: manage.clone(),
                        join_box: record.join_box.clone(),
                        after,
                    })?
                else {
                    return Err(anyhow!("unexpected service response"));
                };
                let count = requests.len();
                let secret = invite_secret(&record.id);
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    let chat = &mut state.chats[index];
                    for entry in &requests {
                        after = after.max(entry.number);
                        let found =
                            open_request(&secret.0, entry.request.data())
                                .ok()
                                .and_then(|request| {
                                    let package =
                                        super::sync::valid_package(
                                            &request.key_package,
                                        )
                                        .ok()?;
                                    Some((request, package))
                                });
                        let Some((request, package)) = found else {
                            continue;
                        };
                        let Ok(member) = super::sync::member(
                            package.leaf_node().signature_key().as_slice(),
                        ) else {
                            continue;
                        };
                        let known = group.roles.contains_key(&member)
                            || chat
                                .requests
                                .iter()
                                .any(|r| r.member == member);
                        if !known {
                            chat.requests.push(StoredRequest {
                                invite: record.id.clone(),
                                package: Blob::new(request.key_package)?,
                                reply: request.reply,
                                member,
                                auto: !record.approval,
                            });
                        }
                    }
                    chat.box_cursors
                        .retain(|(invite, _)| *invite != record.id);
                    chat.box_cursors.push((record.id.clone(), after));
                    state.save(conn)
                })?;
                if count < MAX_FETCH as usize {
                    break;
                }
            }
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            if chat.pending_commit.is_some() {
                return Ok(());
            }
            let current = chat.group_state.clone().ok_or_else(invalid)?;
            let mut chosen: Vec<StoredRequest> = Vec::new();
            for request in chat.requests.iter().filter(|r| r.auto) {
                let Some(record) = current
                    .invites
                    .iter()
                    .find(|r| r.id == request.invite)
                else {
                    continue;
                };
                let used = chosen
                    .iter()
                    .filter(|r| r.invite == record.id)
                    .count();
                if record.creator == chat.own
                    && record.expires_at > now
                    && (used as u64) < u64::from(record.uses_left)
                {
                    chosen.push(request.clone());
                }
            }
            if chosen.is_empty() {
                return state.save(conn);
            }
            let (next, close) = with_adds(&current, &chosen);
            let adds =
                chosen.iter().map(package).collect::<Result<Vec<_>>>()?;
            let replies = chosen.iter().map(|r| r.reply.clone()).collect();
            let plan =
                Plan { adds, removes: Vec::new(), state: Some(next) };
            start_commit(conn, chat, plan, replies, close, false)?;
            state.save(conn)
        })
    }

    /// Closes the join boxes of ended invitations, so that a joiner gets
    /// a clear answer.
    fn close_boxes(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        let (Some(manage), Some(log), Some(group)) = (
            chat.manage.clone(),
            chat.log.clone(),
            chat.group_state.clone(),
        ) else {
            return Ok(());
        };
        let now = now()?;
        let mut boxes: Vec<LogId> = group
            .invites
            .iter()
            .filter(|record| record.expires_at <= now)
            .map(|record| record.join_box.clone())
            .collect();
        boxes.extend(chat.closing.iter().cloned());
        // A failure only leaves a box that no manager reads.
        for join_box in boxes {
            let _ = self.mailbox.request(Operation::CloseJoinBox {
                log: log.log.clone(),
                manage: manage.clone(),
                join_box,
            });
        }
        if !chat.closing.is_empty() {
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                state.chats[index].closing.clear();
                state.save(conn)
            })?;
        }
        Ok(())
    }
}

/// Handles one record of a group log. A record that cannot be read is
/// skipped, so that it cannot stop the records after it.
pub(super) fn receive_group(
    conn: &Connection,
    state: &mut State,
    index: usize,
    record: &im_wire::Record,
) -> Result<()> {
    let chat = &mut state.chats[index];
    chat.cursor = chat.cursor.max(record.seq);
    let Some(gid) = chat.group.clone() else {
        return Ok(());
    };
    if chat.own_records.contains(&record.seq) {
        let own = chat
            .pending_commit
            .as_ref()
            .is_some_and(|pending| pending.seq == Some(record.seq));
        if own && chat_crypto::pending_commit(conn, &gid)? {
            chat_crypto::merge_pending(conn, &gid)?;
            let pending =
                chat.pending_commit.take().ok_or_else(invalid)?;
            merged(conn, state, index, Some((pending, record.seq)))?;
        }
        return Ok(());
    }
    match chat_crypto::open_group(conn, &gid, record.payload.data()) {
        Ok(Opened::Text(plaintext, from)) => match decode(&plaintext) {
            Ok(App::Text { version, message_id, text, timestamp }) => {
                let id = message_id.encode();
                if super::sync::valid_text(version, &text)
                    && !chat
                        .messages
                        .iter()
                        .any(|message| message.id == id)
                {
                    chat.messages.push(History {
                        id,
                        outgoing: false,
                        text,
                        timestamp,
                        delivery: super::Delivery::PeerReceived,
                    });
                }
                Ok(())
            }
            Ok(App::Access { to, sealed, .. }) if to == chat.own => {
                receive_access(conn, chat, &gid, &from, sealed.data())
            }
            _ => Ok(()),
        },
        Ok(Opened::Commit(_)) => {
            // MLS drops an own pending commit when another commit merges.
            let lost = chat.pending_commit.take();
            if lost.as_ref().is_some_and(|pending| pending.user) {
                chat.problem = Some(Problem::Changed);
            }
            merged(conn, state, index, None)
        }
        Ok(Opened::Leaving(_)) => Ok(()),
        Err(error) if error.is::<rusqlite::Error>() => Err(error),
        Err(_) => Ok(()),
    }
}

/// Takes the tokens of an access record. MLS names the sender, which
/// must hold the manage token, and each token must match own rights.
fn receive_access(
    conn: &Connection,
    chat: &mut Chat,
    gid: &[u8],
    from: &MemberId,
    sealed: &[u8],
) -> Result<()> {
    let Some(group) = chat.group_state.clone() else {
        return Ok(());
    };
    if !group.holds_manage(from) {
        return Ok(());
    }
    let signer = load_signer(conn, &chat.own)?;
    let Ok(plaintext) =
        chat_crypto::open_from_group(conn, gid, &signer, sealed)
    else {
        return Ok(());
    };
    let plaintext = Zeroizing::new(plaintext);
    let Ok(access) = serde_json::from_slice::<Access>(&plaintext) else {
        return Ok(());
    };
    // An old record names an old read token, so it cannot undo a
    // rotation.
    let Some(log) = chat.log.as_mut() else {
        return Ok(());
    };
    if access.read != group.read {
        return Ok(());
    }
    let manager = group.holds_manage(&chat.own);
    if let Some(write) = access.write {
        if manager || group.rights_of(&chat.own).has(Rights::SEND) {
            log.write = write;
            chat.writable = true;
        }
    }
    if access.manage.is_some() && manager {
        chat.manage = access.manage;
    }
    Ok(())
}

/// Updates the chat after a merged commit. For an own commit, it queues
/// the welcome, the access records, and the box closes.
fn merged(
    conn: &Connection,
    state: &mut State,
    index: usize,
    own: Option<(PendingCommit, u64)>,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let group = chat_crypto::state(conn, &gid)?;
    chat.requests.retain(|request| {
        !group.roles.contains_key(&request.member)
            && group
                .invites
                .iter()
                .any(|record| record.id == request.invite)
    });
    chat.box_cursors.retain(|(invite, _)| {
        group.invites.iter().any(|record| record.id == *invite)
    });
    chat.group_state = Some(group.clone());
    let Some((pending, seq)) = own else {
        return Ok(());
    };
    let chat_id = chat.id.clone();
    let mut outgoing = Vec::new();
    for member in &pending.access {
        let rights = group.rights_of(member);
        let log = chat.log.clone().ok_or_else(invalid)?;
        let access = Access {
            read: group.read.clone(),
            write: (rights.has(Rights::SEND)
                || group.holds_manage(member))
            .then(|| log.write.clone()),
            manage: group
                .holds_manage(member)
                .then(|| chat.manage.clone())
                .flatten(),
        };
        let plaintext = Zeroizing::new(serde_json::to_vec(&access)?);
        let sealed =
            chat_crypto::seal_to_member(conn, &gid, member, &plaintext)?;
        // MLS carries the record, so the receiver knows its sender.
        let payload = seal(
            conn,
            chat,
            &App::Access {
                version: 1,
                to: member.clone(),
                sealed: Blob::new(sealed)?,
            },
        )?;
        outgoing.push(Outgoing {
            chat: chat_id.clone(),
            payload,
            purpose: Purpose::Access,
            log: None,
        });
    }
    if let Some(welcome) = &pending.welcome {
        for reply in &pending.replies {
            let mut payload = WELCOME_MAGIC.to_vec();
            payload.extend_from_slice(&seq.to_be_bytes());
            payload.extend_from_slice(welcome.data());
            outgoing.push(Outgoing {
                chat: chat_id.clone(),
                payload: Blob::new(payload)?,
                purpose: Purpose::Welcome,
                log: Some(reply.clone()),
            });
        }
    }
    // The welcome goes first, so that the access record is not the
    // only thing a stop leaves behind.
    outgoing.sort_by_key(|item| !matches!(item.purpose, Purpose::Welcome));
    for item in outgoing {
        if state.outbox.len() < MAX_OUTBOX {
            state.outbox.push(item);
        }
    }
    let chat = &mut state.chats[index];
    chat.closing.extend(pending.close);
    Ok(())
}

/// Joins a group from a welcome record of the reply log.
pub(super) fn join_from_welcome(
    conn: &Connection,
    chat: &mut Chat,
    data: &[u8],
) -> Result<bool> {
    let Some(rest) = data.strip_prefix(WELCOME_MAGIC) else {
        return Ok(false);
    };
    if rest.len() < 8 {
        return Ok(false);
    }
    let (seq, welcome) = rest.split_at(8);
    let seq = u64::from_be_bytes(seq.try_into()?);
    let Ok((gid, group)) =
        chat_crypto::join_group(conn, welcome, &chat.own)
    else {
        return Ok(false);
    };
    chat.group = Some(gid);
    chat.kind = GroupKind::Group;
    chat.creator = group.owner().cloned();
    chat.log = Some(LogRef {
        log: group.log.clone(),
        read: group.read.clone(),
        write: Fixed([0; 32]),
    });
    chat.writable = false;
    chat.cursor = seq;
    chat.group_state = Some(group);
    chat.stage = Stage::Ready;
    Ok(true)
}
