//! Groups: create, invite, approve, and the group part of sync.

use super::state::*;
use super::tokens;
use super::{hash, ChatId, Client, Problem};
use crate::group::device::DeviceChange;
use crate::mailbox::ServiceError;
use crate::{
    chat_crypto::{self, Opened, Plan},
    group::{
        check,
        contact::{
            open_request, seal_refusal, ContactCode, GroupAdmission,
            RefusalReason, LIFETIME, MAX_LINK_LIFE,
        },
        device,
        extension::valid_note,
        load_signer, new_identity, Change, GroupKind, GroupState,
        InviteKind, InviteRecord, LogRef, MemberId, Rights, Role,
    },
};
use anyhow::{anyhow, ensure, Result};
use im_wire::{
    Blob, Code, Fixed, LogId, Operation, Reply, Token, MAX_ANSWER,
    MAX_FETCH,
};
use openmls::prelude::KeyPackage;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fmt};
use zeroize::Zeroizing;

/// The start of a welcome record in a reply log of a group joiner. The
/// log number of the add commit follows, so the joiner starts there.
const WELCOME_MAGIC: &[u8; 4] = b"IMW2";
const DAY: u64 = 24 * 60 * 60;
const MAX_LINK_USES: u32 = 1000;

/// Why a group action is refused. A person can act on each reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupProblem {
    NotAllowed,
    Busy,
    Ended,
    OwnerMustStay,
    Full,
}

impl GroupProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::NotAllowed => "You do not have this right",
            Self::Busy => "Another group change is in progress; try again",
            Self::Ended => "This invitation is used up or expired",
            Self::OwnerMustStay => {
                "Give the owner role to another member first"
            }
            Self::Full => {
                "The group is full: it has the most members it can take"
            }
        }
    }
}

impl fmt::Display for GroupProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for GroupProblem {}

/// The leave of a chat could not tell the others: the server of the
/// chat does not answer. The chat stays; `delete_here` deletes it on
/// this device only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatServerDown;

impl fmt::Display for ChatServerDown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The server of this chat does not answer")
    }
}

impl std::error::Error for ChatServerDown {}

/// A failed request to the gateway of a chat that is down gets the
/// context `ChatServerDown`; other errors stay as they are.
fn mark_down(error: anyhow::Error) -> anyhow::Error {
    if super::gateways::is_down(&error) {
        error.context(ChatServerDown)
    } else {
        error
    }
}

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
pub(super) struct Access {
    pub read: Token,
    pub write: Option<Token>,
    pub manage: Option<Token>,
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

/// A ready group that can take a change: a lost chat takes none.
pub(super) fn group_chat(state: &State, id: &str) -> Result<usize> {
    let index = ready_group(state, id)?;
    if state.chats[index].lost {
        let problem =
            super::transfer::lost_problem(state, &state.chats[index]);
        return Err(super::ClientProblem(problem).into());
    }
    Ok(index)
}

/// A ready group, also a lost one.
pub(super) fn ready_group(state: &State, id: &str) -> Result<usize> {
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

/// A one-time code admits with no approval. Each link request waits,
/// also of an old link record with no approval flag.
fn auto_admits(record: &InviteRecord) -> bool {
    record.kind == InviteKind::Once
}

/// An owner or an admin with `invite` approves a link request; a
/// member with `invite` only invites.
fn may_approve(chat: &Chat) -> bool {
    let Some(group) = &chat.group_state else {
        return false;
    };
    crate::group::may_approve(group, &chat.own)
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static ADD_LIMITS: std::cell::Cell<Option<(usize, usize)>> =
        const { std::cell::Cell::new(None) };
}

/// Lower limits of an add for the commits of this thread: the members
/// and the bytes of the commit.
#[cfg(feature = "test-hooks")]
pub(super) fn set_add_limits(limits: Option<(usize, usize)>) {
    ADD_LIMITS.with(|cell| cell.set(limits));
}

/// The most members of a group and the most bytes of an add commit: a
/// commit goes as one record of the group log.
fn add_limits() -> (usize, usize) {
    let limits = (crate::group::rules::MAX_MEMBERS, im_wire::MAX_ENVELOPE);
    #[cfg(feature = "test-hooks")]
    if let Some((members, bytes)) = ADD_LIMITS.with(std::cell::Cell::get) {
        return (members.min(limits.0), bytes.min(limits.1));
    }
    limits
}

/// The bytes that a welcome record adds to the welcome: the magic, the
/// log number, the chain hash, and a sealed tree reference.
const WELCOME_HEAD: usize = 4 + 8 + 32 + 170;

/// Makes a commit with the plan and saves it as pending. An add that
/// the group cannot take gives `GroupProblem::Full`, and nothing is
/// pending: too many members, a commit over its record, or a welcome
/// with no tree over its answer slot.
pub(super) fn start_commit(
    conn: &Connection,
    chat: &mut Chat,
    plan: Plan,
    replies: Vec<Target>,
    close: Vec<LogId>,
    user: bool,
) -> Result<()> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let signer = load_signer(conn, chat.own_leaf())?;
    let access = plan
        .adds
        .iter()
        .map(|package| {
            // A device gets its record as a leaf of the root it links.
            device::root_of(package.leaf_node(), &gid)
        })
        .collect::<Result<Vec<_>>>()?;
    let title = plan.state.as_ref().and_then(|next| {
        chat.group_state
            .as_ref()
            .filter(|current| current.title != next.title)
            .map(|_| next.title.clone())
    });
    let adds = !plan.adds.is_empty();
    let (most_members, most_bytes) = add_limits();
    let members = plan.state.as_ref().map_or(0, |next| next.roles.len());
    ensure!(!adds || members <= most_members, GroupProblem::Full);
    // A large welcome of a group sends its tree apart; a direct chat
    // has at most two people.
    let inline = if chat.kind == GroupKind::Group {
        super::tree_object::inline_limit()
    } else {
        usize::MAX
    };
    let committed = chat_crypto::commit(conn, &gid, &signer, plan, inline)
        .map_err(|error| {
            if error.is::<chat_crypto::RuleBroken>() {
                GroupProblem::NotAllowed.into()
            } else {
                error
            }
        })?;
    let welcome = committed.welcome.as_ref().map_or(0, Vec::len);
    if adds
        && (committed.commit.len() > most_bytes
            || welcome + WELCOME_HEAD > im_wire::MAX_ANSWER)
    {
        chat_crypto::clear_pending(conn, &gid)?;
        return Err(GroupProblem::Full.into());
    }
    super::tree_object::keep_out(
        conn,
        &chat.id,
        &committed.commit,
        committed.tree,
    )?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(committed.commit)?,
        seq: None,
        welcome: committed.welcome.map(Blob::new).transpose()?,
        replies,
        access,
        close,
        user,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(committed.leaving),
        device: None,
        rekey: None,
        returned: None,
        title,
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
        let gateway = self.state()?.creation_gateway()?;
        self.create_group_on(gateway, title)
    }

