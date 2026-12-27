//! A member brings a person back that lost all devices. The client keeps
//! the request (`return_record.rs`) from the log of the chat, waits a
//! random time, looks again, and commits the return as the one pending
//! commit of the chat. After the merge it answers with the welcome and
//! the tokens. The server takes the first commit of an epoch, so the
//! other members that waited drop the request.

use super::group::tokens;
use super::return_record::{
    answer_leaf, check_request, is_answer, is_request, read_request,
    seal_answer, Answer, Request, MAX_ANSWER_JSON,
};
use super::state::*;
use super::sync::{may_send, valid_package};
use super::transfer::{welcome_record, WelcomeAccess};
use super::{tree_object, Client, ReturnWait};
use crate::chat_crypto;
use crate::group::{load_signer, GroupKind, MemberId};
use crate::vault::random_bytes;
use anyhow::Result;
use im_wire::{Blob, Fixed, Record};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The longest wait before a member brings a person back, in seconds.
const RETURN_WAIT: u64 = 10;
/// A request goes after 14 days, as its record on the server does. The
/// person wrote a new one before that.
const RETURN_LIFE: u64 = 14 * 24 * 60 * 60;
/// More than the bytes that a welcome record adds to the welcome.
const WELCOME_HEAD: usize = 256;

/// A request that waits for this client.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReturnAsk {
    pub request: Request,
    /// This client commits at this time, if nobody did it before.
    pub due_at: u64,
    /// The time of the record on the server.
    pub asked_at: u64,
    /// The persons whose old client stops the return. It is set at
    /// `due_at`.
    #[serde(default)]
    pub late: Vec<MemberId>,
}

impl ReturnAsk {
    fn is_over(&self, now: u64) -> bool {
        self.asked_at + RETURN_LIFE <= now
    }

    /// A time behind the longest wait comes from a clock that was ahead
    /// and is right now.
    fn is_due(&self, now: u64) -> bool {
        self.due_at <= now || self.due_at > now + longest_wait()
    }
}

/// What a due request does now.
enum Step {
    Commit,
    /// These persons must update first.
    Late(Vec<MemberId>),
    /// The last old client updated: each member sees it at one time, so
    /// each waits a new random time.
    Again,
    /// The request brings nobody back.
    Drop,
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static WAIT: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
}

/// The most seconds that `next_try` adds.
fn longest_wait() -> u64 {
    #[cfg(feature = "test-hooks")]
    if let Some(wait) = WAIT.with(std::cell::Cell::get) {
        return wait.max(RETURN_WAIT);
    }
    RETURN_WAIT
}

/// The time of the next try: a random 0 to 10 s from now.
fn next_try(now: u64) -> Result<u64> {
    #[cfg(feature = "test-hooks")]
    if let Some(wait) = WAIT.with(std::cell::Cell::get) {
        return Ok(now + wait);
    }
    let random = u64::from_be_bytes(random_bytes()?);
    Ok(now + random % (RETURN_WAIT + 1))
}

/// Takes a record of a return out of the log of its chat: true when the
/// record is one. An answer is for the new leaf only. A valid request is
/// kept, at most one of each person: the one with the highest number.
pub(super) fn note_record(
    conn: &Connection,
    chat: &mut Chat,
    record: &Record,
) -> Result<bool> {
    let Some(payload) = record.payload.as_ref().map(Blob::data) else {
        return Ok(false);
    };
    if !is_request(payload) {
        return Ok(is_answer(payload));
    }
    let now = now()?;
    let asked_at = record.stored_at.min(now);
    if chat.lost || chat.departing || asked_at + RETURN_LIFE <= now {
        return Ok(true);
    }
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let Some(request) = read_request(gid, payload) else {
        return Ok(true);
    };
    let known = chat.returns.iter().any(|ask| {
        ask.request.root == request.root
            && ask.request.number >= request.number
    });
    if known || !can_return(conn, chat, &request)? {
        return Ok(true);
    }
    chat.returns.retain(|ask| ask.request.root != request.root);
    chat.returns.push(ReturnAsk {
        request,
        due_at: next_try(now)?,
        asked_at,
        late: Vec::new(),
    });
    Ok(true)
}

