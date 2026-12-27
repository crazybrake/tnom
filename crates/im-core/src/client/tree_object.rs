//! The tree of a large group out of its welcome. A welcome with the
//! ratchet tree of a large group does not fit its record, so the
//! committer seals the tree with a new key and appends it in parts to a
//! transfer log of the server of the group. The welcome record (`IMW3`)
//! names the log, its read token, the key, and the hash of the parts,
//! sealed with the join secret, which the server does not know (in the
//! self group, which seals the record itself, with zero bytes); the
//! joiner reads the parts, checks the hash, and gives the tree to MLS,
//! which checks it against the tree hash of the signed group info. The
//! server sees ciphertext of a size only.
//!
//! The data lives in vault records, out of the client state:
//! `tree/out/CHAT` the tree of the pending commit, `tree/up/DIGEST` an
//! upload with the welcomes it holds back, `tree/part/DIGEST/N` its
//! sealed parts, `tree/in/HASH` a tree that a joiner read, and
//! `tree/held/HASH/GID` a welcome of an own device that waits for its
//! tree.

use super::gateway::GatewayId;
use super::state::{Outgoing, State};
use super::transfer::{SelfApp, WelcomeAccess};
use super::{Client, Problem};
use crate::group::{LogRef, MemberId};
use crate::mailbox::ServiceError;
use crate::vault::{
    record_delete_prefix, record_get, record_keys, record_put,
};
use anyhow::{anyhow, ensure, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use im_wire::{
    Blob, Fixed, Hash, LogId, Operation, Reply, Token, MAX_ENVELOPE,
    MAX_FETCH,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// The start of a welcome record whose tree is on the server.
pub(super) const WELCOME_TREE_MAGIC: &[u8; 4] = b"IMW3";
/// The start of a welcome record with the tree in it.
const WELCOME_MAGIC: &[u8; 4] = b"IMW2";
const PART_LABEL: &[u8] = b"tnom-tree-v1";
const NONCE: usize = 24;
const TAG: usize = 16;
/// The plain bytes of one part: a sealed part fits a record.
const PART_BYTES: usize = MAX_ENVELOPE - 1024 - NONCE - TAG;
/// The bytes of a tree reference.
const REF_BYTES: usize = 32 + 32 + 32 + 2 + 32;
/// The bytes of a sealed tree reference in a welcome record.
const SEALED_REF: usize = NONCE + REF_BYTES + TAG;
const REF_LABEL: &[u8] = b"tnom-tree-ref-v1\0";
/// The secret of a welcome in the self group, or in the answer to a
/// person that comes back: the whole record is sealed, so the reference
/// needs no other secret.
pub(super) const SELF_SECRET: [u8; 32] = [0; 32];

/// Where the tree of a welcome is, and how to open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TreeRef {
    pub log: LogId,
    pub read: Token,
    pub key: Token,
    pub parts: u16,
    pub hash: Hash,
}

impl TreeRef {
    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(REF_BYTES);
        bytes.extend_from_slice(&self.log.0);
        bytes.extend_from_slice(&self.read.0);
        bytes.extend_from_slice(&self.key.0);
        bytes.extend_from_slice(&self.parts.to_be_bytes());
        bytes.extend_from_slice(&self.hash.0);
        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != REF_BYTES {
            return None;
        }
        let fixed = |at: usize| -> Option<Fixed<32>> {
            Some(Fixed(bytes[at..at + 32].try_into().ok()?))
        };
        Some(Self {
            log: fixed(0)?,
            read: fixed(32)?,
            key: fixed(64)?,
            parts: u16::from_be_bytes(bytes[96..98].try_into().ok()?),
            hash: fixed(98)?,
        })
    }
}

/// The tree of a pending commit, with the digest of the commit, so that
/// it goes only with that commit.
#[derive(Serialize, Deserialize)]
struct TreeOut {
    commit: Hash,
    tree: Blob,
}

