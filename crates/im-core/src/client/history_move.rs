//! The move of the history of each chat to an own device (stage 3c).
//! The primary uploads the history in parts to a transfer log of the
//! server; the parts are sealed with a key that goes only in the self
//! group, so the server sees ciphertext only.

use super::gateway::GatewayId;
use super::state::{GroupEvent, History, State};
use super::transfer::{chat_of, Secret, SelfApp, EVENT_VERSION};
use super::Client;
use crate::group::{LogRef, MemberId};
use crate::mailbox::ServiceError;
use anyhow::{anyhow, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use im_wire::{Blob, Code, LogId, LogKind, Operation, Reply, Token};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The most bytes of the plain JSON of one part.
pub(super) const PART_BYTES: usize = 120 * 1024;
/// The start of the associated data of a part; the part number follows.
const PART_LABEL: &[u8] = b"tnom-history-v1";
const NONCE: usize = 24;

/// The most parts that one sync pass uploads, so that a pass stays
/// short; the rest goes at the next passes.
const PARTS_PER_PASS: usize = 32;

/// A transfer that the primary uploads to one own device. `chat` and
/// `entry` are the next entry to send, `part` the next part number.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HistoryOut {
    pub to: MemberId,
    pub log: LogId,
    pub read: Token,
    pub write: Token,
    pub manage: Token,
    pub key: Secret,
    pub chats: Vec<Blob>,
    pub chat: usize,
    pub entry: usize,
    pub part: u64,
    /// The `history` event to the device is in the self outbox.
    pub sent: bool,
}

/// Confirmed history work, independent of server connection health.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryPhase {
    Queued,
    /// A gate on unfinished chat transfers, not a network diagnosis.
    WaitingChats(usize),
    WaitingSource,
    Receiving {
        parts: u64,
    },
    Sending {
        parts: u64,
    },
    Failed,
    /// The last part verified during this open session.
    Complete,
}

/// History work for the screens; not a wire or stored format.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryView {
    pub from: String,
    pub failed: bool,
    pub gateway: GatewayId,
    pub phase: HistoryPhase,
    /// Known local chats that hold back this transfer.
    pub waiting_chats: Vec<super::ChatId>,
}

pub(super) fn view(
    state: &State,
    completed: bool,
    requested: bool,
) -> Option<HistoryView> {
    use HistoryPhase::*;
    let own = state.own.as_ref()?;
    let devices = own.devices.as_ref()?;
    let primary = devices.primary == own.leaf;
    let source = own.history_in.as_ref().map_or_else(
        || devices.primary.clone(),
        |incoming| incoming.from.clone(),
    );
    let phase = if let Some(incoming) = &own.history_in {
        if incoming.failed {
            Failed
        } else if !own.arrivals.is_empty() {
            WaitingChats(own.arrivals.len())
        } else {
            Receiving { parts: incoming.next.saturating_sub(1) }
        }
    } else if !primary {
        if !own.arrivals.is_empty() {
            WaitingChats(own.arrivals.len())
        } else if requested
            || own
                .outbox
                .iter()
                .any(|event| matches!(event, SelfApp::HistoryAsk { .. }))
            || state.chats.iter().any(|chat| {
                chat.messages
                    .first()
                    .is_some_and(|entry| is_moved_line(entry))
            })
        {
            WaitingSource
        } else if completed {
            Complete
        } else {
            return None;
        }
    } else if !own.history_out.is_empty() {
        Sending {
            parts: own
                .history_out
                .iter()
                .map(|out| out.part.saturating_sub(1))
                .sum(),
        }
    } else if !own.history_asks.is_empty() {
        Queued
    } else {
        let waiting = own
            .transfer
            .iter()
            .filter(|transfer| {
                transfer.step != super::state::Step::Done
                    && !own.history_done.contains(&transfer.device)
            })
            .count();
        if waiting == 0 {
            return None;
        }
        WaitingChats(waiting)
    };
    let from =
        devices.devices.iter().find(|d| d.leaf == source).map_or_else(
            || "your other device".to_owned(),
            |d| d.name.clone(),
        );
    let mut waiting_chats = Vec::new();
    if matches!(phase, WaitingChats(_)) {
        let gids: Vec<&[u8]> = if primary {
            own.transfer
                .iter()
                .filter(|t| {
                    t.step != super::state::Step::Done
                        && !own.history_done.contains(&t.device)
                })
                .map(|t| t.gid.as_slice())
                .collect()
        } else {
            own.arrivals.iter().map(|a| a.offer.gid.data()).collect()
        };
        for gid in gids {
            if let Some(index) = chat_for(state, gid) {
                let id = state.chats[index].id.clone();
                if !waiting_chats.contains(&id) {
                    waiting_chats.push(id);
                }
            }
        }
    }
    Some(HistoryView {
        from,
        failed: phase == Failed,
        gateway: own.gateway,
        phase,
        waiting_chats,
    })
}

