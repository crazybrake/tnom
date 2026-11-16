//! The invitation code for a chat or a group, and the join request it
//! allows.

use super::{valid_title, GroupKind, InviteKind};
use crate::codes::{check_magic, CodeAge};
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
/// A direct code. A group code of this format had no group ID.
const MAGIC: &[u8; 8] = b"IMINV005";
/// A group code with the sealed group ID and invitation kind.
const GROUP_MAGIC: &[u8; 8] = b"IMINV006";
/// A device link code: not a contact code.
const LINK_MAGICS: [&[u8; 8]; 4] =
    [b"IMLNK001", b"IMLNK002", b"IMLNK003", b"IMLNK004"];
const MAX_ENDPOINT: usize = 1024;
const MAX_CODE: usize = 4096;
const NONCE: usize = 24;
const KEY_LABEL: &[u8] = b"im-join-request-v1\0";
const GROUP_LABEL: &[u8] = b"im-invite-group-v2\0";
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
    /// The group and the invitation kind. A direct code has none.
    pub admission: Option<GroupAdmission>,
}

/// The random MLS ID of the group and the kind of the invitation. All
/// codes of one group name the same ID, so that a client finds its chat
/// or its join attempt before it posts a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupAdmission {
    pub group_id: Token,
    pub kind: InviteKind,
}

/// A group code of the format before the group ID. It cannot show
/// which group it names, so it cannot be used.
#[derive(Debug)]
pub struct UnsupportedCode;

impl std::fmt::Display for UnsupportedCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unsupported group code")
    }
}

impl std::error::Error for UnsupportedCode {}

/// A code of a newer version than this reader knows.
#[derive(Debug)]
pub struct NewerCode;

impl std::fmt::Display for NewerCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("code from a newer version")
    }
}

impl std::error::Error for NewerCode {}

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

/// The text is a contact code or a group code, read by its magic
/// only: the current magics, and an older or newer number of the
/// contact family (`IMINV`). `ContactCode::read` then gives the text
/// for an older or a newer code. A link code, a voucher, and any other
/// text give false. The rest of the code is not checked here.
pub fn is_chat_code(text: &str) -> bool {
    let text = text.trim();
    if text.len() > MAX_CODE || !text.is_ascii() {
        return false;
    }
    let Some(body) = text.strip_prefix(PREFIX) else {
        return false;
    };
    // 12 characters are 9 bytes: the magic and one more.
    let Some(head) = body.get(..12) else {
        return false;
    };
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(head) else {
        return false;
    };
    let chat: [&[u8; 8]; 2] = [MAGIC, GROUP_MAGIC];
    matches!(
        check_magic(&bytes, &chat),
        Ok(()) | Err(CodeAge::Older | CodeAge::Newer)
    )
}

impl ContactCode {
    pub fn encode(&self) -> Result<Zeroizing<String>> {
        ensure!(
            !self.endpoint.is_empty()
                && self.endpoint.len() <= MAX_ENDPOINT,
            "invalid endpoint"
        );
        let group = match (self.kind, &self.title, &self.admission) {
            (GroupKind::Direct, None, None) => None,
            (GroupKind::Group, Some(title), Some(admission))
                if valid_title(title) =>
            {
                Some((title, admission))
            }
            _ => return Err(anyhow!("invalid code title")),
        };
        let mut bytes = Zeroizing::new(Vec::with_capacity(256));
        bytes.extend_from_slice(if group.is_some() {
            GROUP_MAGIC
        } else {
            MAGIC
        });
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
        if let Some((title, admission)) = group {
            bytes.extend_from_slice(&seal_group(
                &self.secret,
                admission,
                title,
            )?);
        }
        let text = URL_SAFE_NO_PAD.encode(bytes.as_slice());
        Ok(Zeroizing::new(format!("{PREFIX}{text}")))
    }

    /// Accepts only the canonical form, so that one code has one text,
    /// and only a code that is not expired.
    pub fn decode(text: &str, now: u64) -> Result<Self> {
        let code = Self::read(text)?;
        code.check_expiry(now)?;
        Ok(code)
    }

