//! The sealed copy of the root keys and the log tokens. The primary
//! makes it, each own device puts it into its archives, and only the
//! words of the recovery key open it (docs/storage.md, "the copy of the
//! keys").

use super::gateway::{Gateway, GatewayId};
use super::state::{Chat, State, MAX_CHATS};
use super::transfer::{joinable, transferable};
use crate::backup::{BackupKeys, FileError, Secret32};
use crate::chat_crypto::raw_private;
use crate::group::{load_signer, GroupKind, LogRef, MemberId};
use anyhow::{anyhow, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use im_wire::{Blob, Fixed, Hash, Token};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use zeroize::Zeroizing;

const LABEL: &[u8] = b"tnom-key-copy-v1";
const NONCE: usize = 24;

/// What a person needs to come back into the chats. It has no `Debug`:
/// it holds secrets.
#[derive(Serialize, Deserialize)]
pub(super) struct KeyCopy {
    /// The server of the self group is the first.
    pub servers: Vec<CopiedServer>,
    pub chats: Vec<CopiedChat>,
    /// A key was made with a loss: files older than it can have more
    /// chats than this copy.
    #[serde(default)]
    pub keep_old: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct CopiedServer {
    pub endpoint: String,
    pub pin: Token,
    pub name: String,
    #[serde(default)]
    pub registration: Option<Token>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct CopiedChat {
    pub gid: Blob,
    pub kind: GroupKind,
    /// The place in `servers`.
    pub server: u16,
    /// The private key of the person in this chat.
    pub root: Secret32,
    pub log: LogRef,
    #[serde(default)]
    pub manage: Option<Token>,
    #[serde(default)]
    pub peer: Option<MemberId>,
    #[serde(default)]
    pub creator: Option<MemberId>,
    /// The highest link number of the leaves of the person; 0 when all
    /// links have version 1.
    #[serde(default)]
    pub number: u64,
}

impl CopiedServer {
    pub fn of(gateway: &Gateway) -> Self {
        Self {
            endpoint: gateway.connection.endpoint.clone(),
            pin: gateway.connection.pin.clone(),
            name: gateway.name.clone(),
            registration: gateway.registration.clone(),
        }
    }
}

impl CopiedChat {
    /// The public key of `root`: the person in this chat.
    pub fn public_root(&self) -> MemberId {
        let root =
            ed25519_dalek::SigningKey::from_bytes(self.root.bytes());
        MemberId(Fixed(root.verifying_key().to_bytes()))
    }
}

/// A `KeyCopy` that only the key of the roots opens.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct SealedCopy {
    /// The ID of the recovery key.
    pub id: [u8; 8],
    /// The time of the copy. A later copy has a higher one.
    pub at: u64,
    pub sealed: Blob,
}

/// The chats that a person can come back into: no saved messages, and
/// no closed, lost, or departing chat.
pub(super) fn copied_chats(state: &State) -> impl Iterator<Item = &Chat> {
    state.chats.iter().filter(|chat| !chat.saved && transferable(chat))
}

/// Whether a commit took this device from a chat of the person. A return
/// can still bring the person back into it.
pub(super) fn is_lost(chat: &Chat) -> bool {
    chat.lost && !chat.replaced && !chat.saved && joinable(chat)
}

/// The number of chats whose root is not on this device: they stay out
/// of each copy that it makes, and it can add no device to them.
pub(super) fn without_root(conn: &Connection, state: &State) -> usize {
    let missing = |chat: &&Chat| root_key(conn, &chat.own).is_none();
    copied_chats(state).filter(missing).count()
}

impl KeyCopy {
    /// The copy of this moment. A chat whose root is not on this device
    /// stays out.
    pub fn of(conn: &Connection, state: &State) -> Result<Self> {
        Self::with_roots(state, |root| root_key(conn, root))
    }

    /// A hash of the copy with the public root in place of each root
    /// key. It tells of a change and loads no signer.
    pub fn print(state: &State) -> Result<Hash> {
        let copy = Self::with_roots(state, |root| {
            Some(Secret32::new(Zeroizing::new(root.0 .0)))
        })?;
        let bytes = Zeroizing::new(serde_json::to_vec(&copy)?);
        Ok(Fixed(Sha256::digest(&*bytes).into()))
    }

    fn with_roots(
        state: &State,
        root: impl Fn(&MemberId) -> Option<Secret32>,
    ) -> Result<Self> {
        let first = state.self_group_gateway()?;
        let rest = state.gateways.iter().filter(|one| one.id != first.id);
        let gateways: Vec<_> = [first].into_iter().chain(rest).collect();
        let place = |id: GatewayId| -> Option<u16> {
            let at = gateways.iter().position(|one| one.id == id)?;
            at.try_into().ok()
        };
        let of_chat = |chat: &Chat| {
            let gid = Blob::new(chat.group.clone()?).ok()?;
            let asked = super::comeback::asked(state, gid.data());
            Some(CopiedChat {
                gid,
                kind: chat.kind,
                server: place(chat.gateway)?,
                root: root(&chat.own)?,
                log: chat.log.clone()?,
                manage: super::comeback::known_manage(state, chat),
                peer: chat.peer.clone(),
                creator: chat.creator.clone(),
                number: chat.link_number.max(asked),
            })
        };
        let live = copied_chats(state).filter_map(of_chat);
        // a second loss before the return must lose no chat
        let returning = state.returning.iter().filter(|one| !one.joined);
        let returning = returning.filter_map(|one| {
            let mut one = one.clone();
            one.take_newest();
            Some(CopiedChat {
                gid: one.gid.clone(),
                kind: one.kind,
                server: place(one.gateway)?,
                root: root(&one.root)?,
                log: one.log.clone(),
                manage: one.manage.clone(),
                peer: one.peer.clone(),
                creator: one.creator.clone(),
                number: one.number,
            })
        });
        let mut servers: Vec<_> =
            gateways.iter().map(|one| CopiedServer::of(one)).collect();
        let kept = state.kept.iter();
        let kept =
            kept.filter(|one| !super::kept::is_over(state, &one.gid));
        let kept: Vec<_> = kept
            .filter_map(|one| {
                let at =
                    servers.iter().position(|s| s.pin == one.server.pin);
                let at = at.unwrap_or_else(|| {
                    servers.push(one.server.clone());
                    servers.len() - 1
                });
                Some(CopiedChat {
                    gid: one.gid.clone(),
                    kind: one.kind,
                    server: at.try_into().ok()?,
                    root: root(&one.root)?,
                    log: one.log.clone(),
                    manage: one.manage.clone(),
                    peer: one.peer.clone(),
                    creator: one.creator.clone(),
                    number: one.number,
                })
            })
            .collect();
        let lost = state.chats.iter().filter(|chat| is_lost(chat));
        let lost = lost.filter_map(of_chat);
        // the first entry of a chat is the newest one. a profile holds
        // no more chats, and the envelope of a copy neither
        let mut seen = BTreeSet::new();
        let chats = live
            .chain(returning)
            .chain(kept)
            .chain(lost)
            .filter(|one| seen.insert(one.gid.data().to_vec()))
            .take(MAX_CHATS)
            .collect();
        Ok(Self { servers, chats, keep_old: false })
    }

    /// Seals the copy with the key of the roots: a random nonce, then
    /// the ciphertext.
    pub fn seal(&self, keys: &BackupKeys, at: u64) -> Result<SealedCopy> {
        let roots = keys.roots.as_ref();
        let roots = roots.ok_or_else(|| anyhow!("no key of the roots"))?;
        let plain = Zeroizing::new(serde_json::to_vec(self)?);
        let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
        let sealed = XChaCha20Poly1305::new(roots.bytes().into())
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload { msg: &plain, aad: &aad(&keys.id, at) },
            )
            .map_err(|_| anyhow!("seal failed"))?;
        let sealed = Blob::new([&nonce[..], &sealed].concat())?;
        Ok(SealedCopy { id: keys.id, at, sealed })
    }
}

/// Binds the ciphertext to its key ID and its time.
fn aad(id: &[u8; 8], at: u64) -> Vec<u8> {
    [LABEL, id, &at.to_be_bytes()].concat()
}

impl SealedCopy {
    /// Opens the copy with the keys of the words. The keys of a device
    /// that has no key of the roots open nothing.
    pub fn open(&self, keys: &BackupKeys) -> Result<KeyCopy, FileError> {
        let roots = keys.roots.as_ref().filter(|_| keys.id == self.id);
        let roots = roots.ok_or(FileError::OtherKey)?;
        let sealed = self.sealed.data().split_at_checked(NONCE);
        let (nonce, sealed) = sealed.ok_or(FileError::Damaged)?;
        let plain = XChaCha20Poly1305::new(roots.bytes().into())
            .decrypt(
                XNonce::from_slice(nonce),
                Payload { msg: sealed, aad: &aad(&self.id, self.at) },
            )
            .map(Zeroizing::new)
            .map_err(|_| FileError::Damaged)?;
        // the seal is good, so a later version made the copy
        serde_json::from_slice(&plain).map_err(|_| FileError::Newer)
    }
}

fn root_key(conn: &Connection, root: &MemberId) -> Option<Secret32> {
    let private = raw_private(&load_signer(conn, root).ok()?).ok()?;
    let mut key = Zeroizing::new([0; 32]);
    if private.len() != key.len() {
        return None;
    }
    key.copy_from_slice(&private);
    Some(Secret32::new(key))
}

/// Opens the JSON of a sealed copy for a test, with the public key of
/// each root as `public`.
#[cfg(feature = "test-hooks")]
pub fn open_key_copy(
    json: &[u8],
    key: &crate::backup::RecoveryKey,
) -> Result<serde_json::Value> {
    let sealed: SealedCopy = serde_json::from_slice(json)?;
    let copy = sealed.open(&key.keys())?;
    let mut value = serde_json::to_value(&copy)?;
    for (at, chat) in copy.chats.iter().enumerate() {
        value["chats"][at]["public"] =
            serde_json::to_value(chat.public_root())?;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::super::transfer::{SelfApp, EVENT_VERSION};
    use super::*;
    use crate::backup::{FileError, RecoveryKey};
    use im_wire::MAX_ENVELOPE;

    fn keys(byte: u8) -> BackupKeys {
        RecoveryKey::from_bytes([byte; 32]).keys()
    }

    /// The largest copy: full lists, and names that double in JSON.
    fn full() -> KeyCopy {
        let token = || Fixed([255; 32]);
        let server = |_| CopiedServer {
            endpoint: "a".repeat(1024),
            pin: token(),
            name: "\"".repeat(100),
            registration: Some(token()),
        };
        let chat = |_| CopiedChat {
            gid: Blob::new(vec![255; 32]).unwrap(),
            kind: GroupKind::Direct,
            server: 7,
            root: Secret32::new(Zeroizing::new([9; 32])),
            log: LogRef { log: token(), read: token(), write: token() },
            manage: Some(token()),
            peer: Some(MemberId(token())),
            creator: Some(MemberId(token())),
            number: u64::MAX,
        };
        let chats = (0..MAX_CHATS).map(chat);
        KeyCopy {
            servers: (0..8).map(server).collect(),
            chats: chats.collect(),
            keep_old: true,
        }
    }

    // The error of an open: a copy has no `Debug`.
    fn failure(copy: &SealedCopy, keys: &BackupKeys) -> Option<FileError> {
        copy.open(keys).err()
    }

    #[test]
    fn a_copy_opens_with_the_words_only() {
        let copy = full();
        let sealed = copy.seal(&keys(7), 5).unwrap();
        let open = sealed.open(&keys(7)).ok().unwrap();
        assert!(
            serde_json::to_vec(&open).unwrap()
                == serde_json::to_vec(&copy).unwrap()
        );
        assert_eq!(failure(&sealed, &keys(8)), Some(FileError::OtherKey));
        // the keys of a device that has no roots
        let device = BackupKeys { roots: None, ..keys(7) };
        assert_eq!(failure(&sealed, &device), Some(FileError::OtherKey));
        assert!(copy.seal(&device, 5).is_err());
        let damaged = Some(FileError::Damaged);
        let later = SealedCopy { at: 6, ..sealed.clone() };
        assert_eq!(failure(&later, &keys(7)), damaged);
        let bytes = sealed.sealed.data();
        for at in [0, NONCE, bytes.len() - 1] {
            let mut bad = bytes.to_vec();
            bad[at] ^= 1;
            let bad = Blob::new(bad).unwrap();
            let bad = SealedCopy { sealed: bad, ..sealed.clone() };
            assert_eq!(failure(&bad, &keys(7)), damaged, "byte {at}");
        }
        let short = Blob::new(vec![1; NONCE - 1]).unwrap();
        let short = SealedCopy { sealed: short, ..sealed };
        assert_eq!(failure(&short, &keys(7)), damaged);
    }

    #[test]
    fn another_root_changes_the_print() -> Result<()> {
        use super::super::{state::Stage, transfer::tests::primary_state};
        let [first, second] = [1, 2].map(|n| MemberId(Fixed([n; 32])));
        let mut state = primary_state(&first);
        let mut chat = Chat::new(first, Stage::Ready, 0)?;
        chat.group = Some(vec![1; 16]);
        chat.peer = Some(MemberId(Fixed([3; 32])));
        let token = || Fixed([4; 32]);
        chat.log =
            Some(LogRef { log: token(), read: token(), write: token() });
        state.chats = vec![chat];
        let print = KeyCopy::print(&state)?;
        assert!(KeyCopy::print(&state)? == print);
        state.chats[0].own = second;
        assert!(KeyCopy::print(&state)? != print);
        Ok(())
    }

    #[test]
    fn a_copy_of_a_full_profile_fits_an_event() {
        let copy = full().seal(&keys(7), u64::MAX).unwrap();
        let event = SelfApp::KeyCopy { version: EVENT_VERSION, copy };
        let size = serde_json::to_vec(&event).unwrap().len();
        // the group message around the event needs some bytes too
        assert!(size + 1024 < MAX_ENVELOPE, "{size}");
    }
}