/// The history that this device takes from the primary. `cursor` is the
/// last record read, `next` the next part number, and `inserted` the
/// count of entries put into each chat so far.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HistoryIn {
    pub from: MemberId,
    pub log: LogId,
    pub read: Token,
    pub manage: Token,
    pub key: Secret,
    pub chats: Vec<Blob>,
    pub cursor: u64,
    pub next: u64,
    pub inserted: Vec<(Blob, usize)>,
    /// The log is gone or a part did not open; the person can ask again.
    pub failed: bool,
}

/// The device takes a `history` event: a new transfer replaces an old
/// one.
pub(super) fn offered(
    state: &mut State,
    from: &MemberId,
    (log, read, manage): (LogId, Token, Token),
    key: Secret,
    chats: Vec<Blob>,
) {
    let Some(own) = state.own.as_mut() else { return };
    own.history_in = Some(HistoryIn {
        from: from.clone(),
        log,
        read,
        manage,
        key,
        chats,
        cursor: 0,
        next: 1,
        inserted: Vec::new(),
        failed: false,
    });
}

fn is_moved_line(entry: &History) -> bool {
    matches!(
        entry.event,
        Some(GroupEvent::MovedHere | GroupEvent::MoveFailed)
    )
}

// The group ID of the self group, which names saved messages in a move.
pub(super) fn self_gid(state: &State) -> Option<Blob> {
    let gid = state.own.as_ref()?.gid.clone()?;
    Blob::new(gid).ok()
}

// The chat of a group ID: saved messages for the self group, else the
// open one first, as a closed chat of a removal and the chat of a new
// join share it.
pub(super) fn chat_for(state: &State, gid: &[u8]) -> Option<usize> {
    if self_gid(state).is_some_and(|own| own.data() == gid) {
        return super::saved::saved_index(state);
    }
    let open = state.chats.iter().position(|chat| {
        chat.group.as_deref() == Some(gid)
            && !matches!(chat.stage, super::state::Stage::Closed)
    });
    open.or_else(|| chat_of(state, gid))
}

/// Puts the entries of a part before the own entries of its chat, in
/// their order, after the moved line; an entry that the chat has (the
/// same ID or log seq) is skipped. A part of a chat that is not here is
/// dropped.
pub(super) fn merge(
    state: &mut State,
    inserted: &mut Vec<(Blob, usize)>,
    part: &Part,
) {
    // Saved messages come with their first moved note.
    if self_gid(state).is_some_and(|own| own == part.gid)
        && super::saved::ensure_saved(state).is_err()
    {
        return;
    }
    let Some(index) = chat_for(state, part.gid.data()) else { return };
    let chat = &mut state.chats[index];
    let ids: std::collections::HashSet<String> =
        chat.messages.iter().map(|m| m.id.clone()).collect();
    let seqs: std::collections::HashSet<u64> =
        chat.messages.iter().filter_map(|m| m.seq).collect();
    let base = usize::from(
        chat.messages.first().is_some_and(|m| is_moved_line(m)),
    );
    let slot = match inserted.iter().position(|(gid, _)| *gid == part.gid)
    {
        Some(slot) => slot,
        None => {
            inserted.push((part.gid.clone(), 0));
            inserted.len() - 1
        }
    };
    // The cursor goes after each entry that is here already, so a new
    // transfer after a part of an old one keeps the order.
    let mut cursor = (base + inserted[slot].1).min(chat.messages.len());
    for entry in &part.entries {
        let known = ids.contains(&entry.id)
            || entry.seq.is_some_and(|seq| seqs.contains(&seq));
        if known {
            let same = |m: &super::history::Entry| {
                m.id == entry.id
                    || (entry.seq.is_some() && m.seq == entry.seq)
            };
            if let Some(at) = chat.messages[cursor..].iter().position(same)
            {
                cursor += at + 1;
            }
            continue;
        }
        chat.messages.insert(cursor, entry.clone());
        cursor += 1;
    }
    inserted[slot].1 = cursor.saturating_sub(base);
}

