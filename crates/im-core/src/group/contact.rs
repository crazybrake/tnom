//! The invitation code for a chat or a group, and the join request it
//! allows.

use super::{valid_title, GroupKind, LogRef};
use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use im_wire::{Fixed, LogId, Token, MAX_JOIN_REQUEST};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const PREFIX: &str = "im:";
pub const LIFETIME: u64 = 24 * 60 * 60;
/// The longest life of a group link: 30 days.
pub const MAX_LINK_LIFE: u64 = 30 * LIFETIME;
const MAGIC: &[u8; 8] = b"IMINV003";
const MAX_ENDPOINT: usize = 1024;
const MAX_CODE: usize = 4096;
const NONCE: usize = 24;
const KEY_LABEL: &[u8] = b"im-join-request-v1\0";
const TITLE_LABEL: &[u8] = b"im-invite-title-v1\0";
const CLOCK_SKEW: u64 = 300;

pub struct ContactCode {
    pub endpoint: String,
    pub pin: Token,
    pub join_box: LogId,
    pub write: Token,
    pub secret: Zeroizing<[u8; 32]>,
    pub expires_at: u64,
    pub kind: GroupKind,
    /// The group title. A direct code has none.
    pub title: Option<String>,
}

/// A code that is past its expiry.
#[derive(Debug)]
pub struct ExpiredCode {
    pub kind: GroupKind,
}

impl std::fmt::Display for ExpiredCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("expired code")
    }
}

impl std::error::Error for ExpiredCode {}

fn invalid() -> anyhow::Error {
    anyhow!("invalid contact code")
}

impl ContactCode {
    pub fn encode(&self) -> Result<Zeroizing<String>> {
        ensure!(
            !self.endpoint.is_empty()
                && self.endpoint.len() <= MAX_ENDPOINT,
            "invalid endpoint"
        );
        let title = match (self.kind, &self.title) {
            (GroupKind::Direct, None) => None,
            (GroupKind::Group, Some(title)) if valid_title(title) => {
                Some(title)
            }
            _ => return Err(anyhow!("invalid code title")),
        };
        let mut bytes = Zeroizing::new(Vec::with_capacity(256));
        bytes.extend_from_slice(MAGIC);
        bytes.push(kind_byte(self.kind));
        bytes.extend_from_slice(&self.expires_at.to_be_bytes());
        bytes.extend_from_slice(&self.pin.0);
        bytes.extend_from_slice(&self.join_box.0);
        bytes.extend_from_slice(&self.write.0);
        bytes.extend_from_slice(&*self.secret);
        bytes.extend_from_slice(
            &(self.endpoint.len() as u16).to_be_bytes(),
        );
        bytes.extend_from_slice(self.endpoint.as_bytes());
        if let Some(title) = title {
            bytes.extend_from_slice(&seal_title(&self.secret, title)?);
        }
        let text = URL_SAFE_NO_PAD.encode(bytes.as_slice());
        Ok(Zeroizing::new(format!("{PREFIX}{text}")))
    }

    /// Accepts only the canonical form, so that one code has one text.
    pub fn decode(text: &str, now: u64) -> Result<Self> {
        ensure!(text.len() <= MAX_CODE && text.is_ascii(), "invalid code");
        let body = text.strip_prefix(PREFIX).ok_or_else(invalid)?;
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD.decode(body).map_err(|_| invalid())?,
        );
        ensure!(
            URL_SAFE_NO_PAD.encode(bytes.as_slice()) == body,
            "invalid code"
        );
        let mut input = bytes.as_slice();
        let mut take = |length: usize| -> Result<&[u8]> {
            ensure!(input.len() >= length, "invalid code");
            let (head, tail) = input.split_at(length);
            input = tail;
            Ok(head)
        };
        ensure!(take(8)? == MAGIC, "invalid code");
        let kind = match take(1)?[0] {
            0 => GroupKind::Direct,
            1 => GroupKind::Group,
            _ => return Err(invalid()),
        };
        let expires_at = u64::from_be_bytes(take(8)?.try_into()?);
        let pin = Fixed(take(32)?.try_into()?);
        let join_box = Fixed(take(32)?.try_into()?);
        let write = Fixed(take(32)?.try_into()?);
        let secret = Zeroizing::new(take(32)?.try_into()?);
        let length = u16::from_be_bytes(take(2)?.try_into()?) as usize;
        ensure!((1..=MAX_ENDPOINT).contains(&length), "invalid code");
        let endpoint = std::str::from_utf8(take(length)?)
            .map_err(|_| invalid())?
            .to_owned();
        let (title, life) = match kind {
            GroupKind::Direct => {
                ensure!(input.is_empty(), "invalid code");
                (None, LIFETIME)
            }
            GroupKind::Group => {
                (Some(open_title(&secret, input)?), MAX_LINK_LIFE)
            }
        };
        ensure!(
            expires_at > now && expires_at <= now + life + CLOCK_SKEW,
            ExpiredCode { kind }
        );
        Ok(Self {
            endpoint,
            pin,
            join_box,
            write,
            secret,
            expires_at,
            kind,
            title,
        })
    }
}

fn kind_byte(kind: GroupKind) -> u8 {
    match kind {
        GroupKind::Direct => 0,
        GroupKind::Group => 1,
    }
}

fn title_cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    keyed(TITLE_LABEL, secret)
}

/// The title is sealed, so a code seen over a shoulder or in a log does
/// not show the group name.
fn seal_title(secret: &[u8; 32], title: &str) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = title_cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), title.as_bytes())
        .map_err(|_| anyhow!("title encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

fn open_title(secret: &[u8; 32], sealed: &[u8]) -> Result<String> {
    ensure!(sealed.len() > NONCE, "invalid code");
    let (nonce, ciphertext) = sealed.split_at(NONCE);
    let plaintext = title_cipher(secret)
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| invalid())?;
    let title = String::from_utf8(plaintext).map_err(|_| invalid())?;
    ensure!(valid_title(&title), "invalid code");
    Ok(title)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub key_package: Vec<u8>,
    pub reply: LogRef,
}

fn cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    keyed(KEY_LABEL, secret)
}

fn keyed(label: &[u8], secret: &[u8; 32]) -> XChaCha20Poly1305 {
    let mut hash = Sha256::new();
    hash.update(label);
    hash.update(secret);
    let key = Zeroizing::new(<[u8; 32]>::from(hash.finalize()));
    XChaCha20Poly1305::new(key.as_slice().into())
}

/// Encrypts a join request. Only a holder of the secret can make or read
/// one, so the request also proves that its sender has the code.
pub fn seal_request(
    secret: &[u8; 32],
    request: &JoinRequest,
) -> Result<Vec<u8>> {
    let plaintext = Zeroizing::new(serde_json::to_vec(request)?);
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|_| anyhow!("request encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    ensure!(sealed.len() <= MAX_JOIN_REQUEST, "join request too large");
    Ok(sealed)
}

pub fn open_request(
    secret: &[u8; 32],
    bytes: &[u8],
) -> Result<JoinRequest> {
    ensure!(
        bytes.len() > NONCE && bytes.len() <= MAX_JOIN_REQUEST,
        "invalid join request"
    );
    let (nonce, ciphertext) = bytes.split_at(NONCE);
    let plaintext = Zeroizing::new(
        cipher(secret)
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| anyhow!("invalid join request"))?,
    );
    serde_json::from_slice(&plaintext)
        .map_err(|_| anyhow!("invalid join request"))
}