    /// Creates a group on the selected server, without a fallback.
    pub fn create_group_on(
        &mut self,
        gateway: super::GatewayId,
        title: &str,
    ) -> Result<ChatId> {
        let state = self.state()?;
        state.access(gateway)?;
        ensure!(
            state.chats.len() < MAX_CHATS,
            super::ClientProblem(Problem::ProfileFull)
        );
        ensure!(crate::group::valid_title(title), "invalid group title");
        let (log, manage, paid) =
            self.create_log(gateway, im_wire::LogKind::Chat)?;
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
            let mut chat = Chat::new(own.clone(), Stage::Ready, gateway)?;
            chat.kind = GroupKind::Group;
            chat.paid = paid;
            chat.group = Some(gid);
            chat.creator = Some(own);
            chat.log = Some(log.clone());
            chat.manage = Some(manage.clone());
            chat.group_state = Some(group_state);
            chat.name_members()?;
            let id = chat.id.clone();
            state.chats.push(chat);
            state.save(conn)?;
            super::appearance::save_new_chat_circle(conn, &state, &id)?;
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
        // A link always needs approval; a one-time code never does.
        ensure!(
            options.approval == (options.kind == InviteKind::Link),
            "invalid invitation options"
        );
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
        let group_id =
            Fixed(chat.group.as_deref().ok_or_else(invalid)?.try_into()?);
        let gateway = chat.gateway;
        let Reply::JoinBox { join_box, write } = self
            .mailboxes
            .get(&state, gateway)?
            .request(Operation::CreateJoinBox {
                enrollment: tokens::box_payment(
                    &state, gateway, chat.paid,
                )?,
                token: None,
                log: log.log.clone(),
                manage,
            })?
        else {
            return Err(anyhow!("unexpected service response"));
        };
        let invite = token()?;
        let secret = invite_secret(&invite);
        let expires_at = now()? + life.min(MAX_LINK_LIFE);
        let connection = &state.gateway(gateway)?.connection;
        let code = ContactCode {
            endpoint: connection.endpoint.clone(),
            pin: connection.pin.clone(),
            join_box: join_box.clone(),
            write,
            secret: Zeroizing::new(secret.0),
            expires_at,
            kind: GroupKind::Group,
            title: Some(title),
            admission: Some(GroupAdmission {
                group_id,
                kind: options.kind,
            }),
            right: None,
            note: None,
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
                remove_leaves: Vec::new(),
                state: Some(next),
                own_name: None,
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
                remove_leaves: Vec::new(),
                state: Some(next),
                own_name: None,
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
    /// Only an owner or an admin with `invite` approves.
    pub fn approve(&mut self, id: ChatId, number: usize) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, &id)?;
            let chat = &mut state.chats[index];
            need(chat, Rights::INVITE)?;
            ensure!(may_approve(chat), GroupProblem::NotAllowed);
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
                remove_leaves: Vec::new(),
                state: Some(next),
                own_name: None,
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
            let request = waiting[number - 1].clone();
            refuse(&mut state, index, &request, RefusalReason::Refused)?;
            state.save(conn)
        })
    }

    /// The group part of sync: append a waiting commit, read the log,
    /// and read the join boxes.
    pub(super) fn sync_group(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        // A device that left only reads; `depart` proposes. A lost
        // chat only reads until its return.
        if chat.departing || chat.lost {
            return self.read_log(id);
        }
        self.rotate(id)?;
        #[cfg(feature = "test-hooks")]
        if self.stop_after_group_rotation {
            let state = self.state()?;
            let chat = &state.chats[state.chat_index(id)?];
            if chat.pending_commit.as_ref().is_some_and(|pending| {
                pending.rotated && pending.seq.is_none()
            }) {
                return Err(anyhow!("stopped after the group rotation"));
            }
        }
        self.look_for_commit(id)?;
        // A commit refused with an old write token waits for the new one,
        // which comes in the log; the append below tries again.
        match self.append_commit(id) {
            Err(error) if !super::devices::unauthorized(&error) => {
                return Err(error);
            }
            _ => {}
        }
        self.read_log(id)?;
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        // A device that left or lost the chat commits nothing.
        if !chat.ready() || chat.departing || chat.lost {
            return Ok(());
        }
        let gateway = chat.gateway;
        let log = chat.log.as_ref().map(|log| log.log.clone());
        let writes = |client: &Self| {
            log.as_ref()
                .map_or(0, |log| client.mailboxes.writes(gateway, log))
        };
        let before = writes(self);
        self.commit_leaving(id)?;
        self.bring_back_due(id, now()?)?;
        self.remove_refused(id)?;
        self.read_boxes(id)?;
        self.append_commit(id)?;
        // The log gives the echo of a commit of this pass; with no write
        // since the read above, it has nothing new for this pass.
        if writes(self) != before {
            self.read_log(id)?;
        }
        self.close_boxes(id)
    }

    /// The reply of an earlier append can be lost: then the log has the
    /// commit. A refused device add or return is dropped, so this reads
    /// the log before such a commit goes out again.
    pub(super) fn look_for_commit(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let dropped = chat.pending_commit.as_ref().is_some_and(|one| {
            (one.device.is_some() || one.returned.is_some())
                && one.seq.is_none()
        });
        if dropped {
            self.read_log(id)?;
        }
        Ok(())
    }

    pub(super) fn append_commit(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        let Some(pending) = chat.pending_commit.clone() else {
            return Ok(());
        };
        if chat.replaced || pending.seq.is_some() {
            return Ok(());
        }
        let log = chat.log.clone().ok_or_else(invalid)?;
        let gateway = chat.gateway;
        #[cfg(feature = "test-hooks")]
        let hook = (pending.device.is_some()
            || pending.returned.is_some())
        .then(|| self.refuse_append.take())
        .flatten();
        #[cfg(not(feature = "test-hooks"))]
        let hook: Option<Code> = None;
        let sent = match hook {
            Some(code) => Err(ServiceError(code).into()),
            None => self.mailboxes.get(&state, gateway)?.request(
                Operation::Append {
                    log: log.log,
                    write: log.write,
                    record: pending.commit.clone(),
                    record_hash: None,
                },
            ),
        };
        // In a direct chat, an old write token after a rotation waits
        // for the new one, which comes in the log.
        let direct = chat.kind != crate::group::GroupKind::Group;
        let device = pending.device.is_some();
        let refused = (device || pending.returned.is_some())
            && sent.as_ref().is_err_and(|error| {
                error.downcast_ref::<ServiceError>().is_some_and(
                    |ServiceError(code)| match code {
                        Code::Unavailable | Code::Quota => false,
                        Code::Unauthorized => device && !direct,
                        _ => true,
                    },
                )
            });
        if let (true, Some(device)) = (refused, &pending.device) {
            return self.drop_refused_add(index, device);
        }
        if let (true, Some(root)) = (refused, &pending.returned) {
            return self.drop_refused_return(id, root);
        }
        let Reply::Appended { seq } = sent? else {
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
        })?;
        #[cfg(feature = "test-hooks")]
        if self.stop_after_rekey && pending.rekey.is_some() {
            return Err(anyhow!("stopped after the rekey append"));
        }
        Ok(())
    }

    /// Removes each person whose welcome found its answer slot answered:
    /// another device refused the request first, so the add merged, but
    /// the person never joins. With no right to remove, the leaf stays.
    fn remove_refused(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        // the removal changes the tokens, and nobody asked for it
        if chat.refused_joiners.is_empty()
            || super::comeback::unproved(&state, index)
            || chat.pending_commit.is_some()
            || chat.rotation.is_some()
        {
            return Ok(());
        }
        let group = chat.group_state.clone().ok_or_else(invalid)?;
        let gone: Vec<MemberId> = chat
            .refused_joiners
            .iter()
            .filter(|member| {
                group.roles.get(*member).is_some_and(|r| *r != Role::Owner)
            })
            .cloned()
            .collect();
        let clear = |client: &mut Self| {
            client.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                state.chats[index].refused_joiners.clear();
                state.save(conn)
            })
        };
        if gone.is_empty() || !own_rights(chat).has(Rights::REMOVE) {
            return clear(self);
        }
        let removed = self.change_by(id, false, |_, current| {
            let mut next = current.clone();
            for member in &gone {
                next.roles.remove(member);
            }
            Ok((next, gone.clone()))
        });
        match removed {
            Err(error)
                if error.downcast_ref::<GroupProblem>()
                    == Some(&GroupProblem::NotAllowed) =>
            {
                clear(self)
            }
            removed => removed,
        }
    }

    /// The service refused a device add for good. The commit goes,
    /// and the transfer ends, so other transfers can go on.
    fn drop_refused_add(
        &mut self,
        index: usize,
        device: &MemberId,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            let gid = chat.group.clone().ok_or_else(invalid)?;
            chat_crypto::clear_pending(conn, &gid)?;
            chat.pending_commit = None;
            if let Some(own) = state.own.as_mut() {
                for t in own.transfer.iter_mut() {
                    if t.gid == gid && t.device == *device {
                        t.step = Step::Done;
                        t.package = None;
                    }
                }
                // The maker keeps the root; the primary stays out.
                for a in own.adopts.iter_mut() {
                    if a.gid == gid && a.step == AdoptStep::Committing {
                        a.step = AdoptStep::Done;
                        a.package = None;
                    }
                }
            }
            state.save(conn)
        })
    }

    /// The service refused the commit of a return for good: the commit
    /// and its request go, so that the chat can take another commit.
    fn drop_refused_return(
        &mut self,
        id: &str,
        root: &MemberId,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            let chat = &mut state.chats[index];
            let gid = chat.group.clone().ok_or_else(invalid)?;
            chat_crypto::clear_pending(conn, &gid)?;
            chat.pending_commit = None;
            chat.returns.retain(|ask| ask.request.root != *root);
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
                let Reply::Joins { requests } = self
                    .mailboxes
                    .get(&state, chat.gateway)?
                    .request(Operation::FetchJoins {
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
                                reply: Target::Answer {
                                    join_box: record.join_box.clone(),
                                    number: entry.number,
                                },
                                member,
                                auto: auto_admits(record),
                                note: request
                                    .note
                                    .filter(|note| valid_note(note)),
                            });
                        }
                    }
                    chat.name_members()?;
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
            // A group with no room for each request takes one less,
            // until the commit fits; each request left out is refused
            // as full.
            while let Some(last) = chosen.last().cloned() {
                let chat = &mut state.chats[index];
                let (next, close) = with_adds(&current, &chosen);
                let adds = chosen
                    .iter()
                    .map(package)
                    .collect::<Result<Vec<_>>>()?;
                let replies =
                    chosen.iter().map(|r| r.reply.clone()).collect();
                let plan = Plan {
                    adds,
                    removes: Vec::new(),
                    remove_leaves: Vec::new(),
                    state: Some(next),
                    own_name: None,
                };
                match start_commit(conn, chat, plan, replies, close, false)
                {
                    Ok(()) => break,
                    Err(error)
                        if matches!(
                            error.downcast_ref::<GroupProblem>(),
                            Some(GroupProblem::Full)
                        ) =>
                    {
                        chosen.pop();
                        refuse(
                            &mut state,
                            index,
                            &last,
                            RefusalReason::Full,
                        )?;
                        state.chats[index].problem =
                            Some(Problem::GroupFull);
                    }
                    Err(error) => return Err(error),
                }
            }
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
        let ended: Vec<LogId> = group
            .invites
            .iter()
            .filter(|record| record.expires_at <= now)
            .map(|record| record.join_box.clone())
            .collect();
        let mut boxes: Vec<LogId> = ended
            .iter()
            .filter(|join_box| !chat.closed_boxes.contains(join_box))
            .cloned()
            .collect();
        boxes.extend(chat.closing.iter().cloned());
        // A failure only leaves a box that no manager reads. A box that
        // the server answered for is closed, or gone.
        let gateway = chat.gateway;
        let mut closed = Vec::new();
        for join_box in boxes {
            let Ok(mailbox) = self.mailboxes.get(&state, gateway) else {
                break;
            };
            let reply = mailbox.request(Operation::CloseJoinBox {
                log: log.log.clone(),
                manage: manage.clone(),
                join_box: join_box.clone(),
            });
            if reply.as_ref().is_ok()
                || reply.is_err_and(|error| error.is::<ServiceError>())
            {
                closed.push(join_box);
            }
        }
        // Only the boxes of listed invitations stay in the list.
        let mut kept: Vec<LogId> = chat
            .closed_boxes
            .iter()
            .chain(&closed)
            .filter(|join_box| ended.contains(join_box))
            .cloned()
            .collect();
        kept.dedup();
        if !chat.closing.is_empty() || kept != chat.closed_boxes {
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                state.chats[index].closing.clear();
                state.chats[index].closed_boxes = kept;
                state.save(conn)
            })?;
        }
        Ok(())
    }
}