// Turns the moved line of each chat into `line`, or removes it (none).
fn set_moved_lines(state: &mut State, line: Option<GroupEvent>) {
    for chat in &mut state.chats {
        if !chat.messages.first().is_some_and(|m| is_moved_line(m)) {
            continue;
        }
        match &line {
            Some(event) => {
                chat.messages.entry_mut(0).event = Some(event.clone())
            }
            None => {
                chat.messages.remove(0);
            }
        }
    }
}

/// The text of an entry whose JSON does not fit a part; a peer can send
/// a text of control characters that the JSON makes six times longer.
pub(super) const TOO_LARGE: &str = "(a message too large to move)";

/// The entry as it moves: one that does not fit a part moves with the
/// text `TOO_LARGE`, so it cannot stop the move.
pub(super) fn fit(entry: &History) -> History {
    let size = serde_json::to_vec(entry).map_or(usize::MAX, |b| b.len());
    let mut entry = entry.clone();
    if size > PART_BYTES / 2 {
        entry.text = TOO_LARGE.to_owned();
    }
    entry
}

/// The chats whose history moves: each group ID once, and saved messages
/// under the group ID of the self group.
pub(super) fn chat_list(state: &State) -> Vec<Blob> {
    let mut chats: Vec<Blob> = Vec::new();
    let saved = super::saved::saved_index(state).is_some();
    if let Some(gid) = self_gid(state).filter(|_| saved) {
        chats.push(gid);
    }
    for gid in state.chats.iter().filter_map(|chat| chat.group.clone()) {
        let Ok(gid) = Blob::new(gid) else { continue };
        if !chats.contains(&gid) {
            chats.push(gid);
        }
    }
    chats
}

/// An entry that moves: not a local line of this device, not deleted.
pub(super) fn moves(entry: &History) -> bool {
    let local = entry.id == "moved" || entry.id.starts_with("local-");
    let line = matches!(
        entry.event,
        Some(
            GroupEvent::MovedHere
                | GroupEvent::MoveFailed
                | GroupEvent::Newer { .. }
        )
    );
    !local && !line && !entry.deleted
}

/// The primary takes an ask of an own device. An ask of the person
/// (`again`) replaces a transfer to that device that did not end, as its
/// log can be gone; an ask of the device alone waits for a running one.
pub(super) fn asked(state: &mut State, from: &MemberId, again: bool) {
    let Some(own) = state.own.as_mut() else { return };
    let running = own.history_out.iter().any(|out| out.to == *from);
    if running && !again {
        return;
    }
    own.history_out.retain(|out| out.to != *from);
    if !own.history_asks.contains(from) {
        own.history_asks.push(from.clone());
    }
}

/// The next part of a transfer: the entries of one chat from the place
/// of `out`, up to `PART_BYTES`, and the place after it.
fn next_part(state: &State, out: &HistoryOut) -> (Part, usize, usize) {
    let (mut chat, mut entry) = (out.chat, out.entry);
    while chat < out.chats.len() {
        let gid = out.chats[chat].clone();
        let Some(index) = chat_for(state, gid.data()) else {
            (chat, entry) = (chat + 1, 0);
            continue;
        };
        let messages = &state.chats[index].messages;
        let (mut entries, mut size) = (Vec::new(), 0);
        while entry < messages.len() {
            let one = &messages[entry];
            if moves(one) {
                let one = fit(one);
                let bytes =
                    serde_json::to_vec(&one).map_or(0, |b| b.len());
                if size + bytes + 1 > PART_BYTES && !entries.is_empty() {
                    break;
                }
                size += bytes + 1;
                entries.push(one);
            }
            entry += 1;
        }
        let (next_chat, next_entry) = if entry >= messages.len() {
            (chat + 1, 0)
        } else {
            (chat, entry)
        };
        if entries.is_empty() {
            (chat, entry) = (next_chat, next_entry);
            continue;
        }
        let last = next_chat >= out.chats.len();
        return (Part { gid, entries, last }, next_chat, next_entry);
    }
    let empty = Blob::new(Vec::new()).expect("an empty blob");
    let part = Part { gid: empty, entries: Vec::new(), last: true };
    (part, out.chats.len(), 0)
}

/// The record of one part: the part number in clear (the device skips a
/// part that comes twice), then the sealed part.
fn part_record(key: &[u8; 32], number: u64, part: &Part) -> Result<Blob> {
    let plain = Zeroizing::new(serde_json::to_vec(part)?);
    let sealed = seal_part(key, number, &plain)?;
    Blob::new([number.to_be_bytes().as_slice(), &sealed].concat())
}

