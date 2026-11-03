//! The code for a new direct chat, and the join request it allows.

use super::LogRef;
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
const MAGIC: &[u8; 8] = b"IMCON001";
const MAX_ENDPOINT: usize = 1024;
const MAX_CODE: usize = 4096;
const NONCE: usize = 24;
const KEY_LABEL: &[u8] = b"im-join-request-v1\0";

pub struct ContactCode {
    pub endpoint: String,
    pub pin: Token,
    pub join_box: LogId,
    pub write: Token,
    pub secret: Zeroizing<[u8; 32]>,
    pub expires_at: u64,
}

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
        let mut bytes = Zeroizing::new(Vec::with_capacity(256));
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.expires_at.to_be_bytes());
        bytes.extend_from_slice(&self.pin.0);
        bytes.extend_from_slice(&self.join_box.0);
        bytes.extend_from_slice(&self.write.0);
        bytes.extend_from_slice(&*self.secret);
        bytes.extend_from_slice(
            &(self.endpoint.len() as u16).to_be_bytes(),
        );
        bytes.extend_from_slice(self.endpoint.as_bytes());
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
        ensure!(input.is_empty(), "invalid code");
        ensure!(
            expires_at > now && expires_at <= now + LIFETIME + 300,
            "expired code"
        );
        Ok(Self { endpoint, pin, join_box, write, secret, expires_at })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub key_package: Vec<u8>,
    pub reply: LogRef,
}

fn cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    let mut hash = Sha256::new();
    hash.update(KEY_LABEL);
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