/// A welcome that waits for its tree on the server.
#[derive(Clone, Serialize, Deserialize)]
enum Held {
    /// A welcome to the answer slot of a joiner, with the join secret
    /// that seals its tree reference.
    Chat(Outgoing, Token),
    /// A welcome to an own device, by the self group.
    Own(SelfApp),
    /// The welcome record of a person that comes back, and the leaf it
    /// was made for: a later return can have another one. Its answer is
    /// sealed when the tree is on the server, with the tokens of then.
    Answer { leaf: MemberId, welcome: Blob },
}

/// An upload of the tree of one merged commit.
#[derive(Serialize, Deserialize)]
struct TreeUpload {
    chat: String,
    gateway: GatewayId,
    key: Token,
    hash: Hash,
    parts: u16,
    log: Option<LogRef>,
    sent: u16,
    held: Vec<Held>,
}

/// A welcome of an own device whose tree is not read yet.
#[derive(Serialize, Deserialize)]
struct HeldWelcome {
    gid: Blob,
    maker: Option<MemberId>,
    gateway: GatewayId,
    payload: Blob,
    access: Option<WelcomeAccess>,
    caps: Vec<(MemberId, BTreeSet<String>)>,
}

/// The tree is gone or broken: the join cannot go on.
#[derive(Debug)]
pub(super) struct TreeGone;

impl std::fmt::Display for TreeGone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the tree of the group is gone")
    }
}

impl std::error::Error for TreeGone {}

/// A refusal that a later try does not change: the log or its token is
/// gone. A full or busy server is tried again on a later pass.
fn gone(code: &im_wire::Code) -> bool {
    use im_wire::Code;
    matches!(
        code,
        Code::Unauthorized | Code::Invalid | Code::Expired | Code::Closed
    )
}

fn digest(bytes: &[u8]) -> Hash {
    Fixed(Sha256::digest(bytes).into())
}

fn aad(number: u16, count: u16) -> Vec<u8> {
    let mut aad = PART_LABEL.to_vec();
    aad.extend_from_slice(&number.to_be_bytes());
    aad.extend_from_slice(&count.to_be_bytes());
    aad
}

/// Seals a tree in parts that each fit a record. The hash covers the
/// sealed parts in order.
pub(super) fn tree_parts(
    tree: &[u8],
    key: &[u8; 32],
) -> Result<(Vec<Vec<u8>>, Hash)> {
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| anyhow!("invalid key"))?;
    let chunks: Vec<&[u8]> = tree.chunks(PART_BYTES).collect();
    let count = u16::try_from(chunks.len())?;
    let mut parts = Vec::with_capacity(chunks.len());
    let mut hash = Sha256::new();
    for (number, chunk) in chunks.into_iter().enumerate() {
        let number = u16::try_from(number)?;
        let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
        let aad = aad(number, count);
        let sealed = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload { msg: chunk, aad: &aad },
            )
            .map_err(|_| anyhow!("seal failed"))?;
        let part = [nonce.as_slice(), &sealed].concat();
        hash.update(&part);
        parts.push(part);
    }
    Ok((parts, Fixed(hash.finalize().into())))
}

/// Opens the sealed parts of a tree, in order, after a check of their
/// hash. A copy of a part that a retried append left is dropped.
pub(super) fn tree_of(
    parts: &[Vec<u8>],
    key: &[u8; 32],
    hash: &Hash,
) -> Result<Vec<u8>> {
    let mut unique: Vec<&Vec<u8>> = Vec::new();
    for part in parts {
        if unique.last() != Some(&part) {
            unique.push(part);
        }
    }
    let mut check = Sha256::new();
    for part in &unique {
        check.update(part);
    }
    ensure!(Fixed(check.finalize().into()) == *hash, TreeGone);
    let count = u16::try_from(unique.len()).map_err(|_| TreeGone)?;
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| anyhow!("invalid key"))?;
    let mut tree = Vec::new();
    for (number, part) in unique.into_iter().enumerate() {
        ensure!(part.len() > NONCE, TreeGone);
        let number = u16::try_from(number)?;
        let (nonce, body) = part.split_at(NONCE);
        let aad = aad(number, count);
        let plain = cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload { msg: body, aad: &aad },
            )
            .map_err(|_| TreeGone)?;
        tree.extend_from_slice(&plain);
    }
    Ok(tree)
}