/// The plain form of one part: entries of one chat, the oldest first.
#[derive(Serialize, Deserialize)]
pub(super) struct Part {
    pub gid: Blob,
    pub entries: Vec<History>,
    /// The last part of the whole transfer.
    #[serde(default)]
    pub last: bool,
}

fn aad(number: u64) -> Vec<u8> {
    let mut aad = PART_LABEL.to_vec();
    aad.extend_from_slice(&number.to_be_bytes());
    aad
}

/// Seals one part: a random nonce and the ciphertext, bound to the part
/// number, so a part cannot take the place of another.
pub(super) fn seal_part(
    key: &[u8; 32],
    number: u64,
    plain: &[u8],
) -> Result<Vec<u8>> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| anyhow!("invalid key"))?;
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let aad = aad(number);
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload { msg: plain, aad: &aad },
        )
        .map_err(|_| anyhow!("seal failed"))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

/// Opens one part of the number `number`.
pub(super) fn open_part(
    key: &[u8; 32],
    number: u64,
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < NONCE {
        return Err(anyhow!("invalid part"));
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| anyhow!("invalid key"))?;
    let (nonce, body) = sealed.split_at(NONCE);
    let aad = aad(number);
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload { msg: body, aad: &aad },
        )
        .map(Zeroizing::new)
        .map_err(|_| anyhow!("invalid part"))
}

