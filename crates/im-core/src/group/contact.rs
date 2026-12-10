//! The invitation code for a chat or a group, and the join request it
//! allows.

use super::{
    extension::valid_own_name, valid_title, GroupKind, InviteKind,
};
use crate::codes::{
    check_magic, code_family, plain_family, CodeAge, CodeFamily,
    CHAT_MAGICS, LINK_MAGICS,
};
use anyhow::{anyhow, ensure, Result};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use im_wire::{AccessRight, Fixed, KeyId, LogId, Token, MAX_JOIN_REQUEST};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const LIFETIME: u64 = 24 * 60 * 60;
/// The longest life of a group link: 30 days.
pub const MAX_LINK_LIFE: u64 = 30 * LIFETIME;
/// A direct code.
const MAGIC: &[u8; 8] = CHAT_MAGICS[0];
/// A group code with the sealed group ID and invitation kind.
const GROUP_MAGIC: &[u8; 8] = CHAT_MAGICS[1];
/// A direct code that also holds a right to register on the gateway.
const RIGHT_MAGIC: &[u8; 8] = CHAT_MAGICS[2];
/// The part of a right that a code of `IMINV010` holds: the right (32),
/// the chat key ID (32), the invite key ID (32), the chat key start (8),
/// the invite key start (8). The endpoint, the pin, and the expiry are
/// those of the code.
const RIGHT_BYTES: usize = 112;
const MAX_ENDPOINT: usize = 1024;
const NONCE: usize = 24;
const KEY_LABEL: &[u8] = b"im-join-request-v1\0";
const REFUSAL_LABEL: &[u8] = b"im-join-refusal-v1\0";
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
    /// The right of a personal invitation. Only a direct code has one.
    /// Its gateway and its expiry are those of the code. It is a
    /// secret: the holder of the code can use it.
    pub right: Option<AccessRight>,
    /// The note of the creator of a direct code, with the rules of
    /// `valid_own_name`. A group code has none. The body ends with its
    /// length (u8) and its UTF-8 text; length 0 is no note. An invalid
    /// note reads as `None`.
    pub note: Option<String>,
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

/// A current device link code where a chat code goes. It is for a new
/// device of the person, not for a chat.
#[derive(Debug)]
pub struct DeviceLinkCode;

impl std::fmt::Display for DeviceLinkCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("device link code")
    }
}

impl std::error::Error for DeviceLinkCode {}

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

/// The text is a code of the chat family (`IMINV`), read by its magic
/// only: in the envelope with any number, or an old plain code.
/// `ContactCode::read` then gives the text for an older or a newer
/// code. A link code, a voucher, and any other text give false. The
/// rest of the code is not checked here.
pub fn is_chat_code(text: &str) -> bool {
    code_family(text) == Some(CodeFamily::Chat)
}

