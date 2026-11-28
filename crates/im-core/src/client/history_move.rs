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

/// An entry that moves: not a local line of this device, not deleted.
fn moves(entry: &History) -> bool {
    let local = entry.id == "moved" || entry.id.starts_with("local-");
    let line = matches!(
        entry.event,
        Some(GroupEvent::MovedHere | GroupEvent::Newer { .. })
    );
    !local && !line && !entry.deleted
}

/// The primary takes an ask of an own device; one transfer at a time
/// for each device.
pub(super) fn asked(state: &mut State, from: &MemberId) {
    let Some(own) = state.own.as_mut() else { return };
    let busy = own.history_asks.contains(from)
        || own.history_out.iter().any(|out| out.to == *from);
    if !busy {
        own.history_asks.push(from.clone());
    }
}

/// The next part of a transfer: the entries of one chat from the place
/// of `out`, up to `PART_BYTES`, and the place after it.
fn next_part(state: &State, out: &HistoryOut) -> (Part, usize, usize) {
    let (mut chat, mut entry) = (out.chat, out.entry);
    while chat < out.chats.len() {
        let gid = out.chats[chat].clone();
        let Some(index) = chat_of(state, gid.data()) else {
            (chat, entry) = (chat + 1, 0);
            continue;
        };
        let messages = &state.chats[index].messages;
        let (mut entries, mut size) = (Vec::new(), 0);
        while entry < messages.len() {
            let one = &messages[entry];
            if moves(one) {
                let bytes =
                    serde_json::to_vec(&**one).map_or(0, |b| b.len());
                if size + bytes + 1 > PART_BYTES && !entries.is_empty() {
                    break;
                }
                size += bytes + 1;
                entries.push((**one).clone());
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
    Ok(Blob::new([number.to_be_bytes().as_slice(), &sealed].concat())?)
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
        if own.history_asks.is_empty() && own.history_out.is_empty() {
            return Ok(());
        }
        let gateway = own.gateway;
        for asker in own.history_asks.clone() {
            let Some((log, manage)) = self.transfer_log(gateway)? else {
                break;
            };
            let key: [u8; 32] = crate::vault::random_bytes()?;
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                let chats = state
                    .chats
                    .iter()
                    .filter_map(|chat| chat.group.clone())
                    .filter_map(|gid| Blob::new(gid).ok())
                    .collect();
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
                            chat_of(&state, gid.data()).map_or(0, |i| {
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

    /// Asks the primary for the older history of each chat.
    pub fn ask_history(&mut self) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            let own = state.own.as_mut().ok_or_else(invalid)?;
            let event = SelfApp::HistoryAsk { version: EVENT_VERSION };
            own.outbox.push(event);
            state.save(conn)
        })?;
        self.flush_self()
    }

    /// A transfer log on a gateway, with its manage token; none when the
    /// server of the gateway does not name `transfer-v1`.
    pub(super) fn transfer_log(
        &mut self,
        gateway: GatewayId,
    ) -> Result<Option<(LogRef, Token)>> {
        let state = self.state()?;
        let features = self.mailboxes.features(&state, gateway)?;
        if !features.contains("transfer-v1") {
            return Ok(None);
        }
        let (log, manage, _) =
            self.create_log(gateway, LogKind::Transfer)?;
        Ok(Some((log, manage)))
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

    /// The transfers that this device uploads.
    pub fn history_outs(&self) -> Result<usize> {
        let state = self.state()?;
        Ok(state.own.as_ref().map_or(0, |own| own.history_out.len()))
    }

    /// The parts of the last transfer of this thread, read back from the
    /// server and opened: the group ID, the texts, and `last`.
    pub fn sent_history_parts(
        &mut self,
    ) -> Result<Vec<(Vec<u8>, Vec<String>, bool)>> {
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
        let gateway = self.state()?.home()?.id;
        Ok(self.transfer_log(gateway)?.map(|(log, _)| log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; 32] = [5; 32];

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