impl Client {
    /// The primary makes a transfer for each ask and uploads the parts
    /// of each transfer, at most `PARTS_PER_PASS` in one pass. A pass
    /// with nothing to do writes no state.
    pub(super) fn upload_history(&mut self) -> Result<()> {
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(()) };
        if own.history_asks.is_empty()
            && own.history_out.is_empty()
            && due_devices(own).is_empty()
        {
            return Ok(());
        }
        let gateway = own.gateway;
        self.history_for_new_devices()?;
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(()) };
        for asker in own.history_asks.clone() {
            // With nothing to move, no log is made and no token spent.
            if !state
                .chats
                .iter()
                .any(|c| c.messages.iter().any(|e| moves(e)))
            {
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    let own = state.own.as_mut().ok_or_else(invalid)?;
                    own.history_asks.retain(|ask| *ask != asker);
                    state.save(conn)
                })?;
                continue;
            }
            let Some((log, manage)) = self.transfer_log(gateway)? else {
                break;
            };
            let key: [u8; 32] = crate::vault::random_bytes()?;
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let chats = chat_list(&state);
                let own = state.own.as_mut().ok_or_else(invalid)?;
                own.history_asks.retain(|ask| *ask != asker);
                own.history_out.push(HistoryOut {
                    to: asker.clone(),
                    log: log.log.clone(),
                    read: log.read.clone(),
                    write: log.write.clone(),
                    manage: manage.clone(),
                    key: Secret::new(Zeroizing::new(key.to_vec())),
                    chats,
                    chat: 0,
                    entry: 0,
                    part: 1,
                    sent: false,
                });
                #[cfg(feature = "test-hooks")]
                remember(&own.history_out[own.history_out.len() - 1]);
                state.save(conn)
            })?;
        }
        self.send_parts(gateway)
    }

    // The primary gives the history once to each other own device, when
    // each chat went to it (no transfer of a chat waits for it).
    fn history_for_new_devices(&mut self) -> Result<()> {
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(()) };
        if due_devices(own).is_empty() {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_ref().ok_or_else(invalid)?;
            let due = due_devices(own);
            for device in &due {
                asked(&mut state, device, false);
            }
            let own = state.own.as_mut().ok_or_else(invalid)?;
            own.history_done.extend(due);
            state.save(conn)
        })
    }

    /// The device takes the parts of its transfer, at most
    /// `PARTS_PER_PASS` in one pass, when each offered chat is here. A
    /// fetch is bounded by the frame, so a pass makes several.
    pub(super) fn download_history(&mut self) -> Result<()> {
        self.ask_once()?;
        let mut budget = parts_per_pass();
        while budget > 0 {
            match self.download_some(budget)? {
                0 => return Ok(()),
                taken => budget = budget.saturating_sub(taken),
            }
        }
        Ok(())
    }

    // One fetch of the parts after the cursor; the count of records read.
    fn download_some(&mut self, budget: usize) -> Result<usize> {
        let state = self.state()?;
        let Some(own) = &state.own else { return Ok(0) };
        let Some(incoming) = own.history_in.clone() else { return Ok(0) };
        if incoming.failed || !own.arrivals.is_empty() {
            return Ok(0);
        }
        let gateway = own.gateway;
        let reply = self.mailboxes.get(&state, gateway)?.request(
            Operation::Fetch {
                log: incoming.log.clone(),
                read: incoming.read.clone(),
                after: incoming.cursor,
                limit: u32::try_from(budget).unwrap_or(u32::MAX),
            },
        );
        let records = match reply {
            Ok(Reply::Records { records, .. }) => records,
            Ok(_) => return Err(anyhow!("unexpected service response")),
            Err(error) => {
                let code = error.downcast_ref::<ServiceError>();
                return match code.map(|ServiceError(code)| *code) {
                    Some(Code::Unauthorized | Code::Expired) => {
                        self.fail().map(|()| 0)
                    }
                    _ => Err(error),
                };
            }
        };
        if records.is_empty() {
            return Ok(0);
        }
        let count = records.len();
        let key = incoming.key.key()?;
        let done = self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_mut().ok_or_else(invalid)?;
            let Some(mut incoming) = own.history_in.take() else {
                return Ok(None);
            };
            let mut done = false;
            for record in &records {
                incoming.cursor = record.seq;
                let Some(data) = &record.payload else { continue };
                let Some(part) =
                    take_part(&key, &mut incoming, data.data())
                else {
                    break;
                };
                merge(&mut state, &mut incoming.inserted, &part);
                if part.last {
                    done = true;
                    break;
                }
            }
            if incoming.failed {
                set_moved_lines(&mut state, Some(GroupEvent::MoveFailed));
            }
            let finished = done
                .then(|| (incoming.log.clone(), incoming.manage.clone()));
            if done {
                set_moved_lines(&mut state, None);
            } else {
                let own = state.own.as_mut().ok_or_else(invalid)?;
                own.history_in = Some(incoming);
            }
            state.save(conn)?;
            Ok(finished)
        })?;
        if let Some((log, manage)) = done {
            self.history_received = true;
            self.history_request_pending = false;
            // The log goes with no wait; a failure leaves it to expire.
            let log = LogRef {
                log,
                read: im_wire::Fixed([0; 32]),
                write: im_wire::Fixed([0; 32]),
            };
            let _ = self.delete_log(gateway, &log, &manage);
            return Ok(0);
        }
        Ok(count)
    }

    // The log of the transfer is gone: each moved line says so.
    fn fail(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_mut().ok_or_else(invalid)?;
            if let Some(incoming) = own.history_in.as_mut() {
                incoming.failed = true;
            }
            set_moved_lines(&mut state, Some(GroupEvent::MoveFailed));
            state.save(conn)
        })
    }

    // The `history` events, then the parts of each transfer.
    fn send_parts(&mut self, gateway: GatewayId) -> Result<()> {
        let mut budget = parts_per_pass();
        let count =
            self.state()?.own.as_ref().map_or(0, |o| o.history_out.len());
        for at in 0..count {
            self.tell_device(at)?;
            while budget > 0 {
                let state = self.state()?;
                let own = state.own.as_ref().ok_or_else(invalid)?;
                let Some(out) = own.history_out.get(at).cloned() else {
                    return Ok(());
                };
                let (part, chat, entry) = next_part(&state, &out);
                let last = part.last;
                let key = out.key.key()?;
                let record = part_record(&key, out.part, &part)?;
                let reply = self.mailboxes.get(&state, gateway)?.request(
                    Operation::Append {
                        log: out.log.clone(),
                        write: out.write.clone(),
                        record,
                        record_hash: None,
                    },
                );
                match reply {
                    Ok(Reply::Appended { .. }) => {}
                    Ok(_) => {
                        return Err(anyhow!("unexpected service response"))
                    }
                    Err(error) => {
                        let code = error.downcast_ref::<ServiceError>();
                        match code.map(|ServiceError(code)| *code) {
                            // The log is full: the rest goes later.
                            Some(Code::Quota) => return Ok(()),
                            Some(Code::Unauthorized | Code::Expired) => {
                                self.end_transfer(&out.to)?;
                                return Ok(());
                            }
                            _ => return Err(error),
                        }
                    }
                }
                budget -= 1;
                self.vault.transaction(|conn| {
                    let mut state = State::load(conn)?;
                    let own = state.own.as_mut().ok_or_else(invalid)?;
                    if last {
                        own.history_out.retain(|o| o.to != out.to);
                    } else if let Some(o) =
                        own.history_out.iter_mut().find(|o| o.to == out.to)
                    {
                        (o.chat, o.entry, o.part) =
                            (chat, entry, o.part + 1);
                    }
                    state.save(conn)
                })?;
                if last {
                    break;
                }
            }
        }
        Ok(())
    }

    // Queues the `history` event of the transfer at `at`, once.
    fn tell_device(&mut self, at: usize) -> Result<()> {
        let state = self.state()?;
        let own = state.own.as_ref().ok_or_else(invalid)?;
        if own.history_out.get(at).is_none_or(|out| out.sent) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let counts: Vec<(Blob, u32)> = {
                let own = state.own.as_ref().ok_or_else(invalid)?;
                let out = &own.history_out[at];
                out.chats
                    .iter()
                    .map(|gid| {
                        let count =
                            chat_for(&state, gid.data()).map_or(0, |i| {
                                state.chats[i]
                                    .messages
                                    .iter()
                                    .filter(|e| moves(e))
                                    .count()
                            });
                        (
                            gid.clone(),
                            u32::try_from(count).unwrap_or(u32::MAX),
                        )
                    })
                    .collect()
            };
            let own = state.own.as_mut().ok_or_else(invalid)?;
            let out = &mut own.history_out[at];
            out.sent = true;
            let event = SelfApp::History {
                version: EVENT_VERSION,
                to: out.to.clone(),
                log: out.log.clone(),
                read: out.read.clone(),
                manage: out.manage.clone(),
                key: out.key.clone(),
                chats: counts,
            };
            own.outbox.push(event);
            state.save(conn)
        })
    }

    // The device cannot get the log any more: the transfer ends here.
    fn end_transfer(&mut self, to: &MemberId) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.history_out.retain(|out| out.to != *to);
            }
            state.save(conn)
        })
    }

    /// Asks the primary for the older history of each chat: "Get older
    /// messages". A failed transfer goes, and the lines say "earlier"
    /// again until the new one comes.
    pub fn ask_history(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let failed = state
                .own
                .as_ref()
                .and_then(|own| own.history_in.as_ref())
                .is_some_and(|incoming| incoming.failed);
            if failed {
                set_moved_lines(&mut state, Some(GroupEvent::MovedHere));
            }
            let own = state.own.as_mut().ok_or_else(invalid)?;
            if failed {
                own.history_in = None;
            }
            let event = SelfApp::HistoryAsk {
                version: EVENT_VERSION,
                again: true,
            };
            own.outbox.push(event);
            own.history_asked = true;
            state.save(conn)
        })?;
        self.history_received = false;
        self.history_request_pending = true;
        self.flush_self()
    }

    // A device with a moved chat and no history on the way asks the
    // primary once by itself: a device of before 3c can have missed the
    // `history` event that the primary sent before its update.
    fn ask_once(&mut self) -> Result<()> {
        let state = self.state()?;
        if !needs_ask(&state) {
            return Ok(());
        }
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if !needs_ask(&state) {
                return Ok(());
            }
            let own = state.own.as_mut().ok_or_else(invalid)?;
            let ask = SelfApp::HistoryAsk {
                version: EVENT_VERSION,
                again: false,
            };
            own.outbox.push(ask);
            own.history_asked = true;
            state.save(conn)
        })
    }

    /// A transfer log on a gateway, with its manage token; none when the
    /// server of the gateway does not name `transfer-v1`.
    pub(super) fn transfer_log(
        &mut self,
        gateway: GatewayId,
    ) -> Result<Option<(LogRef, Token)>> {
        if !self.has_transfer_logs(gateway)? {
            return Ok(None);
        }
        let (log, manage, _) =
            self.create_log(gateway, LogKind::Transfer)?;
        Ok(Some((log, manage)))
    }

    /// Whether the server of a gateway keeps large objects.
    pub(super) fn has_transfer_logs(
        &mut self,
        gateway: GatewayId,
    ) -> Result<bool> {
        let state = self.state()?;
        let features = self.mailboxes.features(&state, gateway)?;
        Ok(features.contains("transfer-v1"))
    }
}