/// Whether the request is of another person of the chat, and its number
/// is higher than each number of the leaves of that person.
fn can_return(
    conn: &Connection,
    chat: &Chat,
    request: &Request,
) -> Result<bool> {
    let root = &request.root;
    let present = match &chat.group_state {
        Some(group) => group.roles.contains_key(root),
        None => chat.peer.as_ref() == Some(root),
    };
    if !present || *root == chat.own {
        return Ok(false);
    }
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let links = chat_crypto::leaf_links(conn, gid)?;
    let last = links
        .into_values()
        .filter(|link| link.root == *root)
        .map(|link| link.number)
        .max();
    Ok(last.is_some_and(|last| request.number > last))
}

/// After a merged commit of any member. A return ends each request of
/// its person that is not newer than the new leaf. Each request that is
/// due gets a new random wait, because all members see the commit at one
/// time.
pub(super) fn after_commit(
    conn: &Connection,
    chat: &mut Chat,
    returned: Option<&MemberId>,
) -> Result<()> {
    if chat.returns.is_empty() {
        return Ok(());
    }
    let now = now()?;
    for mut ask in std::mem::take(&mut chat.returns) {
        let same = returned == Some(&ask.request.root);
        if same && !can_return(conn, chat, &ask.request)? {
            continue;
        }
        // One that waits for an old client gets its wait after the update.
        if ask.late.is_empty() && (same || ask.is_due(now)) {
            ask.due_at = next_try(now)?;
        }
        chat.returns.push(ask);
    }
    Ok(())
}

/// Whether a request waits only for its time, so that the chat needs a
/// pass with no news. One that waits for an old client needs none: the
/// new caps are news. An own commit that waits needs none too: its record
/// or a new token comes in the log.
pub(super) fn waits_for_time(chat: &Chat, now: u64) -> bool {
    let waits = |ask: &ReturnAsk| ask.late.is_empty() && !ask.is_over(now);
    may_send(chat)
        && chat.pending_commit.is_none()
        && chat.returns.iter().any(waits)
}

/// The returns that an old client of another person stops.
pub(super) fn waits(chat: &Chat) -> Vec<ReturnWait> {
    if !may_send(chat) {
        return Vec::new();
    }
    let shown = |member: &MemberId| super::names::shown(chat, member);
    let wait = |ask: &ReturnAsk| {
        let late: BTreeSet<&MemberId> = ask.late.iter().collect();
        // the leaf of the lost device stays old for ever
        let root = &ask.request.root;
        let never = late.contains(root);
        let others = late
            .into_iter()
            .filter(|one| **one != chat.own && *one != root);
        ReturnWait {
            name: shown(root),
            late: others.map(shown).collect(),
            never,
        }
    };
    let all = chat.returns.iter().map(wait);
    all.filter(|one| one.never || !one.late.is_empty()).collect()
}

fn step(conn: &Connection, chat: &Chat, ask: &ReturnAsk) -> Result<Step> {
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let request = &ask.request;
    // The key package can be over now, and the person can be gone.
    if check_request(gid, request.package.data()).is_none()
        || !can_return(conn, chat, request)?
    {
        return Ok(Step::Drop);
    }
    // The clients of the lost person are gone, so their caps do not
    // count. Its old leaves are in the tree, and MLS counts them.
    let mut late: BTreeSet<MemberId> =
        unready_but(conn, chat, RETURN_V1, &request.root)?
            .into_iter()
            .collect();
    late.extend(chat_crypto::old_leaf_roots(conn, gid)?);
    Ok(if !late.is_empty() {
        Step::Late(late.into_iter().collect())
    } else if !ask.late.is_empty() {
        Step::Again
    } else {
        Step::Commit
    })
}