impl ContactCode {
    pub fn encode(&self) -> Result<Zeroizing<String>> {
        ensure!(
            !self.endpoint.is_empty()
                && self.endpoint.len() <= MAX_ENDPOINT,
            "invalid endpoint"
        );
        if let Some(right) = &self.right {
            ensure!(
                self.kind == GroupKind::Direct
                    && right.endpoint == self.endpoint
                    && right.pin == self.pin
                    && right.expires_at == self.expires_at,
                "invalid code right"
            );
        }
        let group = match (self.kind, &self.title, &self.admission) {
            (GroupKind::Direct, None, None) => None,
            (GroupKind::Group, Some(title), Some(admission))
                if valid_title(title) =>
            {
                Some((title, admission))
            }
            _ => return Err(anyhow!("invalid code title")),
        };
        if let Some(note) = &self.note {
            ensure!(
                group.is_none() && valid_own_name(note),
                "invalid code note"
            );
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(256));
        bytes.extend_from_slice(if group.is_some() {
            GROUP_MAGIC
        } else if self.right.is_some() {
            RIGHT_MAGIC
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
        if let Some(right) = &self.right {
            bytes.extend_from_slice(&right.right.0);
            bytes.extend_from_slice(&right.chat_key.0);
            bytes.extend_from_slice(&right.invite_key.0);
            bytes.extend_from_slice(&right.chat_start.to_be_bytes());
            bytes.extend_from_slice(&right.invite_start.to_be_bytes());
        }
        if group.is_none() {
            let note = self.note.as_deref().unwrap_or("");
            bytes.push(note.len() as u8);
            bytes.extend_from_slice(note.as_bytes());
        }
        if let Some((title, admission)) = group {
            bytes.extend_from_slice(&seal_group(
                &self.secret,
                admission,
                title,
            )?);
        }
        im_wire::envelope::seal(&bytes)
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
    /// An old plain code of the chat or the link family (the form before
    /// the envelope) gives `UnsupportedCode`.
    pub fn read(text: &str) -> Result<Self> {
        let Some(bytes) = im_wire::envelope::open(text) else {
            return Err(match plain_family(text) {
                Some(CodeFamily::Chat | CodeFamily::Link) => {
                    UnsupportedCode.into()
                }
                _ => invalid(),
            });
        };
        let mut input = bytes.as_slice();
        let mut take = |length: usize| -> Result<&[u8]> {
            ensure!(input.len() >= length, "invalid code");
            let (head, tail) = input.split_at(length);
            input = tail;
            Ok(head)
        };
        let magic = take(8)?;
        if LINK_MAGICS.iter().any(|link| *link == magic) {
            return Err(DeviceLinkCode.into());
        }
        let current = magic == GROUP_MAGIC;
        let with_right = magic == RIGHT_MAGIC;
        if !current && !with_right && magic != MAGIC {
            let known: Vec<&[u8; 8]> = CHAT_MAGICS
                .iter()
                .chain(LINK_MAGICS.iter())
                .copied()
                .collect();
            return Err(match check_magic(magic, &known) {
                Err(CodeAge::Newer) => NewerCode.into(),
                Err(CodeAge::Older) => UnsupportedCode.into(),
                _ => invalid(),
            });
        }
        let kind = match (take(1)?[0], current) {
            (0, false) => GroupKind::Direct,
            (1, true) => GroupKind::Group,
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
        let mut right = None;
        let mut note = None;
        let (title, admission) = match kind {
            GroupKind::Direct => {
                if with_right {
                    let part = take(RIGHT_BYTES)?;
                    let field = |at: usize| -> [u8; 32] {
                        part[at..at + 32].try_into().expect("32 bytes")
                    };
                    let number = |at: usize| -> u64 {
                        u64::from_be_bytes(
                            part[at..at + 8].try_into().expect("8 bytes"),
                        )
                    };
                    right = Some(AccessRight {
                        endpoint: endpoint.clone(),
                        pin: pin.clone(),
                        right: Fixed(field(0)),
                        expires_at,
                        chat_key: KeyId(field(32)),
                        invite_key: KeyId(field(64)),
                        chat_start: number(96),
                        invite_start: number(104),
                    });
                }
                let length = take(1)?[0] as usize;
                let text = std::str::from_utf8(take(length)?)
                    .map_err(|_| invalid())?;
                ensure!(input.is_empty(), "invalid code");
                note = Some(text.to_owned())
                    .filter(|text| valid_own_name(text));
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
            right,
            note,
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

/// The version of the join request that this build writes and reads.
pub const REQUEST_VERSION: u16 = 1;

/// A client payload: another client writes it, so an unknown field is
/// skipped and a version other than `REQUEST_VERSION` is refused.
#[derive(Serialize, Deserialize)]
pub struct JoinRequest {
    pub version: u16,
    pub key_package: Vec<u8>,
    /// The name that the joiner gives itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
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
    seal_request_bytes(secret, &plaintext)
}

/// Encrypts the bytes of a join request as they are.
#[doc(hidden)]
pub fn seal_request_bytes(
    secret: &[u8; 32],
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext)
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
    let request: JoinRequest = serde_json::from_slice(&plaintext)
        .map_err(|_| anyhow!("invalid join request"))?;
    ensure!(request.version == REQUEST_VERSION, "invalid join request");
    Ok(request)
}

/// The version of the refusal that this build writes and reads.
const REFUSAL_VERSION: u16 = 1;

/// A client payload: the answer of a manager that refuses a request.
/// It names the request by the hash of its key package.
#[derive(Serialize, Deserialize)]
struct Refusal {
    version: u16,
    request: im_wire::Hash,
    /// A build before the reason wrote none: a plain refusal.
    #[serde(default)]
    reason: RefusalReason,
}

/// Why a manager refused a request.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
    /// A person refused it.
    #[default]
    Refused,
    /// The group has no room for the person.
    Full,
}

fn package_hash(package: &[u8]) -> im_wire::Hash {
    Fixed(Sha256::digest(package).into())
}

/// Encrypts a refusal of the request with this key package. Only a
/// holder of the invitation secret can make or read one.
pub fn seal_refusal(
    secret: &[u8; 32],
    package: &[u8],
    reason: RefusalReason,
) -> Result<Vec<u8>> {
    let plaintext = Zeroizing::new(serde_json::to_vec(&Refusal {
        version: REFUSAL_VERSION,
        request: package_hash(package),
        reason,
    })?);
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = keyed(REFUSAL_LABEL, secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|_| anyhow!("refusal encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

/// The reason of a valid refusal of this build's version that names the
/// request with this key package; none for any other bytes.
pub fn open_refusal(
    secret: &[u8; 32],
    bytes: &[u8],
    package: &[u8],
) -> Option<RefusalReason> {
    if bytes.len() <= NONCE {
        return None;
    }
    let (nonce, ciphertext) = bytes.split_at(NONCE);
    let plaintext = keyed(REFUSAL_LABEL, secret)
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map(Zeroizing::new)
        .ok()?;
    let refusal = serde_json::from_slice::<Refusal>(&plaintext).ok()?;
    (refusal.version == REFUSAL_VERSION
        && refusal.request == package_hash(package))
    .then_some(refusal.reason)
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn a_full_refusal_opens_as_full() {
        let sealed =
            seal_refusal(&[4; 32], &[1, 2, 3], RefusalReason::Full)
                .unwrap();
        assert_eq!(
            open_refusal(&[4; 32], &sealed, &[1, 2, 3]),
            Some(RefusalReason::Full)
        );
        assert_eq!(open_refusal(&[4; 32], &sealed, &[1, 2, 4]), None);
    }

    #[test]
    fn a_refusal_with_no_reason_opens_as_refused() {
        // the form of a build before the reason
        #[derive(Serialize)]
        struct Old {
            version: u16,
            request: im_wire::Hash,
        }
        let plaintext = serde_json::to_vec(&Old {
            version: REFUSAL_VERSION,
            request: package_hash(&[1, 2, 3]),
        })
        .unwrap();
        let nonce = [9; NONCE];
        let mut sealed = nonce.to_vec();
        sealed.extend_from_slice(
            &keyed(REFUSAL_LABEL, &[4; 32])
                .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
                .unwrap(),
        );
        assert_eq!(
            open_refusal(&[4; 32], &sealed, &[1, 2, 3]),
            Some(RefusalReason::Refused)
        );
    }
}

#[cfg(test)]
mod chat_code_tests {
    use super::*;

    fn sealed(magic: &[u8; 8]) -> String {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&[0; 20]);
        im_wire::envelope::seal(&bytes).unwrap().to_string()
    }

    /// The plain form before the envelope.
    fn plain(magic: &[u8; 8]) -> String {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(&[0; 20]);
        format!("tnom:{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    #[test]
    fn a_chat_code_is_read_by_its_magic_only() {
        // The current magics, an older one, and a newer one.
        for magic in [b"IMINV008", b"IMINV009", b"IMINV010", b"IMINV007"] {
            assert!(is_chat_code(&sealed(magic)));
        }
        assert!(is_chat_code(&sealed(b"IMINV099")));
        // An old plain code is of the family too: the guard keeps it
        // out of a chat, and the reader calls it older.
        for magic in [b"IMINV005", b"IMINV006", b"IMINV007"] {
            assert!(is_chat_code(&plain(magic)));
            let error = ContactCode::read(&plain(magic)).err().unwrap();
            assert!(error.is::<UnsupportedCode>(), "{error}");
        }
        for magic in [b"IMLNK005", b"IMLNK004", b"IMVCH002", b"XXXXXXXX"] {
            assert!(!is_chat_code(&sealed(magic)));
            assert!(!is_chat_code(&plain(magic)));
        }
        assert!(!is_chat_code("tnom:"));
        assert!(!is_chat_code("tnom:SU1JTlY"));
        assert!(!is_chat_code("hello"));
        let newer = ContactCode::read(&sealed(b"IMINV099")).err().unwrap();
        assert!(newer.is::<NewerCode>(), "{newer}");
        // A current link code gets its own reason.
        let link = ContactCode::read(&sealed(b"IMLNK005")).err().unwrap();
        assert!(link.is::<DeviceLinkCode>(), "{link}");
    }

    #[test]
    fn a_personal_code_round_trips() {
        let secret = Zeroizing::new([4; 32]);
        let right = AccessRight {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([5; 32]),
            expires_at: 99,
            chat_key: KeyId([6; 32]),
            invite_key: KeyId([7; 32]),
            chat_start: 1,
            invite_start: 2,
        };
        let code = ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret,
            expires_at: 99,
            kind: GroupKind::Direct,
            title: None,
            admission: None,
            right: Some(right.clone()),
            note: None,
        };
        let text = code.encode().unwrap();
        assert!(is_chat_code(&text));
        let read = ContactCode::read(&text).unwrap();
        assert_eq!(read.right, Some(right));
        // The envelope has a fresh salt; the body inside is the same.
        let open = |t: &str| im_wire::envelope::open(t).unwrap();
        assert_eq!(*open(&read.encode().unwrap()), *open(&text));
    }

    fn base(kind: GroupKind) -> ContactCode {
        ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 99,
            kind,
            title: None,
            admission: None,
            right: None,
            note: None,
        }
    }

    #[test]
    fn a_preview_names_a_direct_chat_or_a_group() {
        use crate::client::{preview_code, CodePreview, JoinProblem};
        let direct = base(GroupKind::Direct).encode().unwrap();
        assert_eq!(
            preview_code(&direct),
            Ok(CodePreview::Direct { note: None, access: false })
        );
        let mut group = base(GroupKind::Group);
        group.title = Some("Team".into());
        group.admission = Some(GroupAdmission {
            group_id: Fixed([8; 32]),
            kind: InviteKind::Once,
        });
        let text = group.encode().unwrap();
        assert_eq!(
            preview_code(&format!(" {} ", text.as_str())),
            Ok(CodePreview::Group { title: "Team".into(), at_once: true })
        );
        assert_eq!(preview_code("tnom:abc"), Err(JoinProblem::Invalid));
    }

    #[test]
    fn a_once_code_previews_at_once() {
        use crate::client::{preview_code, CodePreview};
        let mut group = base(GroupKind::Group);
        group.title = Some("Team".into());
        for (kind, at_once) in
            [(InviteKind::Once, true), (InviteKind::Link, false)]
        {
            group.admission =
                Some(GroupAdmission { group_id: Fixed([8; 32]), kind });
            let text = group.encode().unwrap();
            assert_eq!(
                preview_code(&text),
                Ok(CodePreview::Group { title: "Team".into(), at_once })
            );
        }
    }
}