// A device that is not the primary, with a moved chat, no history on
// the way, no chat that waits for it, and no ask of its own yet.
fn needs_ask(state: &State) -> bool {
    let Some(own) = &state.own else { return false };
    let primary =
        own.devices.as_ref().is_some_and(|d| d.primary == own.leaf);
    let moved = state.chats.iter().any(|chat| {
        chat.messages.first().is_some_and(|m| is_moved_line(m))
    });
    !primary
        && moved
        && own.history_in.is_none()
        && !own.history_asked
        && own.arrivals.is_empty()
}

// The other own devices that have no history yet and no chat on the way.
fn due_devices(own: &super::state::OwnDevices) -> Vec<MemberId> {
    let Some(devices) = &own.devices else { return Vec::new() };
    if devices.primary != own.leaf {
        return Vec::new();
    }
    devices
        .leaves()
        .into_iter()
        .filter(|leaf| *leaf != own.leaf)
        .filter(|leaf| !own.history_done.contains(leaf))
        .filter(|leaf| {
            !own.transfer.iter().any(|t| {
                t.device == *leaf && t.step != super::state::Step::Done
            })
        })
        .collect()
}

// Opens the next part of a record. A part that came before gives an
// empty part; a gap or a part that does not open sets `failed`.
fn take_part(
    key: &[u8; 32],
    incoming: &mut HistoryIn,
    data: &[u8],
) -> Option<Part> {
    let opened = open_record(key, incoming.next, data);
    match opened {
        Ok(Some(part)) => {
            incoming.next += 1;
            Some(part)
        }
        Ok(None) => Some(Part::skip()),
        Err(_) => {
            incoming.failed = true;
            None
        }
    }
}