fn ref_cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    let mut hash = Sha256::new();
    hash.update(REF_LABEL);
    hash.update(secret);
    XChaCha20Poly1305::new(&hash.finalize())
}

fn seal_ref(tree: &TreeRef, secret: &[u8; 32]) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let sealed = ref_cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), tree.to_bytes().as_slice())
        .map_err(|_| anyhow!("seal failed"))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

fn open_ref(bytes: &[u8], secret: &[u8; 32]) -> Option<TreeRef> {
    if bytes.len() != SEALED_REF {
        return None;
    }
    let (nonce, sealed) = bytes.split_at(NONCE);
    let plain = ref_cipher(secret)
        .decrypt(XNonce::from_slice(nonce), sealed)
        .ok()?;
    TreeRef::from_bytes(&plain)
}

/// The tree reference of an `IMW3` welcome record, opened with the join
/// secret.
pub(super) fn tree_ref(
    payload: &[u8],
    secret: &[u8; 32],
) -> Option<TreeRef> {
    let rest = payload.strip_prefix(WELCOME_TREE_MAGIC)?;
    open_ref(rest.get(40..40 + SEALED_REF)?, secret)
}

/// The parts of a welcome record of either form.
pub(super) struct Split<'a> {
    /// The log number of the add commit, 8 bytes.
    pub seq: &'a [u8],
    /// The chain hash at that number, 32 bytes.
    pub chain: &'a [u8],
    pub tree: Option<TreeRef>,
    pub welcome: &'a [u8],
}

pub(super) fn split_welcome<'a>(
    payload: &'a [u8],
    secret: &[u8; 32],
) -> Option<Split<'a>> {
    if let Some(rest) = payload.strip_prefix(WELCOME_MAGIC) {
        if rest.len() < 40 {
            return None;
        }
        let (seq, rest) = rest.split_at(8);
        let (chain, welcome) = rest.split_at(32);
        return Some(Split { seq, chain, tree: None, welcome });
    }
    let rest = payload.strip_prefix(WELCOME_TREE_MAGIC)?;
    if rest.len() < 40 + SEALED_REF {
        return None;
    }
    let (seq, rest) = rest.split_at(8);
    let (chain, rest) = rest.split_at(32);
    let (tree, welcome) = rest.split_at(SEALED_REF);
    let tree = Some(open_ref(tree, secret)?);
    Some(Split { seq, chain, tree, welcome })
}

/// The `IMW3` form of an `IMW2` welcome record.
fn with_tree(
    payload: &[u8],
    tree: &TreeRef,
    secret: &[u8; 32],
) -> Result<Vec<u8>> {
    let rest = payload.strip_prefix(WELCOME_MAGIC).ok_or_else(invalid)?;
    ensure!(rest.len() >= 40, invalid());
    let (head, welcome) = rest.split_at(40);
    let mut out = WELCOME_TREE_MAGIC.to_vec();
    out.extend_from_slice(head);
    out.extend_from_slice(&seal_ref(tree, secret)?);
    out.extend_from_slice(welcome);
    Ok(out)
}

fn invalid() -> anyhow::Error {
    anyhow!("invalid welcome record")
}

fn out_key(chat: &str) -> String {
    format!("tree/out/{chat}")
}

fn up_key(commit: &Hash) -> String {
    format!("tree/up/{}", hex::encode(commit.0))
}

fn part_key(commit: &Hash, number: u16) -> String {
    format!("tree/part/{}/{number:05}", hex::encode(commit.0))
}

fn in_key(hash: &Hash) -> String {
    format!("tree/in/{}", hex::encode(hash.0))
}

/// Keeps the tree of a new pending commit, or drops an old one.
pub(super) fn keep_out(
    conn: &Connection,
    chat: &str,
    commit: &[u8],
    tree: Option<Vec<u8>>,
) -> Result<()> {
    record_delete_prefix(conn, &out_key(chat))?;
    if let Some(tree) = tree {
        let out =
            TreeOut { commit: digest(commit), tree: Blob::new(tree)? };
        record_put(conn, &out_key(chat), &out)?;
    }
    Ok(())
}