/// The caps for an answer: those of each other person that this client
/// knows, and the own ones. The lost person sends new ones.
fn told_caps(
    chat: &Chat,
    root: &MemberId,
) -> Vec<(MemberId, BTreeSet<String>)> {
    let own = own_caps().map(str::to_owned).collect();
    chat.caps
        .iter()
        .filter(|(member, _)| *member != root && **member != chat.own)
        .map(|(member, names)| (member.clone(), names.clone()))
        .chain([(chat.own.clone(), own)])
        .collect()
}

/// The bytes of a welcome with this many bytes in the JSON of an answer.
fn in_json(welcome: usize) -> usize {
    (welcome + WELCOME_HEAD).div_ceil(3) * 4
}

/// Makes the commit of a return as the pending commit of the chat. False
/// when this client cannot bring the person back: MLS refuses the
/// package, the answer does not fit a record, or the tree needs the
/// server and this client has no access (`uploads`).
fn commit_return(
    conn: &Connection,
    chat: &mut Chat,
    request: &Request,
    uploads: bool,
) -> Result<bool> {
    let gid = chat.group.clone().ok_or_else(invalid)?;
    let Ok(package) = valid_package(request.package.data()) else {
        return Ok(false);
    };
    let signer = load_signer(conn, chat.own_leaf())?;
    // The caps go with the welcome, so a large list sends the tree
    // apart. A direct chat has a small tree.
    let inline = if chat.kind == GroupKind::Group {
        let caps = serde_json::to_vec(&told_caps(chat, &request.root))?;
        let room = MAX_ANSWER_JSON.saturating_sub(caps.len()) / 4 * 3;
        tree_object::inline_limit().min(room.saturating_sub(WELCOME_HEAD))
    } else {
        usize::MAX
    };
    let made =
        chat_crypto::bring_back(conn, &gid, &signer, package, inline);
    let made = match made {
        Ok(made) => made,
        Err(error) if error.is::<rusqlite::Error>() => return Err(error),
        Err(_) => return Ok(false),
    };
    let welcome = made.welcome.ok_or_else(invalid)?;
    if in_json(welcome.len()) > MAX_ANSWER_JSON
        || (made.tree.is_some() && !uploads)
    {
        chat_crypto::clear_pending(conn, &gid)?;
        return Ok(false);
    }
    tree_object::keep_out(conn, &chat.id, &made.commit, made.tree)?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(made.commit)?,
        seq: None,
        welcome: Some(Blob::new(welcome)?),
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(made.leaving),
        device: None,
        rekey: None,
        returned: Some(request.root.clone()),
        title: None,
    });
    Ok(true)
}

/// After the own commit of a return merged at `seq`: the line in the
/// chat, and the answer in the outbox, or in the upload of the tree. It
/// is saved together with the merge, so a stop cannot lose it.
pub(super) fn merged_return(
    conn: &Connection,
    state: &mut State,
    index: usize,
    pending: &PendingCommit,
    (seq, at): (u64, u64),
) -> Result<()> {
    let (Some(root), Some(welcome)) =
        (&pending.returned, &pending.welcome)
    else {
        return Ok(());
    };
    let chat = &mut state.chats[index];
    chat.note_return(root, (seq, at));
    let welcome = Blob::new(welcome_record(chat, seq, welcome))?;
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let leaves = chat_crypto::leaf_map(conn, gid)?;
    let mut leaves = leaves.into_iter();
    let new = leaves.find(|(_, person)| person == root);
    let (leaf, _) = new.ok_or_else(invalid)?;
    let held = tree_object::hold_answer(
        conn,
        &chat.id,
        chat.gateway,
        pending.commit.data(),
        (&leaf, &welcome),
    )?;
    if held {
        return Ok(());
    }
    queue_answer(conn, state, index, &leaf, &welcome)
}