// The part of a record when its number is `next`; none for a number
// that came before.
fn open_record(
    key: &[u8; 32],
    next: u64,
    data: &[u8],
) -> Result<Option<Part>> {
    if data.len() < 8 {
        return Err(invalid());
    }
    let (number, sealed) = data.split_at(8);
    let number = u64::from_be_bytes(number.try_into()?);
    if number < next {
        return Ok(None);
    }
    if number > next {
        return Err(invalid());
    }
    let plain = open_part(key, number, sealed)?;
    Ok(Some(serde_json::from_slice(&plain)?))
}

impl Part {
    // A part that came twice: no entry, not the last.
    fn skip() -> Self {
        let gid = Blob::new(Vec::new()).expect("an empty blob");
        Self { gid, entries: Vec::new(), last: false }
    }
}

fn invalid() -> anyhow::Error {
    anyhow!("invalid history transfer")
}

#[cfg(not(feature = "test-hooks"))]
fn parts_per_pass() -> usize {
    PARTS_PER_PASS
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static PARTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(PARTS_PER_PASS) };
    static LAST: std::cell::RefCell<Option<HistoryOut>> =
        const { std::cell::RefCell::new(None) };
}

/// A part read back in a test: the group ID, the texts, and `last`.
#[cfg(feature = "test-hooks")]
pub type SentPart = (Vec<u8>, Vec<String>, bool);

#[cfg(feature = "test-hooks")]
fn parts_per_pass() -> usize {
    PARTS.with(std::cell::Cell::get)
}

#[cfg(feature = "test-hooks")]
fn remember(out: &HistoryOut) {
    LAST.with(|last| *last.borrow_mut() = Some(out.clone()));
}

#[cfg(feature = "test-hooks")]
impl Client {
    /// Sets the most parts of one pass on this thread.
    pub fn set_parts_per_pass(count: usize) {
        PARTS.with(|parts| parts.set(count));
    }