/// After an own commit merged: the welcomes whose tree goes apart wait
/// in an upload; the rest go out. A commit with no tree changes nothing.
/// `secret` gives the join secret of a welcome; a welcome with none
/// cannot hide its tree from the server, so it is dropped, and the
/// count of dropped welcomes comes back.
pub(super) fn hold_chat_welcomes(
    conn: &Connection,
    chat: &str,
    gateway: GatewayId,
    commit: &[u8],
    outgoing: Vec<Outgoing>,
    secret: impl Fn(&Outgoing) -> Option<Token>,
) -> Result<(Vec<Outgoing>, usize)> {
    let welcomes = outgoing.iter().any(|item| {
        matches!(item.purpose, super::state::Purpose::Welcome)
    });
    if !welcomes {
        return Ok((outgoing, 0));
    }
    let Some(mut upload) = upload_for(conn, chat, gateway, commit)? else {
        return Ok((outgoing, 0));
    };
    let mut now = Vec::new();
    let mut dropped = 0;
    for item in outgoing {
        if !matches!(item.purpose, super::state::Purpose::Welcome) {
            now.push(item);
        } else if let Some(secret) = secret(&item) {
            upload.held.push(Held::Chat(item, secret));
        } else {
            dropped += 1;
        }
    }
    record_put(conn, &up_key(&digest(commit)), &upload)?;
    Ok((now, dropped))
}

/// The same for the welcome of an own device: none when it waits.
pub(super) fn hold_own_welcome(
    conn: &Connection,
    chat: &str,
    gateway: GatewayId,
    commit: &[u8],
    app: SelfApp,
) -> Result<Option<SelfApp>> {
    let Some(mut upload) = upload_for(conn, chat, gateway, commit)? else {
        return Ok(Some(app));
    };
    upload.held.push(Held::Own(app));
    record_put(conn, &up_key(&digest(commit)), &upload)?;
    Ok(None)
}

/// The same for the welcome record of a person that comes back; true
/// when it waits.
pub(super) fn hold_answer(
    conn: &Connection,
    chat: &str,
    gateway: GatewayId,
    commit: &[u8],
    (leaf, welcome): (&MemberId, &Blob),
) -> Result<bool> {
    let Some(mut upload) = upload_for(conn, chat, gateway, commit)? else {
        return Ok(false);
    };
    let (leaf, welcome) = (leaf.clone(), welcome.clone());
    upload.held.push(Held::Answer { leaf, welcome });
    record_put(conn, &up_key(&digest(commit)), &upload)?;
    Ok(true)
}

// The upload of this commit: an existing one, or a new one from the
// tree of the pending commit, sealed in parts now.
fn upload_for(
    conn: &Connection,
    chat: &str,
    gateway: GatewayId,
    commit: &[u8],
) -> Result<Option<TreeUpload>> {
    let commit = digest(commit);
    if let Some(upload) = record_get::<TreeUpload>(conn, &up_key(&commit))?
    {
        return Ok(Some(upload));
    }
    let Some(out) = record_get::<TreeOut>(conn, &out_key(chat))? else {
        return Ok(None);
    };
    if out.commit != commit {
        return Ok(None);
    }
    let key: [u8; 32] = crate::vault::random_bytes()?;
    let (parts, hash) = tree_parts(out.tree.data(), &key)?;
    for (number, part) in parts.iter().enumerate() {
        let number = u16::try_from(number)?;
        record_put(
            conn,
            &part_key(&commit, number),
            &Blob::new(part.clone())?,
        )?;
    }
    record_delete_prefix(conn, &out_key(chat))?;
    Ok(Some(TreeUpload {
        chat: chat.to_owned(),
        gateway,
        key: Fixed(key),
        hash,
        parts: u16::try_from(parts.len())?,
        log: None,
        sent: 0,
        held: Vec::new(),
    }))
}