/// Deletes a chat on this device: the keys, the log tokens, and the
/// waiting records go with it. A device that made the chat and did not
/// change its leaf key yet also erases the root key.
pub(super) fn delete_chat(
    conn: &Connection,
    state: &mut State,
    id: &str,
) -> Result<()> {
    let index = state.chat_index(id)?;
    let chat = state.chats.remove(index);
    state.outbox.retain(|item| item.chat != id);
    // A closed chat of a removal and the chat of a new join share the
    // group ID; the group stays for the open one.
    let shared = state.chats.iter().any(|c| c.group == chat.group);
    if let (Some(gid), false) = (&chat.group, shared) {
        chat_crypto::forget(conn, gid)?;
        super::own_data::forget_chat(state, gid);
        super::kept::forget(conn, state, gid)?;
        super::comeback::give_up(conn, state, gid)?;
        let making = chat.leaf.is_none()
            && state.own.as_ref().is_some_and(|own| {
                own.adopts.iter().any(|adopt| adopt.gid == *gid)
            });
        if making {
            crate::group::forget_signer(conn, &chat.own)?;
        }
    }
    Ok(())
}

/// Handles one record of a group log. A record that cannot be read is
/// skipped, so that it cannot stop the records after it.
pub(super) fn receive_group(
    conn: &Connection,
    state: &mut State,
    index: usize,
    record: &im_wire::Record,
) -> Result<()> {
    // Only a device that stays an own device can lose a chat; a removed
    // device and a departing chat merge the commit.
    let detect_loss = super::transfer::detects_loss(state, index);
    let chat = &mut state.chats[index];
    chat.cursor = chat.cursor.max(record.seq);
    let Some(gid) = chat.group.clone() else {
        return Ok(());
    };
    if chat.is_pending_commit(record) {
        return merge_own(conn, state, index, record);
    }
    if chat.own_records.contains(&record.seq) {
        super::asks::own_record(chat, record.seq, record.stored_at);
        return Ok(());
    }
    let Some(payload) = &record.payload else {
        return Ok(());
    };
    if super::bring_back::note_record(conn, chat, record)? {
        return Ok(());
    }
    let opened =
        chat_crypto::open_group(conn, &gid, payload.data(), detect_loss);
    let sender = opened.as_ref().map(|opened| match opened {
        Opened::Text(_, from, _) | Opened::Leaving(from) => Some(from),
        Opened::Commit(commit) => Some(&commit.committer),
    });
    if super::comeback::judge(conn, state, index, record, sender)? {
        return Ok(());
    }
    let chat = &mut state.chats[index];
    match opened {
        Ok(Opened::Text(body, from, _)) if is_newer(&body) => {
            chat.add_newer(from, record.seq, record.stored_at);
            Ok(())
        }
        Ok(Opened::Text(body, from, leaf)) => match decode(&body) {
            Ok(App::Text {
                version,
                message_id,
                text,
                timestamp,
                chain,
            }) => {
                let id = message_id.encode();
                // A text counts only from a member with `send`.
                let allowed =
                    chat.group_state.as_ref().is_some_and(|group| {
                        group.rights_of(&from).has(Rights::SEND)
                    });
                // After missed history, the own chain has a hole.
                let checks = !chat.chain_broken;
                if let (true, true, Some(claim)) =
                    (allowed, checks, &chain)
                {
                    super::chain::check_claim(chat, claim, record.seq);
                }
                // A text of another device of this person is an own text.
                let mine = from == chat.own;
                if allowed
                    && super::sync::valid_text(version, &text)
                    && !chat
                        .messages
                        .iter()
                        .any(|message| message.id == id)
                {
                    chat.messages.push(History {
                        id,
                        outgoing: mine,
                        text,
                        timestamp,
                        delivery: if mine {
                            super::Delivery::ServerAccepted
                        } else {
                            super::Delivery::PeerReceived
                        },
                        sender: (!mine).then_some(from),
                        seq: Some(record.seq),
                        record_token: None,
                        deleted: false,
                        event: None,
                    });
                }
                Ok(())
            }
            Ok(App::Delete { message_id, chain, seq, .. }) => {
                if let Some(seq) = seq {
                    super::chain::deleted(chat, seq);
                }
                let sends =
                    chat.group_state.as_ref().is_some_and(|group| {
                        group.rights_of(&from).has(Rights::SEND)
                    });
                let checks = !chat.chain_broken;
                if let (true, true, Some(claim)) = (sends, checks, &chain)
                {
                    super::chain::check_claim(chat, claim, record.seq);
                }
                let actor = if from == chat.own {
                    super::delete::Actor::Own
                } else {
                    super::delete::Actor::Member(&from)
                };
                super::delete::receive(chat, &message_id, actor);
                Ok(())
            }
            Ok(App::Access { to, sealed, .. })
                if to == *chat.own_leaf() =>
            {
                receive_access(conn, chat, &gid, &from, sealed.data())
            }
            Ok(App::Caps { version, caps }) => {
                let member = chat
                    .group_state
                    .as_ref()
                    .is_some_and(|group| group.roles.contains_key(&from));
                if member {
                    chat.note_caps(&from, caps_support(version, &caps));
                }
                Ok(())
            }
            Ok(
                app @ (App::AccessAsk { .. }
                | App::AccessOffer { .. }
                | App::AccessGrant { .. }
                | App::AccessRefuse { .. }
                | App::AccessCancel { .. }),
            ) => {
                let ended = super::asks::receive(
                    chat,
                    &from,
                    &leaf,
                    app,
                    record.stored_at,
                )?;
                if let Some(ended) = ended {
                    super::asks::drop_unsent(state, index, &ended);
                }
                Ok(())
            }
            Ok(App::Keys { version: 1, list }) if from != chat.own => {
                let member = chat
                    .group_state
                    .as_ref()
                    .is_some_and(|group| group.roles.contains_key(&from));
                let (chat_id, gateway) = (chat.id.clone(), chat.gateway);
                if let (true, Some(entry)) = (
                    member,
                    state.gateways.iter_mut().find(|g| g.id == gateway),
                ) {
                    super::keycheck::tell(entry, &chat_id, list);
                }
                Ok(())
            }
            _ => Ok(()),
        },
        Ok(Opened::Commit(info)) => {
            // MLS drops an own pending commit when another commit merges.
            let lost = chat.pending_commit.take();
            if lost.as_ref().is_some_and(|pending| pending.user) {
                chat.problem = Some(Problem::Changed);
            }
            super::bring_back::after_commit(
                conn,
                chat,
                info.returned.as_ref(),
            )?;
            merged(
                conn,
                state,
                index,
                None,
                (&info.leaving, &info.devices, info.returned.as_ref()),
                (record.seq, record.stored_at),
            )?;
            // The tokens changed before the lost commit, so the others
            // still need them.
            if let Some(lost) = lost.filter(|pending| pending.rotated) {
                queue_access(conn, state, index, None, &lost.exclude)?;
            }
            Ok(())
        }
        Ok(Opened::Leaving(_)) => {
            chat.leaving = true;
            Ok(())
        }
        Err(error) if error.is::<chat_crypto::SelfRemoved>() => {
            super::transfer::lost(state, index)
        }
        Err(error) if error.is::<chat_crypto::ReplacedByReturn>() => {
            super::transfer::replaced(conn, state, index)
        }
        Err(error) if error.is::<rusqlite::Error>() => Err(error),
        Err(_) => Ok(()),
    }
}