/// Queues the answer for a returned leaf with the tokens of now. When
/// this device cannot send, or the leaf is gone again, there is none.
pub(super) fn queue_answer(
    conn: &Connection,
    state: &mut State,
    index: usize,
    leaf: &MemberId,
    welcome: &Blob,
) -> Result<()> {
    let chat = &state.chats[index];
    if !may_send(chat) {
        return Ok(());
    }
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let leaves = chat_crypto::leaf_map(conn, gid)?;
    let Some(root) = leaves.get(leaf) else { return Ok(()) };
    let Some(access) = access_for(chat, root) else { return Ok(()) };
    let mut caps = told_caps(chat, root);
    let size = serde_json::to_vec(&caps)?.len();
    if size + in_json(welcome.data().len()) > MAX_ANSWER_JSON {
        caps.clear();
    }
    let answer = Answer { welcome: welcome.clone(), access, caps };
    let payload = seal_answer(conn, gid, leaf, &answer)?;
    // no look at `MAX_OUTBOX`: without its answer the person stays out
    state.outbox.push(Outgoing {
        chat: chat.id.clone(),
        payload,
        purpose: Purpose::Answer,
        to: None,
        record_hash: None,
        attempted: false,
        joiner: None,
    });
    Ok(())
}

/// Whether the leaf of this answer record is still in the chat.
pub(super) fn is_waited(
    conn: &Connection,
    chat: &Chat,
    answer: &Blob,
) -> Result<bool> {
    let gid = chat.group.as_ref().ok_or_else(invalid)?;
    let leaves = chat_crypto::leaf_map(conn, gid)?;
    Ok(answer_leaf(answer.data())
        .is_some_and(|leaf| leaves.contains_key(&leaf)))
}

/// The tokens that the role of a person permits. A person that lost its
/// write right after the request gets the zero token, as a joiner has.
fn access_for(chat: &Chat, root: &MemberId) -> Option<WelcomeAccess> {
    let log = chat.log.as_ref()?;
    let (write, manage) = match &chat.group_state {
        Some(group) => tokens(group, root),
        None => (true, chat.creator.as_ref() == Some(root)),
    };
    Some(WelcomeAccess {
        write: if write { log.write.clone() } else { Fixed([0; 32]) },
        manage: chat.manage.clone().filter(|_| manage),
    })
}

impl Client {
    /// Makes the commit of the first request of a chat whose time came,
    /// when no other commit waits. The caller read the log just before,
    /// and it appends the commit.
    pub(super) fn bring_back_due(
        &mut self,
        id: &str,
        now: u64,
    ) -> Result<()> {
        let state = self.state()?;
        let chat = &state.chats[state.chat_index(id)?];
        let ready = |chat: &Chat| {
            may_send(chat)
                && chat.pending_commit.is_none()
                && chat.rotation.is_none()
        };
        let due =
            ready(chat) && chat.returns.iter().any(|ask| ask.is_due(now));
        if !due && !chat.returns.iter().any(|ask| ask.is_over(now)) {
            return Ok(());
        }
        let gateway = chat.gateway;
        // Only the tree of a large group goes apart.
        let uploads = due
            && chat.kind == GroupKind::Group
            && state.access(gateway).is_ok()
            && self.has_transfer_logs(gateway)?;
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let index = state.chat_index(id)?;
            let chat = &mut state.chats[index];
            let before = chat.returns.clone();
            for mut ask in std::mem::take(&mut chat.returns) {
                if ask.is_over(now) {
                    continue;
                }
                if ask.is_due(now) && ready(chat) {
                    match step(conn, chat, &ask)? {
                        Step::Commit => {
                            let request = &ask.request;
                            if !commit_return(
                                conn, chat, request, uploads,
                            )? {
                                continue;
                            }
                        }
                        Step::Late(late) => ask.late = late,
                        Step::Again => {
                            ask.late.clear();
                            ask.due_at = next_try(now)?;
                        }
                        Step::Drop => continue,
                    }
                }
                chat.returns.push(ask);
            }
            if chat.returns != before || chat.pending_commit.is_some() {
                state.save(conn)?;
            }
            Ok(())
        })
    }
}

#[cfg(feature = "test-hooks")]
mod hooks;
#[cfg(feature = "test-hooks")]
pub use hooks::{FalseAnswer, LostLeaf};
#[cfg(test)]
mod tests;