/// A welcome of an own device with a tree on the server that this
/// device did not read yet waits; true when it waits.
pub(super) fn hold_arrival(
    conn: &Connection,
    (gid, maker): (&[u8], Option<&MemberId>),
    gateway: GatewayId,
    payload: &[u8],
    (access, caps): (
        Option<WelcomeAccess>,
        &[(MemberId, BTreeSet<String>)],
    ),
) -> Result<bool> {
    let Some(tree) = tree_ref(payload, &SELF_SECRET) else {
        return Ok(false);
    };
    if record_get::<Blob>(conn, &in_key(&tree.hash))?.is_some() {
        return Ok(false);
    }
    let held = HeldWelcome {
        gid: Blob::new(gid.to_vec())?,
        maker: maker.cloned(),
        gateway,
        payload: Blob::new(payload.to_vec())?,
        access,
        caps: caps.to_vec(),
    };
    let key = format!(
        "tree/held/{}/{}",
        hex::encode(tree.hash.0),
        hex::encode(gid)
    );
    record_put(conn, &key, &held)?;
    Ok(true)
}

/// The tree that this device read for a welcome; it goes after a join.
pub(super) fn read_tree(
    conn: &Connection,
    tree: &TreeRef,
) -> Result<Option<Vec<u8>>> {
    Ok(record_get::<Blob>(conn, &in_key(&tree.hash))?
        .map(|blob| blob.data().to_vec()))
}

pub(super) fn forget_tree(
    conn: &Connection,
    tree: &TreeRef,
) -> Result<()> {
    record_delete_prefix(conn, &in_key(&tree.hash))
}

#[cfg(feature = "test-hooks")]
thread_local! {
    static INLINE: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) };
}

/// The largest welcome with its tree in a group of this thread.
#[cfg(feature = "test-hooks")]
pub(super) fn set_inline(limit: Option<usize>) {
    INLINE.with(|cell| cell.set(limit));
}

/// The largest welcome that keeps its tree: a welcome to an answer slot
/// fits `MAX_ANSWER`, and in the self group its base64 fits a record.
pub(super) fn inline_limit() -> usize {
    #[cfg(feature = "test-hooks")]
    if let Some(limit) = INLINE.with(std::cell::Cell::get) {
        return limit;
    }
    im_wire::MAX_ANSWER - 4096
}

impl Client {
    /// Uploads the parts of each tree, then lets its welcomes go.
    pub(super) fn upload_trees(&mut self) -> Result<()> {
        let keys = self
            .vault
            .transaction(|conn| record_keys(conn, "tree/up/"))?;
        let mut first = None;
        for key in keys {
            if let Err(error) = self.upload_tree(&key) {
                first.get_or_insert(error);
            }
        }
        first.map_or(Ok(()), Err)
    }

