//! The move of the history of each chat to an own device (stage 3c).
//! The primary uploads the history in parts to a transfer log of the
//! server; the parts are sealed with a key that goes only in the self
//! group, so the server sees ciphertext only.

use super::gateway::GatewayId;
use super::state::History;
use super::Client;
use crate::group::LogRef;
use anyhow::{anyhow, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use im_wire::{Blob, LogKind, Token};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The most bytes of the plain JSON of one part.
pub(super) const PART_BYTES: usize = 120 * 1024;
/// The start of the associated data of a part; the part number follows.
const PART_LABEL: &[u8] = b"tnom-history-v1";
const NONCE: usize = 24;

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

#[cfg(feature = "test-hooks")]
impl Client {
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
