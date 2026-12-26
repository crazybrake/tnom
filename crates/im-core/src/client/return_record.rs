//! The two records of a return that are no MLS messages: the request of
//! a person that lost all devices, in plain form (`IMRQ`), and the
//! answer of a member, which only the new leaf opens (`IMRA`). A client
//! that does not know them skips them as bad records.

use super::state::invalid;
use super::sync::valid_package;
use super::transfer::WelcomeAccess;
use crate::chat_crypto;
use crate::group::{load_signer, MemberId};
use anyhow::{ensure, Result};
use im_wire::{Blob, Fixed, MAX_ENVELOPE};
use openmls::prelude::KeyPackage;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use tls_codec::Serialize as TlsSerialize;
use zeroize::Zeroizing;

const REQUEST_MAGIC: &[u8; 4] = b"IMRQ";
const ANSWER_MAGIC: &[u8; 4] = b"IMRA";
/// The most bytes of a request record. A key package with a return link
/// has less than 1 KiB.
const MAX_REQUEST: usize = 4096;
/// The most bytes of the JSON of an answer: the magic, the leaf, and the
/// seal also go into the record.
pub(super) const MAX_ANSWER_JSON: usize = MAX_ENVELOPE - 1024;

/// A request that passed `read_request`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    /// The key package of the new leaf.
    pub package: Blob,
    pub leaf: MemberId,
    /// The person that comes back.
    pub root: MemberId,
    /// The number of the return link.
    pub number: u64,
}

/// What the new leaf needs to use the chat. It has no `Debug`: it holds
/// tokens.
#[derive(Serialize, Deserialize)]
pub(super) struct Answer {
    /// The welcome record, as for a new device.
    pub welcome: Blob,
    pub access: WelcomeAccess,
    /// The names that each other person gave in its caps record; empty
    /// when they do not fit the record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caps: Vec<(MemberId, BTreeSet<String>)>,
}

// The restored client uses this in a later task.
#[cfg_attr(not(any(test, feature = "test-hooks")), allow(dead_code))]
pub(super) fn request_record(package: &KeyPackage) -> Result<Blob> {
    let package = package.tls_serialize_detached()?;
    Blob::new([REQUEST_MAGIC.as_slice(), &package].concat())
}

pub(super) fn is_request(payload: &[u8]) -> bool {
    payload.starts_with(REQUEST_MAGIC)
}

pub(super) fn is_answer(payload: &[u8]) -> bool {
    payload.starts_with(ANSWER_MAGIC)
}

/// The leaf that an answer record names.
pub(super) fn answer_leaf(payload: &[u8]) -> Option<MemberId> {
    let leaf = payload.strip_prefix(ANSWER_MAGIC)?.first_chunk::<32>()?;
    Some(MemberId(Fixed(*leaf)))
}

/// Reads a request for the group `gid`; none for another record, and for
/// a package that brings nobody back: a bad signature, an ended
/// lifetime, or no return link of this group.
pub(super) fn read_request(gid: &[u8], payload: &[u8]) -> Option<Request> {
    let package = payload.strip_prefix(REQUEST_MAGIC)?;
    if payload.len() > MAX_REQUEST {
        return None;
    }
    check_request(gid, package)
}

/// Like `read_request`, for the bytes of the key package.
pub(super) fn check_request(
    gid: &[u8],
    package: &[u8],
) -> Option<Request> {
    let checked = valid_package(package).ok()?;
    let (leaf, link) = chat_crypto::return_leaf(&checked, gid).ok()?;
    Some(Request {
        package: Blob::new(package.to_vec()).ok()?,
        leaf,
        root: link.root,
        number: link.number,
    })
}

/// Seals an answer to the leaf, which must be in the group.
pub(super) fn seal_answer(
    conn: &Connection,
    gid: &[u8],
    leaf: &MemberId,
    answer: &Answer,
) -> Result<Blob> {
    let plaintext = Zeroizing::new(serde_json::to_vec(answer)?);
    let leaves = chat_crypto::leaf_map(conn, gid)?;
    let sealed =
        chat_crypto::seal_to_leaf(conn, gid, &leaves, leaf, &plaintext)?;
    let record =
        [ANSWER_MAGIC.as_slice(), leaf.0 .0.as_slice(), &sealed].concat();
    ensure!(record.len() <= MAX_ENVELOPE, "answer exceeds envelope limit");
    Blob::new(record)
}

/// Opens an answer with the key of the new leaf; none when the record is
/// no answer or is for another leaf.
// The restored client uses this in a later task.
#[cfg_attr(not(any(test, feature = "test-hooks")), allow(dead_code))]
pub(super) fn open_answer(
    conn: &Connection,
    gid: &[u8],
    leaf: &MemberId,
    payload: &[u8],
) -> Result<Option<Answer>> {
    let sealed = payload
        .strip_prefix(ANSWER_MAGIC)
        .and_then(|rest| rest.strip_prefix(leaf.0 .0.as_slice()));
    let Some(sealed) = sealed else {
        return Ok(None);
    };
    let signer = load_signer(conn, leaf)?;
    let plaintext = Zeroizing::new(chat_crypto::open_from_group(
        conn, gid, &signer, sealed,
    )?);
    let answer =
        serde_json::from_slice(&plaintext).map_err(|_| invalid())?;
    Ok(Some(answer))
}

#[cfg(test)]
mod tests;