    fn upload_tree(&mut self, key: &str) -> Result<()> {
        let Some(mut upload) = self
            .vault
            .transaction(|conn| record_get::<TreeUpload>(conn, key))?
        else {
            return Ok(());
        };
        let commit: Hash = Fixed(
            hex::decode(key.trim_start_matches("tree/up/"))?
                .try_into()
                .map_err(|_| anyhow!("invalid upload"))?,
        );
        let log = match upload.log.clone() {
            Some(log) => log,
            None => {
                let Some((log, _)) = self.transfer_log(upload.gateway)?
                else {
                    // A server with no large objects: the welcomes cannot
                    // go, and the group shows why.
                    return self.drop_upload(key, &commit, &upload);
                };
                upload.log = Some(log.clone());
                self.vault
                    .transaction(|conn| record_put(conn, key, &upload))?;
                log
            }
        };
        while upload.sent < upload.parts {
            #[cfg(feature = "test-hooks")]
            if self.stop_before_tree_part {
                return Err(anyhow!("stopped before a part of a tree"));
            }
            let part = self.vault.transaction(|conn| {
                record_get::<Blob>(conn, &part_key(&commit, upload.sent))
            })?;
            let part = part.ok_or_else(|| anyhow!("tree part missing"))?;
            let state = self.state()?;
            let reply = self
                .mailboxes
                .get(&state, upload.gateway)?
                .request(Operation::Append {
                    log: log.log.clone(),
                    write: log.write.clone(),
                    record: part,
                    record_hash: None,
                })?;
            ensure!(
                matches!(reply, Reply::Appended { .. }),
                "unexpected service response"
            );
            upload.sent += 1;
            self.vault
                .transaction(|conn| record_put(conn, key, &upload))?;
        }
        let tree = TreeRef {
            log: log.log.clone(),
            read: log.read.clone(),
            key: upload.key.clone(),
            parts: upload.parts,
            hash: upload.hash.clone(),
        };
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            for held in &upload.held {
                match held.clone() {
                    Held::Chat(mut item, secret) => {
                        item.payload = Blob::new(with_tree(
                            item.payload.data(),
                            &tree,
                            &secret.0,
                        )?)?;
                        if state.outbox.len() < super::state::MAX_OUTBOX {
                            state.outbox.push(item);
                        }
                    }
                    Held::Own(SelfApp::Welcome {
                        version,
                        to,
                        gid,
                        payload,
                        access,
                        caps,
                    }) => {
                        let payload = Blob::new(with_tree(
                            payload.data(),
                            &tree,
                            &SELF_SECRET,
                        )?)?;
                        if let Some(own) = state.own.as_mut() {
                            own.outbox.push(SelfApp::Welcome {
                                version,
                                to,
                                gid,
                                payload,
                                access,
                                caps,
                            });
                        }
                    }
                    Held::Own(_) => {}
                    Held::Answer { leaf, welcome } => {
                        let welcome = Blob::new(with_tree(
                            welcome.data(),
                            &tree,
                            &SELF_SECRET,
                        )?)?;
                        // the person can delete the chat before this
                        if let Ok(index) = state.chat_index(&upload.chat) {
                            super::bring_back::queue_answer(
                                conn, &mut state, index, &leaf, &welcome,
                            )?;
                        }
                    }
                }
            }
            record_delete_prefix(conn, key)?;
            record_delete_prefix(
                conn,
                &format!("tree/part/{}/", hex::encode(commit.0)),
            )?;
            state.save(conn)
        })
    }

    fn drop_upload(
        &mut self,
        key: &str,
        commit: &Hash,
        upload: &TreeUpload,
    ) -> Result<()> {
        self.vault.transaction(|conn| {
            let mut state = State::load(conn)?;
            if let Ok(index) = state.chat_index(&upload.chat) {
                state.chats[index].problem = Some(Problem::GroupTooLarge);
            }
            record_delete_prefix(conn, key)?;
            record_delete_prefix(
                conn,
                &format!("tree/part/{}/", hex::encode(commit.0)),
            )?;
            state.save(conn)
        })
    }

    /// Reads a tree from the server and keeps it for its welcome. A
    /// tree that is gone or broken gives `TreeGone`; a network error
    /// stays as it is, for a later pass.
    pub(super) fn fetch_tree(
        &mut self,
        gateway: GatewayId,
        tree: &TreeRef,
    ) -> Result<()> {
        let mut parts: Vec<Vec<u8>> = Vec::new();
        let mut after = 0;
        loop {
            let state = self.state()?;
            let reply = self.mailboxes.get(&state, gateway)?.request(
                Operation::Fetch {
                    log: tree.log.clone(),
                    read: tree.read.clone(),
                    after,
                    limit: MAX_FETCH,
                },
            );
            let records = match reply {
                Ok(Reply::Records { records, .. }) => records,
                Ok(_) => {
                    return Err(anyhow!("unexpected service response"))
                }
                Err(error)
                    if error
                        .downcast_ref::<ServiceError>()
                        .is_some_and(|refused| gone(&refused.0)) =>
                {
                    return Err(TreeGone.into());
                }
                Err(error) => return Err(error),
            };
            if records.is_empty() {
                break;
            }
            for record in records {
                after = record.seq;
                if let Some(payload) = record.payload {
                    parts.push(payload.data().to_vec());
                }
            }
        }
        let plain = tree_of(&parts, &tree.key.0, &tree.hash)?;
        self.vault.transaction(|conn| {
            record_put(
                conn,
                &in_key(&tree.hash),
                &Blob::new(plain.clone())?,
            )
        })
    }

    /// The welcomes of own devices that wait for a tree: read the tree,
    /// then take the welcome. A tree that is gone drops its welcome.
    pub(super) fn fetch_held_trees(&mut self) -> Result<()> {
        let keys = self
            .vault
            .transaction(|conn| record_keys(conn, "tree/held/"))?;
        for key in keys {
            let Some(held) = self.vault.transaction(|conn| {
                record_get::<HeldWelcome>(conn, &key)
            })?
            else {
                continue;
            };
            let tree = tree_ref(held.payload.data(), &SELF_SECRET)
                .ok_or_else(invalid)?;
            match self.fetch_tree(held.gateway, &tree) {
                Ok(()) => {}
                Err(error) if error.is::<TreeGone>() => {
                    self.vault.transaction(|conn| {
                        record_delete_prefix(conn, &key)
                    })?;
                    continue;
                }
                Err(error) => return Err(error),
            }
            self.vault.transaction(|conn| {
                let mut state = State::load(conn)?;
                record_delete_prefix(conn, &key)?;
                super::transfer::welcomed(
                    conn,
                    &mut state,
                    (held.gid.data(), held.maker.as_ref()),
                    held.payload.data(),
                    (held.access.clone(), &held.caps),
                )?;
                state.save(conn)
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_parts_and_tree_of_round_trip() {
        let tree: Vec<u8> = (0..600_000u32).map(|n| n as u8).collect();
        let key = [7; 32];
        let (parts, hash) = tree_parts(&tree, &key).unwrap();
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|part| part.len() <= MAX_ENVELOPE));
        assert_eq!(tree_of(&parts, &key, &hash).unwrap(), tree);
        // a copy of a part from a retried append changes nothing
        let mut again = parts.clone();
        again.insert(1, parts[0].clone());
        assert_eq!(tree_of(&again, &key, &hash).unwrap(), tree);
    }

    #[test]
    fn a_tree_reference_opens_only_with_the_join_secret() {
        let tree = TreeRef {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            key: Fixed([3; 32]),
            parts: 4,
            hash: Fixed([5; 32]),
        };
        let mut old = WELCOME_MAGIC.to_vec();
        old.extend_from_slice(&[9; 40]);
        old.extend_from_slice(b"welcome");
        let record = with_tree(&old, &tree, &[6; 32]).unwrap();
        // the server sees neither the key nor the read token
        for secret in [&tree.key.0, &tree.read.0] {
            assert!(!record.windows(32).any(|part| part == secret));
        }
        assert_eq!(tree_ref(&record, &[6; 32]), Some(tree));
        assert_eq!(tree_ref(&record, &[7; 32]), None);
        assert!(split_welcome(&record, &[7; 32]).is_none());
    }

    #[test]
    fn only_a_lasting_refusal_means_the_tree_is_gone() {
        use im_wire::Code;
        for code in [Code::Unauthorized, Code::Invalid, Code::Expired] {
            assert!(gone(&code), "{code:?}");
        }
        for code in [Code::Quota, Code::Unavailable, Code::Upgrade] {
            assert!(!gone(&code), "{code:?}");
        }
    }

    #[test]
    fn a_changed_part_is_refused() {
        let tree = vec![1; 1000];
        let key = [7; 32];
        let (mut parts, hash) = tree_parts(&tree, &key).unwrap();
        let last = parts[0].len() - 1;
        parts[0][last] ^= 1;
        let error = tree_of(&parts, &key, &hash).unwrap_err();
        assert!(error.is::<TreeGone>());
    }

    #[test]
    fn a_welcome_record_takes_its_tree_reference() {
        let tree = TreeRef {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            key: Fixed([3; 32]),
            parts: 4,
            hash: Fixed([5; 32]),
        };
        let mut old = WELCOME_MAGIC.to_vec();
        old.extend_from_slice(&[9; 40]);
        old.extend_from_slice(b"welcome");
        let new = with_tree(&old, &tree, &SELF_SECRET).unwrap();
        assert_eq!(tree_ref(&new, &SELF_SECRET), Some(tree.clone()));
        let Split { seq, chain, tree: found, welcome } =
            split_welcome(&new, &SELF_SECRET).unwrap();
        assert_eq!((seq, chain), (&[9; 8][..], &[9; 32][..]));
        assert_eq!(found, Some(tree));
        assert_eq!(welcome, b"welcome");
        assert_eq!(split_welcome(&old, &SELF_SECRET).unwrap().tree, None);
    }
}