    /// Forgets the `history` event, as an old build that dropped it.
    pub fn forget_history_in(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.history_in = None;
                own.history_asked = false;
            }
            state.save(conn)
        })
    }

    /// The transfer that this device takes: 0 or 1.
    pub fn history_ins(&self) -> Result<usize> {
        let state = self.state()?;
        let own = state.own.as_ref();
        Ok(usize::from(own.is_some_and(|own| own.history_in.is_some())))
    }

    /// Makes the primary forget which devices got the history, as a
    /// primary of before stage 3c.
    pub fn forget_history_done(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Some(own) = state.own.as_mut() {
                own.history_done.clear();
            }
            state.save(conn)
        })
    }

    /// The transfers that this device uploads.
    pub fn history_outs(&self) -> Result<usize> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| own.history_out.len()))
    }

    /// The parts of the last transfer of this thread, read back from the
    /// server and opened: the group ID, the texts, and `last`.
    pub fn sent_history_parts(&mut self) -> Result<Vec<SentPart>> {
        let out =
            LAST.with(|last| last.borrow().clone()).ok_or_else(invalid)?;
        let state = self.state()?;
        let gateway = state.own.as_ref().ok_or_else(invalid)?.gateway;
        let mut parts = Vec::new();
        let mut after = 0;
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let reply = self.mailboxes.get(&state, gateway)?.request(
                Operation::Fetch {
                    log: out.log.clone(),
                    read: out.read.clone(),
                    after,
                    limit: 100,
                },
            )?;
            let Reply::Records { records, .. } = reply else {
                return Err(invalid());
            };
            if records.is_empty() {
                return Ok(parts);
            }
            for record in records {
                after = record.seq;
                let data = record.payload.ok_or_else(invalid)?;
                let (number, sealed) = data.data().split_at(8);
                let number = u64::from_be_bytes(number.try_into()?);
                if !seen.insert(number) {
                    continue;
                }
                let key = out.key.key()?;
                let plain = open_part(&key, number, sealed)?;
                let part: Part = serde_json::from_slice(&plain)?;
                let texts = part.entries.iter().map(|e| e.text.clone());
                parts.push((
                    part.gid.data().to_vec(),
                    texts.collect(),
                    part.last,
                ));
            }
        }
    }

    /// Makes a transfer log on the first gateway.
    pub fn test_transfer_log(&mut self) -> Result<Option<LogRef>> {
        let gateway = self.state()?.self_group_gateway()?.id;
        Ok(self.transfer_log(gateway)?.map(|(log, _)| log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [5; 32];

    fn entry(text: &str) -> History {
        History {
            id: "m".into(),
            outgoing: false,
            text: text.into(),
            timestamp: 1,
            delivery: crate::client::Delivery::PeerReceived,
            sender: None,
            seq: Some(1),
            record_token: None,
            deleted: false,
            event: None,
        }
    }

    fn test_out(chats: Vec<Blob>) -> HistoryOut {
        let token = im_wire::Fixed([2; 32]);
        HistoryOut {
            to: crate::group::MemberId(im_wire::Fixed([9; 32])),
            log: im_wire::Fixed([1; 32]),
            read: token.clone(),
            write: token.clone(),
            manage: token,
            key: Secret::new(Zeroizing::new(vec![5; 32])),
            chats,
            chat: 0,
            entry: 0,
            part: 1,
            sent: true,
        }
    }

    #[test]
    fn an_entry_too_large_for_a_part_moves_as_a_stub() {
        let big = entry(&"\u{1}".repeat(im_wire::MAX_TEXT));
        let fitted = fit(&big);
        assert_eq!(fitted.text, TOO_LARGE);
        assert!(serde_json::to_vec(&fitted).unwrap().len() < PART_BYTES);
        let small = entry("hello");
        assert_eq!(fit(&small).text, "hello");
    }

    #[test]
    fn the_open_chat_of_a_shared_group_id_moves() {
        use crate::client::state::{Chat, Stage};
        let own = crate::group::MemberId(im_wire::Fixed([1; 32]));
        let mut closed = Chat::new(own.clone(), Stage::Closed, 0).unwrap();
        closed.group = Some(vec![3; 32]);
        closed.messages.push(entry("old"));
        let mut open = Chat::new(own, Stage::Ready, 0).unwrap();
        open.group = Some(vec![3; 32]);
        open.messages.push(entry("new"));
        let state = State {
            gateways: Vec::new(),
            chats: vec![closed, open],
            outbox: Vec::new(),
            last_chat: None,
            own: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
        };
        let gid = Blob::new(vec![3; 32]).unwrap();
        let chats = chat_list(&state);
        assert_eq!(chats, vec![gid.clone()]);
        let out = test_out(chats);
        let (part, _, _) = next_part(&state, &out);
        assert_eq!(part.entries[0].text, "new");
    }

    #[test]
    fn a_part_opens_with_its_key_and_number() {
        let sealed = seal_part(&KEY, 3, b"plain part").unwrap();
        let plain = open_part(&KEY, 3, &sealed).unwrap();
        assert_eq!(plain.as_slice(), b"plain part");
    }

    #[test]
    fn a_part_does_not_open_with_another_number_or_key() {
        let sealed = seal_part(&KEY, 3, b"plain part").unwrap();
        assert!(open_part(&KEY, 4, &sealed).is_err());
        assert!(open_part(&[6; 32], 3, &sealed).is_err());
        assert!(open_part(&KEY, 3, &sealed[..10]).is_err());
    }

    #[test]
    fn a_full_part_fits_a_record() {
        let plain = vec![b'x'; PART_BYTES];
        let sealed = seal_part(&KEY, 1, &plain).unwrap();
        assert!(sealed.len() <= im_wire::MAX_ENVELOPE);
    }
}