/// Merges the own pending commit, which is this record of the log. With
/// no pending commit in the state or in MLS it does nothing, so a second
/// copy of the commit in the log changes nothing.
fn merge_own(
    conn: &Connection,
    state: &mut State,
    index: usize,
    record: &im_wire::Record,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    if chat.pending_commit.is_none()
        || !chat_crypto::pending_commit(conn, &gid)?
    {
        return Ok(());
    }
    chat_crypto::merge_pending(conn, &gid)?;
    let pending = chat.pending_commit.take().ok_or_else(invalid)?;
    super::bring_back::after_commit(
        conn,
        chat,
        pending.returned.as_ref(),
    )?;
    let rekey = pending.rekey.clone();
    merged(
        conn,
        state,
        index,
        Some((pending, record.seq)),
        (&[], &[], None),
        (record.seq, record.stored_at),
    )?;
    if let Some(leaf) = rekey {
        super::adopt::rekeyed(conn, state, index, leaf)?;
    }
    Ok(())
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
    let signer = load_signer(conn, chat.own_leaf())?;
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
/// the welcome, the access records, and the box closes. Each change of
/// the group state gives a system line at the time of the commit.
fn merged(
    conn: &Connection,
    state: &mut State,
    index: usize,
    own: Option<(PendingCommit, u64)>,
    (leaving, devices, returned): (
        &[MemberId],
        &[DeviceChange],
        Option<&MemberId>,
    ),
    (seq, at): (u64, u64),
) -> Result<()> {
    let chat = &mut state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let group = chat_crypto::state(conn, &gid)?;
    chat.own_names = chat_crypto::own_names(conn, &gid)?;
    let old = chat.group_state.clone();
    // A member that leaves keeps the tokens it had, and nobody rotated
    // them. The owner changes them, so that a former manager cannot
    // rotate or open join boxes. A removal already rotated them.
    // An own commit knows the members it removed by their leave
    // proposals. A commit saved before that field falls back to the
    // rotation: a removal that took a token rotated it.
    let by_leave = |member: &MemberId| {
        leaving.contains(member)
            || own.as_ref().is_some_and(|(pending, _)| {
                match &pending.leaving {
                    Some(left) => left.contains(member),
                    None => !pending.rotated,
                }
            })
    };
    let departed_manager = old.as_ref().is_some_and(|old| {
        old.roles.keys().any(|member| {
            let left = !group.roles.contains_key(member);
            left && by_leave(member) && old.holds_manage(member)
        })
    });
    // A device of a person that stays went: it keeps the tokens of its
    // person, so the owner changes them too.
    let device_gone = devices.iter().any(|change| {
        !change.added && group.roles.contains_key(&change.root)
    });
    let owner = group.roles.get(&chat.own) == Some(&Role::Owner);
    // The lost devices of a returned person know the tokens. That person
    // can be the owner, so each holder of the manage token rotates; the
    // service takes the first one.
    let back = returned.is_some()
        || own.as_ref().is_some_and(|(p, _)| p.returned.is_some());
    let rotates = ((departed_manager || device_gone) && owner)
        || (back && group.holds_manage(&chat.own));
    if rotates {
        super::direct_tokens::start_by_itself(state, index)?;
    }
    let chat = &mut state.chats[index];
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
    // A new person cannot read the caps of earlier epochs, so each
    // member sends its caps again.
    if old.as_ref().is_some_and(|old| {
        group.roles.keys().any(|member| !old.roles.contains_key(member))
    }) {
        chat.caps_sent = false;
        chat.keys_sent = 0;
    }
    chat.caps.retain(|member, _| group.roles.contains_key(member));
    chat.refused_joiners.retain(|member| group.roles.contains_key(member));
    chat.returns.retain(|ask| group.roles.contains_key(&ask.request.root));
    chat.group_state = Some(group.clone());
    chat.name_members()?;
    let chat_id = chat.id.clone();
    if !group.roles.contains_key(&chat.own) {
        // This member was removed: the chat ends here.
        chat.stage = Stage::Closed;
        chat.problem = Some(Problem::Removed);
        chat.pending_commit = None;
        super::kept::note_unproved(state, index)?;
        state.outbox.retain(|item| item.chat != chat_id);
        return Ok(());
    }
    chat.refresh_devices(conn)?;
    if let Some(old) = &old {
        let events = group_events(old, &group, by_leave);
        let first = events.len();
        chat.add_events(events, (seq, at), 0);
        match returned {
            Some(root) => chat.note_return(root, (seq, at)),
            None => chat.note_devices(devices, (seq, at), first),
        }
    }
    let (write, manage) = tokens(&group, &chat.own);
    if !write {
        chat.writable = false;
        state.outbox.retain(|item| item.chat != chat_id);
    }
    if !manage {
        state.chats[index].manage = None;
    }
    let Some((pending, seq)) = own else {
        return Ok(());
    };
    // The add of an own device sends its welcome by the self group.
    super::transfer::added(conn, state, index, &pending, (seq, at))?;
    super::bring_back::merged_return(
        conn,
        state,
        index,
        &pending,
        (seq, at),
    )?;
    let mut outgoing = Vec::new();
    // A broken chain gives a zero point: the joiner then knows that it
    // cannot check the history either.
    let chain = if state.chats[index].chain_broken {
        Fixed([0; 32])
    } else {
        state.chats[index].chain.hash.clone()
    };
    // The replies of an add follow its packages, and `access` holds the
    // person of each package.
    let joiners = (pending.access.len() == pending.replies.len())
        .then_some(pending.access.as_slice());
    if let Some(welcome) = &pending.welcome {
        for (number, reply) in pending.replies.iter().enumerate() {
            // The joiner starts its chain at the own commit.
            let mut payload = WELCOME_MAGIC.to_vec();
            payload.extend_from_slice(&seq.to_be_bytes());
            payload.extend_from_slice(&chain.0);
            payload.extend_from_slice(welcome.data());
            if matches!(reply, Target::Answer { .. })
                && payload.len() > MAX_ANSWER
            {
                // A join box cannot take an answer this large: a group
                // this large cannot admit by a link.
                state.chats[index].problem = Some(Problem::GroupTooLarge);
                continue;
            }
            outgoing.push(Outgoing {
                chat: chat_id.clone(),
                payload: Blob::new(payload)?,
                purpose: Purpose::Welcome,
                to: Some(reply.clone()),
                record_hash: None,
                attempted: false,
                joiner: joiners.map(|members| members[number].clone()),
            });
        }
    }
    // A welcome whose tree goes apart waits for the upload. Its tree
    // reference is sealed with the join secret of its invitation, which
    // the server does not know.
    let secret = |item: &Outgoing| {
        let Some(Target::Answer { join_box, .. }) = &item.to else {
            return None;
        };
        old.as_ref()?
            .invites
            .iter()
            .find(|record| record.join_box == *join_box)
            .map(|record| invite_secret(&record.id))
    };
    let (mut outgoing, dropped) = super::tree_object::hold_chat_welcomes(
        conn,
        &chat_id,
        state.chats[index].gateway,
        pending.commit.data(),
        outgoing,
        secret,
    )?;
    if dropped > 0 {
        state.chats[index].problem = Some(Problem::GroupTooLarge);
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
    let members = if pending.rotated {
        None
    } else {
        Some(pending.access.as_slice())
    };
    queue_access(conn, state, index, members, &[])
}

/// Drops a request and tells the joiner why. The joiner reads the
/// refusal in its answer slot. If the slot has an answer already, the
/// server refuses it, and the flush drops it.
fn refuse(
    state: &mut State,
    index: usize,
    request: &StoredRequest,
    reason: RefusalReason,
) -> Result<()> {
    let chat = &mut state.chats[index];
    let id = chat.id.clone();
    chat.requests.retain(|r| r.member != request.member);
    if matches!(request.reply, Target::Answer { .. })
        && state.outbox.len() < MAX_OUTBOX
    {
        let secret = invite_secret(&request.invite);
        let sealed =
            seal_refusal(&secret.0, request.package.data(), reason)?;
        state.outbox.push(Outgoing {
            chat: id,
            payload: Blob::new(sealed)?,
            purpose: Purpose::Refusal,
            to: Some(request.reply.clone()),
            record_hash: None,
            attempted: false,
            joiner: None,
        });
    }
    Ok(())
}

/// Which tokens the rights of a member need: write, manage.
pub(super) fn tokens(
    group: &GroupState,
    member: &MemberId,
) -> (bool, bool) {
    let manage = group.holds_manage(member);
    (manage || group.rights_of(member).has(Rights::SEND), manage)
}

/// Queues an access record for each leaf of each named member, or of
/// each member that needs a token. The own leaf needs none.
fn queue_access(
    conn: &Connection,
    state: &mut State,
    index: usize,
    members: Option<&[MemberId]>,
    exclude: &[MemberId],
) -> Result<()> {
    let chat = &state.chats[index];
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let group = chat.group_state.clone().ok_or_else(invalid)?;
    let all: Vec<MemberId> = group.roles.keys().cloned().collect();
    let own_leaf = chat.own_leaf().clone();
    let chat_id = chat.id.clone();
    let removed =
        super::devices::removed_leaves(conn, state.own.as_ref(), chat)?;
    // One tree walk checks all device links.
    let mut leaves: BTreeMap<MemberId, Vec<MemberId>> = BTreeMap::new();
    for (leaf, root) in chat_crypto::leaf_map(conn, &gid)? {
        leaves.entry(root).or_default().push(leaf);
    }
    for member in members.unwrap_or(&all) {
        if exclude.contains(member) {
            continue;
        }
        for leaf in leaves.get(member).into_iter().flatten() {
            if *leaf == own_leaf
                || removed.contains(leaf)
                || state.outbox.len() >= MAX_OUTBOX
            {
                continue;
            }
            // The record is sealed when it is sent, so it carries the
            // tokens of that moment, not of this one.
            state.outbox.push(Outgoing {
                chat: chat_id.clone(),
                payload: Blob::new(vec![0])?,
                purpose: Purpose::Access { to: leaf.clone() },
                to: None,
                record_hash: None,
                attempted: false,
                joiner: None,
            });
        }
    }
    Ok(())
}

/// Seals an access record for one leaf with the current tokens, or
/// gives `None` when the leaf is gone or its person needs no token now.
pub(super) fn seal_access(
    conn: &Connection,
    own: Option<&OwnDevices>,
    chat: &Chat,
    leaf: &MemberId,
) -> Result<Option<Blob>> {
    if chat.kind != crate::group::GroupKind::Group {
        return super::direct_tokens::seal(conn, own, chat, leaf);
    }
    // A removed own device can stay in the tree until the removal
    // merges: it gets no tokens.
    if super::devices::removed_leaves(conn, own, chat)?.contains(leaf) {
        return Ok(None);
    }
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let group = chat.group_state.clone().ok_or_else(invalid)?;
    let log = chat.log.clone().ok_or_else(invalid)?;
    let leaves = chat_crypto::leaf_map(conn, &gid)?;
    let Some(member) = leaves.get(leaf).cloned() else {
        return Ok(None);
    };
    if !group.roles.contains_key(&member) {
        return Ok(None);
    }
    let (write, manage) = tokens(&group, &member);
    if !write && !manage {
        return Ok(None);
    }
    let access = Access {
        read: group.read.clone(),
        write: write.then(|| log.write.clone()),
        manage: manage.then(|| chat.manage.clone()).flatten(),
    };
    let plaintext = Zeroizing::new(serde_json::to_vec(&access)?);
    let sealed =
        chat_crypto::seal_to_leaf(conn, &gid, &leaves, leaf, &plaintext)?;
    // MLS carries the record, so the receiver knows its sender.
    let payload = seal(
        conn,
        chat,
        &App::Access {
            version: 1,
            to: leaf.clone(),
            sealed: Blob::new(sealed)?,
        },
    )?;
    Ok(Some(payload))
}

/// Joins a group from a welcome record: of the reply log for a new
/// person, or of the self group for a new device of `own_root`. Gives
/// the person that made the welcome; none is no join.
pub(super) fn join_from_welcome(
    conn: &Connection,
    chat: &mut Chat,
    data: &[u8],
    expected: Option<&Token>,
    active: &[Vec<u8>],
    (own_leaf, own_root): (&MemberId, &MemberId),
) -> Result<Option<MemberId>> {
    let Some(super::tree_object::Split {
        seq,
        chain: hash,
        tree: tree_ref,
        welcome,
    }) = super::tree_object::split_welcome(
        data,
        &chat
            .pending_join
            .as_ref()
            .map_or(super::tree_object::SELF_SECRET, |pending| {
                pending.secret.0
            }),
    )
    else {
        return Ok(None);
    };
    let seq = u64::from_be_bytes(seq.try_into()?);
    let hash: im_wire::Hash = Fixed(hash.try_into()?);
    // A tree on the server is read first, in a step of its own.
    let tree = match &tree_ref {
        Some(tree) => match super::tree_object::read_tree(conn, tree)? {
            Some(bytes) => Some(bytes),
            None => return Ok(None),
        },
        None => None,
    };
    let Ok(joined) = chat_crypto::join_as(
        conn,
        welcome,
        tree.as_deref(),
        own_leaf,
        own_root,
        expected,
        active,
    ) else {
        return Ok(None);
    };
    let chat_crypto::JoinedGroup { gid, state: group, maker } = joined;
    if let Some(tree) = &tree_ref {
        super::tree_object::forget_tree(conn, tree)?;
    }
    chat.own_names = chat_crypto::own_names(conn, &gid)?;
    // The title of the invitation was shown only while the person
    // waited. From now on the group title shows, and a later /title too.
    chat.label = None;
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
    let known = hash != Fixed([0; 32]);
    super::chain::start(chat, super::chain::ChainPoint { seq, hash });
    chat.chain_broken = !known;
    chat.group_state = Some(group);
    chat.refresh_devices(conn)?;
    chat.name_members()?;
    chat.stage = Stage::Ready;
    // The key package, the secret, and the request are not needed now.
    chat.pending_join = None;
    Ok(Some(maker))
}

impl Client {
    /// Gives a member a role. Giving `owner` makes the old owner an
    /// admin.
    pub fn set_role(
        &mut self,
        id: ChatId,
        member: &MemberId,
        role: Role,
    ) -> Result<()> {
        self.change(&id, |chat, current| {
            ensure!(current.roles.contains_key(member), "member missing");
            let mut next = current.clone();
            next.roles.insert(member.clone(), role);
            if role == Role::Owner {
                next.roles.insert(chat.own.clone(), Role::Admin);
            }
            Ok((next, Vec::new()))
        })
    }

    pub fn set_admin_rights(
        &mut self,
        id: ChatId,
        rights: Rights,
    ) -> Result<()> {
        self.change(&id, |_, current| {
            let mut next = current.clone();
            next.admin_rights = rights;
            Ok((next, Vec::new()))
        })
    }

    pub fn set_members_invite(
        &mut self,
        id: ChatId,
        on: bool,
    ) -> Result<()> {
        self.change(&id, |_, current| {
            let mut next = current.clone();
            next.members_invite = on;
            Ok((next, Vec::new()))
        })
    }

    pub fn remove_member(
        &mut self,
        id: ChatId,
        member: &MemberId,
    ) -> Result<()> {
        self.change(&id, |_, current| {
            ensure!(current.roles.contains_key(member), "member missing");
            let mut next = current.clone();
            next.roles.remove(member);
            Ok((next, vec![member.clone()]))
        })
    }

    /// Leaves a group as a person: appends one remove proposal for each
    /// own leaf, which another member commits, tells the own devices,
    /// and deletes the group on this device. For a direct chat, see
    /// `leave_direct`.
    pub fn leave(&mut self, id: ChatId) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(&id)?;
        let chat = state.chats[index].clone();
        // Saved messages are no chat to leave; this keeps the notes.
        ensure!(!chat.saved, "saved messages stay");
        // A lost chat can send nothing in its old epoch: the own devices
        // that stay in it leave for the person.
        if chat.lost {
            owner_may_go(&chat)?;
            return self.delete_and_tell(&chat);
        }
        if chat.kind == GroupKind::Direct {
            return self.leave_direct(&chat);
        }
        owner_may_go(&chat)?;
        if let (Some(group), Some(gid), Some(log)) =
            (&chat.group_state, &chat.group, &chat.log)
        {
            let others = group.roles.keys().any(|m| *m != chat.own);
            // A reader has no write token; its entry stays until a
            // manager removes it.
            if others && chat.writable && chat.ready() {
                let proposals = self.vault.transaction(|conn| {
                    let signer = load_signer(conn, chat.own_leaf())?;
                    chat_crypto::leave_all(conn, gid, &signer)
                })?;
                for proposal in proposals {
                    let record = Blob::new(proposal)?;
                    self.mailboxes
                        .get(&state, chat.gateway)
                        .and_then(|mailbox| {
                            mailbox.request(Operation::Append {
                                log: log.log.clone(),
                                write: log.write.clone(),
                                record,
                                record_hash: None,
                            })
                        })
                        .map_err(mark_down)?;
                }
            }
        }
        self.delete_and_tell(&chat)
    }

    /// Deletes a chat on this device only, with no request at all: for
    /// a server that does not answer, so the delete does not wait for
    /// its timeouts. The other people see no "left" line, and a group
    /// keeps the own entry until a manager removes it. The `left` event
    /// for the own devices waits in the outbox for the next sync; there
    /// is no refund. The owner rule of `leave` holds.
    pub fn delete_here(&mut self, id: ChatId) -> Result<()> {
        if self.is_restored(&id)? {
            return self.remove_restored(&id);
        }
        let state = self.state()?;
        let index = state.chat_index(&id)?;
        let chat = state.chats[index].clone();
        ensure!(!chat.saved, "saved messages stay");
        owner_may_go(&chat)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(gid) = &chat.group {
                super::transfer::queue_left(&mut state, gid)?;
            }
            delete_chat(conn, &mut state, &chat.id)?;
            state.save(conn)
        })
    }

    /// Deletes a direct chat on this device. A ready chat first tells
    /// the peer, so that its chat closes with a line; a failed append
    /// keeps the chat, and the person can try again.
    fn leave_direct(&mut self, chat: &Chat) -> Result<()> {
        if let (true, Some(log)) = (chat.ready(), &chat.log) {
            let record = self.vault.transaction(|conn| {
                seal(conn, chat, &App::Left { version: 1 })
            })?;
            let state = self.state()?;
            self.mailboxes
                .get(&state, chat.gateway)
                .and_then(|mailbox| {
                    mailbox.request(Operation::Append {
                        log: log.log.clone(),
                        write: log.write.clone(),
                        record,
                        record_hash: None,
                    })
                })
                .map_err(mark_down)?;
        }
        self.delete_and_tell(chat)
    }

    /// Deletes the chat and queues the `left` event for the other own
    /// devices. A failed send of the event stays in the outbox. The
    /// local delete is saved first. Then a log that nobody else reads
    /// is deleted on the gateway, which gives its place back; the
    /// refund reads only `chat`, and its failure or delay does not
    /// touch the delete.
    fn delete_and_tell(&mut self, chat: &Chat) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(gid) = &chat.group {
                super::transfer::queue_left(&mut state, gid)?;
            }
            delete_chat(conn, &mut state, &chat.id)?;
            state.save(conn)
        })?;
        let _ = self.flush_self();
        // A lost chat knows its devices of before: its log may live on.
        if !chat.lost {
            let _ = self.refund(chat);
        }
        Ok(())
    }

    /// The part of sync for chats that an own device left: delete the
    /// chat when this leaf is gone, else propose the own leave in the
    /// epoch if no proposal waits. Proposals that were not appended
    /// are sent again with the same bytes, so that the reference of a
    /// lost reply stays the one in the MLS store.
    pub(super) fn depart(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let Ok(index) = state.chat_index(id) else { return Ok(()) };
        let chat = state.chats[index].clone();
        let (true, Some(gid), Some(log)) =
            (chat.departing, &chat.group, &chat.log)
        else {
            return Ok(());
        };
        // the client that comes back leaves in the real group
        if super::comeback::holds_leave(&state, index, now()?) {
            return Ok(());
        }
        // a lost chat has no own leaf that could leave
        let step = if matches!(chat.stage, Stage::Closed) || chat.lost {
            chat_crypto::Departure::Gone
        } else if chat.ready() && chat.writable {
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let index = state.chat_index(id)?;
                let chat = &mut state.chats[index];
                let epoch = chat_crypto::epoch(conn, gid)?;
                if let Some(out) = chat
                    .departure_out
                    .as_ref()
                    .filter(|out| out.epoch == epoch)
                {
                    let unsent = out.unsent.iter();
                    let unsent = unsent.map(|b| b.data().to_vec());
                    return Ok(chat_crypto::Departure::Propose(
                        unsent.collect(),
                    ));
                }
                let signer = load_signer(conn, chat.own_leaf())?;
                let step = chat_crypto::departure(conn, gid, &signer)?;
                chat.departure_out = match &step {
                    chat_crypto::Departure::Propose(unsent) => {
                        let unsent = unsent.iter().cloned().map(Blob::new);
                        let unsent = unsent.collect::<Result<_>>()?;
                        Some(DepartureOut { epoch, unsent })
                    }
                    _ => None,
                };
                state.save(conn)?;
                Ok(step)
            })?
        } else {
            chat_crypto::Departure::Waiting
        };
        match step {
            chat_crypto::Departure::Gone => {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    delete_chat(conn, &mut state, id)?;
                    state.save(conn)
                })
            }
            chat_crypto::Departure::Waiting => Ok(()),
            chat_crypto::Departure::Propose(proposals) => {
                for proposal in proposals {
                    self.append_departure(&state, id, log, proposal)?;
                }
                Ok(())
            }
        }
    }

    /// Appends one leave proposal of a departing chat. Only a confirmed
    /// append takes it out of the unsent proposals.
    fn append_departure(
        &mut self,
        state: &State,
        id: &str,
        log: &LogRef,
        proposal: Vec<u8>,
    ) -> Result<()> {
        let record = Blob::new(proposal)?;
        #[cfg(feature = "test-hooks")]
        let hook = self.fail_departure.take();
        #[cfg(not(feature = "test-hooks"))]
        let hook: Option<bool> = None;
        if hook == Some(false) {
            return Err(ServiceError(Code::Unavailable).into());
        }
        let gateway = state.chats[state.chat_index(id)?].gateway;
        let reply = self.mailboxes.get(state, gateway)?.request(
            Operation::Append {
                log: log.log.clone(),
                write: log.write.clone(),
                record: record.clone(),
                record_hash: None,
            },
        )?;
        if hook == Some(true) {
            return Err(ServiceError(Code::Unavailable).into());
        }
        let Reply::Appended { seq } = reply else {
            return Err(anyhow!("unexpected service response"));
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let Ok(index) = state.chat_index(id) else { return Ok(()) };
            let chat = &mut state.chats[index];
            if let Some(out) = chat.departure_out.as_mut() {
                out.unsent.retain(|unsent| unsent.data() != record.data());
            }
            chat.note_own_record(seq);
            state.save(conn)
        })
    }

    /// Changes the group state. When a member loses a token, the write
    /// and manage tokens change first, so the member cannot append the
    /// moment after, and a flood cannot block the commit.
    pub(super) fn change(
        &mut self,
        id: &str,
        build: impl FnOnce(
            &Chat,
            &GroupState,
        ) -> Result<(GroupState, Vec<MemberId>)>,
    ) -> Result<()> {
        self.change_by(id, true, build)
    }

    /// `change`; `user` tells that a person asked for it, so that a
    /// lost race shows a notice.
    fn change_by(
        &mut self,
        id: &str,
        user: bool,
        build: impl FnOnce(
            &Chat,
            &GroupState,
        ) -> Result<(GroupState, Vec<MemberId>)>,
    ) -> Result<()> {
        let rotated = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = group_chat(&state, id)?;
            let chat = &mut state.chats[index];
            ensure!(chat.pending_commit.is_none(), GroupProblem::Busy);
            ensure!(chat.rotation.is_none(), GroupProblem::Busy);
            let current = chat.group_state.clone().ok_or_else(invalid)?;
            let (next, removes) = build(chat, &current)?;
            check(&Change {
                old: &current,
                new: &next,
                committer: &chat.own,
                added: &[],
                removed: &removes,
                leaving: &[],
                renamed: false,
                devices: &[],
                // This check is for role changes only; the commit
                // checks the device counts.
                most_devices: 1,
                leaves: 0,
                returned: None,
            })
            .map_err(|_| GroupProblem::NotAllowed)?;
            let loses = current.roles.keys().any(|member| {
                let (write, manage) = tokens(&current, member);
                let (next_write, next_manage) =
                    if next.roles.contains_key(member) {
                        tokens(&next, member)
                    } else {
                        (false, false)
                    };
                (write && !next_write) || (manage && !next_manage)
            });
            let gains: Vec<MemberId> = next
                .roles
                .keys()
                .filter(|member| {
                    let before = tokens(&current, member);
                    let after = tokens(&next, member);
                    (after.0 && !before.0) || (after.1 && !before.1)
                })
                .cloned()
                .collect();
            // Members that lose a token in this change. A lost race must
            // not give them the new tokens.
            let exclude: Vec<MemberId> = current
                .roles
                .keys()
                .filter(|member| {
                    let (write, manage) = tokens(&current, member);
                    let after = if next.roles.contains_key(*member) {
                        tokens(&next, member)
                    } else {
                        (false, false)
                    };
                    (write && !after.0) || (manage && !after.1)
                })
                .cloned()
                .collect();
            if loses {
                let old_manage =
                    chat.manage.clone().ok_or(GroupProblem::NotAllowed)?;
                chat.rotation = Some(Rotation {
                    write: token()?,
                    manage: token()?,
                    old_manage,
                });
            }
            // The commit holds no token, so it is made now and saved with
            // the rotation; a stop between the steps loses nothing.
            let plan = Plan {
                adds: Vec::new(),
                removes,
                remove_leaves: Vec::new(),
                state: Some(next),
                own_name: None,
            };
            start_commit(conn, chat, plan, Vec::new(), Vec::new(), user)?;
            if let Some(pending) = chat.pending_commit.as_mut() {
                pending.rotated = loses;
                pending.access = gains;
                pending.exclude = exclude;
            }
            state.save(conn)?;
            Ok(loses)
        })?;
        if rotated {
            self.rotate(id)?;
        }
        Ok(())
    }

    /// Sets the saved new tokens on the service. A rotation with no
    /// commit also sends the new tokens to each member that needs them.
    /// When the service refuses both the old and the new manage token,
    /// another manager rotated first (both are `Unauthorized`): this
    /// change is dropped, and the tokens come in an access record. A
    /// direct chat sends `DirectAccess` records (`direct_tokens`).
    pub(super) fn rotate(&mut self, id: &str) -> Result<()> {
        let state = self.state()?;
        let index = state.chat_index(id)?;
        let chat = &state.chats[index];
        let (Some(rotation), Some(log)) =
            (chat.rotation.clone(), chat.log.clone())
        else {
            return Ok(());
        };
        if chat.replaced {
            return Ok(());
        }
        let group = chat.kind == crate::group::GroupKind::Group;
        let operation = |manage: &Token| Operation::RotateTokens {
            log: log.log.clone(),
            manage: manage.clone(),
            read_hash: hash(&log.read),
            write_hash: hash(&rotation.write),
            manage_hash: hash(&rotation.manage),
        };
        // A lost reply leaves the service with the new tokens, which the
        // second request proves.
        let gateway = chat.gateway;
        let mailbox = self.mailboxes.get(&state, gateway)?;
        let mut send = |manage: &Token| {
            #[cfg(feature = "test-hooks")]
            if let Some((code, count)) = self.refuse_rotate.as_mut() {
                if *count > 0 {
                    *count -= 1;
                    return Err(ServiceError(*code).into());
                }
            }
            mailbox.request(operation(manage))
        };
        let first = send(&rotation.old_manage);
        if let Err(first) = first {
            let second = send(&rotation.manage);
            if let Err(second) = second {
                // Only a refused token shows a lost race; a busy or full
                // service gets a retry.
                let refused = super::devices::unauthorized(&first)
                    && super::devices::unauthorized(&second);
                if !refused {
                    return Err(second);
                }
                let again = self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    let other = super::comeback::spare_manage(
                        &mut state,
                        index,
                        &rotation.old_manage,
                    );
                    let chat = &mut state.chats[index];
                    if let (Some(other), Some(rotation)) =
                        (other, chat.rotation.as_mut())
                    {
                        rotation.old_manage = other;
                        state.save(conn)?;
                        return Ok(true);
                    }
                    chat.rotation = None;
                    if let Some(lost) = chat
                        .pending_commit
                        .take_if(|pending| pending.rotated)
                    {
                        let gid =
                            chat.group.clone().ok_or_else(invalid)?;
                        chat_crypto::clear_pending(conn, &gid)?;
                        // Only a change that a person asked for shows
                        // a notice; a sweep starts again.
                        if lost.user {
                            chat.problem = Some(Problem::Changed);
                        }
                    }
                    state.save(conn)?;
                    Ok(false)
                })?;
                // the return has one spare token, so this ends
                return if again { self.rotate(id) } else { Ok(()) };
            }
        }
        #[cfg(feature = "test-hooks")]
        if self.stop_after_direct_rotation && !group {
            return Err(anyhow!("stopped after the direct rotation"));
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let chat = &mut state.chats[index];
            if let Some(log) = chat.log.as_mut() {
                log.write = rotation.write.clone();
            }
            chat.manage = Some(rotation.manage.clone());
            chat.rotation = None;
            if !group {
                super::direct_tokens::queue(conn, &mut state, index)?;
            } else if !chat
                .pending_commit
                .as_ref()
                .is_some_and(|p| p.rotated)
            {
                queue_access(conn, &mut state, index, None, &[])?;
            }
            state.save(conn)
        })
    }

    /// Commits the waiting leave proposals. Any member with the write
    /// token can do it, because leaving needs no right.
    fn commit_leaving(&mut self, id: &str) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            let chat = &mut state.chats[index];
            if !chat.leaving
                || chat.pending_commit.is_some()
                || !chat.writable
            {
                return Ok(());
            }
            chat.leaving = false;
            let gid = chat.group.clone().ok_or_else(invalid)?;
            let signer = load_signer(conn, chat.own_leaf())?;
            if let Some(committed) =
                chat_crypto::commit_proposals(conn, &gid, &signer)?
            {
                chat.pending_commit = Some(PendingCommit {
                    commit: Blob::new(committed.commit)?,
                    seq: None,
                    welcome: None,
                    replies: Vec::new(),
                    access: Vec::new(),
                    close: Vec::new(),
                    user: false,
                    rotated: false,
                    exclude: Vec::new(),
                    leaving: Some(committed.leaving),
                    device: None,
                    rekey: None,
                    returned: None,
                    title: None,
                });
            }
            state.save(conn)
        })
    }
}