    /// Reads a code with no check of its expiry: an expired code for a
    /// group that the profile has still opens that chat.
    pub fn read(text: &str) -> Result<Self> {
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
        let magic = take(8)?;
        if LINK_MAGICS.iter().any(|link| *link == magic) {
            return Err(UnsupportedCode.into());
        }
        let current = magic == GROUP_MAGIC;
        if !current && magic != MAGIC {
            let known = [
                MAGIC,
                GROUP_MAGIC,
                LINK_MAGICS[0],
                LINK_MAGICS[1],
                LINK_MAGICS[2],
                LINK_MAGICS[3],
            ];
            return Err(match check_magic(magic, &known) {
                Err(CodeAge::Newer) => NewerCode.into(),
                Err(CodeAge::Older) => UnsupportedCode.into(),
                _ => invalid(),
            });
        }
        let kind = match (take(1)?[0], current) {
            (0, false) => GroupKind::Direct,
            (1, true) => GroupKind::Group,
            (1, false) => return Err(UnsupportedCode.into()),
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
        let (title, admission) = match kind {
            GroupKind::Direct => {
                ensure!(input.is_empty(), "invalid code");
                (None, None)
            }
            GroupKind::Group => {
                let (admission, title) = open_group(&secret, input)?;
                (Some(title), Some(admission))
            }
        };
        Ok(Self {
            endpoint,
            pin,
            join_box,
            write,
            secret,
            expires_at,
            kind,
            title,
            admission,
        })
    }

    /// A direct and a one-time code live one day, a link 30 days.
    pub fn check_expiry(&self, now: u64) -> Result<()> {
        let life = match &self.admission {
            Some(GroupAdmission { kind: InviteKind::Link, .. }) => {
                MAX_LINK_LIFE
            }
            _ => LIFETIME,
        };
        ensure!(
            self.expires_at > now
                && self.expires_at <= now + life + CLOCK_SKEW,
            ExpiredCode { kind: self.kind }
        );
        Ok(())
    }
}

fn kind_byte(kind: GroupKind) -> u8 {
    match kind {
        GroupKind::Direct => 0,
        GroupKind::Group => 1,
    }
}

fn group_cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    keyed(GROUP_LABEL, secret)
}

fn invite_byte(kind: InviteKind) -> u8 {
    match kind {
        InviteKind::Once => 0,
        InviteKind::Link => 1,
    }
}

/// The group ID, the invitation kind, and the title are sealed
/// together, so a code seen over a shoulder or in a log does not show
/// the group or its name, and no part can change alone.
fn seal_group(
    secret: &[u8; 32],
    admission: &GroupAdmission,
    title: &str,
) -> Result<Vec<u8>> {
    let mut plaintext = Zeroizing::new(Vec::with_capacity(64));
    plaintext.extend_from_slice(&admission.group_id.0);
    plaintext.push(invite_byte(admission.kind));
    plaintext.extend_from_slice(title.as_bytes());
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = group_cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|_| anyhow!("code encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

fn open_group(
    secret: &[u8; 32],
    sealed: &[u8],
) -> Result<(GroupAdmission, String)> {
    ensure!(sealed.len() > NONCE, "invalid code");
    let (nonce, ciphertext) = sealed.split_at(NONCE);
    let plaintext = Zeroizing::new(
        group_cipher(secret)
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| invalid())?,
    );
    ensure!(plaintext.len() > 33, "invalid code");
    let (id, rest) = plaintext.split_at(32);
    let kind = match rest[0] {
        0 => InviteKind::Once,
        1 => InviteKind::Link,
        _ => return Err(invalid()),
    };
    let title =
        String::from_utf8(rest[1..].to_vec()).map_err(|_| invalid())?;
    ensure!(valid_title(&title), "invalid code");
    let group_id = Fixed(id.try_into()?);
    Ok((GroupAdmission { group_id, kind }, title))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub key_package: Vec<u8>,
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

#[cfg(test)]
mod chat_code_tests {
    use super::*;

    fn text(magic: &[u8; 8]) -> String {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&[0; 20]);
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    #[test]
    fn a_chat_code_is_read_by_its_magic_only() {
        for magic in [b"IMINV005", b"IMINV006", b"IMINV004", b"IMINV003"] {
            assert!(is_chat_code(&text(magic)));
        }
        // A newer number of the family.
        assert!(is_chat_code(&text(b"IMINV099")));
        for magic in [b"IMLNK004", b"IMLNK003", b"IMVCH001", b"XXXXXXXX"] {
            assert!(!is_chat_code(&text(magic)));
        }
        assert!(!is_chat_code("im:"));
        assert!(!is_chat_code("im:SU1JTlY"));
        assert!(!is_chat_code("hello"));
    }
}