/// The owner of a group with other members gives the role away first.
/// A replaced device is no owner: the new one is.
fn owner_may_go(chat: &Chat) -> Result<()> {
    if chat.replaced {
        return Ok(());
    }
    let Some(group) = &chat.group_state else { return Ok(()) };
    let others = group.roles.keys().any(|m| *m != chat.own);
    ensure!(
        !others || group.roles.get(&chat.own) != Some(&Role::Owner),
        GroupProblem::OwnerMustStay
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chat_crypto::{create_group, key_package},
        group::extension::member_extensions,
        vault::Vault,
    };

    /// A chat of root `own` on a device with another leaf key, and
    /// a record that the owner sealed to that leaf.
    fn device_chat() -> (Vault, tempfile::TempDir, Chat, Vec<u8>, Vec<u8>)
    {
        let home = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(
            &home.path().join("d"),
            b"synthetic group password",
        )
        .unwrap();
        let owner = MemberId(Fixed([9; 32]));
        let (own, leaf, gid, sealed) = vault
            .transaction(|conn| {
                let (_, _, own) = new_identity(conn)?;
                let (signer, credential, leaf) = new_identity(conn)?;
                let mut group = GroupState::group(
                    Fixed([4; 32]),
                    Fixed([5; 32]),
                    "team",
                    owner.clone(),
                )?;
                group.roles.insert(own.clone(), Role::Member);
                let gid = create_group(conn, &signer, credential, &group)?;
                let access = Access {
                    read: Fixed([5; 32]),
                    write: Some(Fixed([6; 32])),
                    manage: None,
                };
                let plaintext = serde_json::to_vec(&access)?;
                let sealed = chat_crypto::seal_to_member(
                    conn, &gid, &leaf, &plaintext,
                )?;
                Ok((own, leaf, gid, sealed))
            })
            .unwrap();
        let mut chat =
            Chat::new(own, super::super::state::Stage::Ready, 0).unwrap();
        chat.leaf = Some(leaf);
        chat.writable = false;
        chat.log = Some(LogRef {
            log: Fixed([4; 32]),
            read: Fixed([5; 32]),
            write: Fixed([1; 32]),
        });
        let mut group = GroupState::group(
            Fixed([4; 32]),
            Fixed([5; 32]),
            "team",
            owner,
        )
        .unwrap();
        group.roles.insert(chat.own.clone(), Role::Member);
        chat.group_state = Some(group);
        (vault, home, chat, gid, sealed)
    }

    #[test]
    fn a_device_opens_its_access_record() {
        let (mut vault, _home, mut chat, gid, sealed) = device_chat();
        let from = MemberId(Fixed([9; 32]));
        vault
            .transaction(|conn| {
                receive_access(conn, &mut chat, &gid, &from, &sealed)
            })
            .unwrap();
        assert!(chat.writable);
        assert_eq!(chat.log.unwrap().write, Fixed([6; 32]));
    }

    #[test]
    fn adding_a_linked_package_queues_access_to_its_leaf() {
        let home = tempfile::tempdir().unwrap();
        let mut vault = Vault::create(
            &home.path().join("d"),
            b"synthetic group password",
        )
        .unwrap();
        let (mut state, device_leaf) = vault
            .transaction(|conn| {
                let (signer, credential, own) = new_identity(conn)?;
                let (dev_signer, dev_credential, leaf) =
                    new_identity(conn)?;
                let group = GroupState::group(
                    Fixed([4; 32]),
                    Fixed([5; 32]),
                    "team",
                    own.clone(),
                )?;
                let gid = create_group(conn, &signer, credential, &group)?;
                let link = device::sign_link(&signer, &gid, &leaf)?;
                let package = key_package(
                    conn,
                    &dev_signer,
                    dev_credential,
                    member_extensions(None, Some(&link))?,
                )?;
                let mut chat = Chat::new(own, Stage::Ready, 0)?;
                chat.group = Some(gid.clone());
                chat.group_state = Some(group.clone());
                let plan = Plan {
                    adds: vec![package],
                    removes: Vec::new(),
                    remove_leaves: Vec::new(),
                    state: None,
                    own_name: None,
                };
                start_commit(
                    conn,
                    &mut chat,
                    plan,
                    Vec::new(),
                    Vec::new(),
                    false,
                )?;
                chat_crypto::merge_pending(conn, &gid)?;
                let state = State {
                    gateways: vec![{
                        let mut gateway =
                            crate::client::gateway::Gateway::new(
                                0,
                                super::super::ConnectionInfo {
                                    endpoint: String::new(),
                                    pin: Fixed([0; 32]),
                                },
                            );
                        gateway.enrollment = Some(Fixed([0; 32]));
                        gateway
                    }],
                    chats: vec![chat],
                    outbox: Vec::new(),
                    last_chat: None,
                    code_warning: true,
                    returning: Vec::new(),
                    replaced_at: None,
                    kept: Vec::new(),
                    own: None,
                };
                Ok((state, leaf))
            })
            .unwrap();
        let access =
            state.chats[0].pending_commit.as_ref().unwrap().access.clone();
        vault
            .transaction(|conn| {
                queue_access(conn, &mut state, 0, Some(&access), &[])
            })
            .unwrap();
        let sent: Vec<_> = state
            .outbox
            .iter()
            .map(|item| match &item.purpose {
                Purpose::Access { to } => Some(to.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(sent, vec![Some(device_leaf)]);
    }

    #[test]
    fn a_device_without_the_leaf_key_cannot_open_it() {
        let (mut vault, _home, mut chat, gid, sealed) = device_chat();
        chat.leaf = None;
        let from = MemberId(Fixed([9; 32]));
        vault
            .transaction(|conn| {
                receive_access(conn, &mut chat, &gid, &from, &sealed)
            })
            .unwrap();
        assert!(!chat.writable);
    }

    fn record(kind: InviteKind, approval: bool) -> InviteRecord {
        InviteRecord {
            id: Fixed([1; 32]),
            kind,
            uses_left: 5,
            expires_at: 10,
            approval,
            join_box: Fixed([2; 32]),
            creator: MemberId(Fixed([3; 32])),
        }
    }

    #[test]
    fn only_a_one_time_code_admits_with_no_approval() {
        assert!(auto_admits(&record(InviteKind::Once, false)));
        assert!(!auto_admits(&record(InviteKind::Link, true)));
        // A link record from before the rule has no approval flag.
        assert!(!auto_admits(&record(InviteKind::Link, false)));
    }
}
