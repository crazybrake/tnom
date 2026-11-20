//! The signed list of the token keys of a gateway. The gateway signs
//! it with its TLS key, so that SHA-256 of the certificate is the pin
//! and a peer cannot forge a list.

use crate::{Blob, KeyId, Token, TokenKind};
use rustls_pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use webpki::EndEntityCert;

/// The most keys in one list.
pub const MAX_LISTED_KEYS: usize = 8;
const TAG: &[u8] = b"im token key list v2\0";

/// A token key in a list, without its public key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListedKey {
    pub kind: TokenKind,
    pub id: KeyId,
    pub starts_at: u64,
    pub ends_at: u64,
    /// The VOPRF suite of the key. A list stored by an older server
    /// has none; it differs from the current keys and is replaced.
    #[serde(default)]
    pub suite: String,
}

/// The suite of the keys of this version.
pub const SUITE: &str = "ristretto255-SHA512";

/// The token keys of a gateway, signed with its TLS key. Two lists of
/// one counter with other keys prove that the gateway split its
/// users.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedKeyList {
    pub counter: u64,
    pub keys: Vec<ListedKey>,
    /// The TLS certificate (DER); its SHA-256 is the pin.
    pub certificate: Blob,
    /// ECDSA P-256 with SHA-256 over `key_list_message`, in ASN.1 DER.
    pub signature: Blob,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyListError {
    /// Too many keys, or keys out of order.
    Form,
    /// The certificate is not the one of the pin.
    Pin,
    /// The signature does not verify.
    Signature,
}

impl fmt::Display for KeyListError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Form => "the key list has an invalid form",
            Self::Pin => "the key list is not of this gateway",
            Self::Signature => "the key list signature is invalid",
        })
    }
}

impl std::error::Error for KeyListError {}

fn kind_byte(kind: TokenKind) -> u8 {
    match kind {
        TokenKind::Chat => 0,
        TokenKind::Invite => 1,
    }
}

/// The signed bytes: the tag, the pin, the counter (big-endian), the
/// count of keys, then for each key in list order its kind, its ID,
/// `starts_at`, and `ends_at` (big-endian), then the length of its
/// suite (one byte, 1 to 255 in a list that `verify` takes) and the
/// suite (UTF-8). The tag keeps the message
/// apart from a TLS signature of the same key. A count above 255 is
/// written as 255; `verify` refuses such a list before.
pub fn key_list_message(
    pin: &Token,
    counter: u64,
    keys: &[ListedKey],
) -> Vec<u8> {
    let mut message = Vec::with_capacity(TAG.len() + 41 + 68 * keys.len());
    message.extend_from_slice(TAG);
    message.extend_from_slice(&pin.0);
    message.extend_from_slice(&counter.to_be_bytes());
    message.push(u8::try_from(keys.len()).unwrap_or(u8::MAX));
    for key in keys {
        message.push(kind_byte(key.kind));
        message.extend_from_slice(&key.id.0);
        message.extend_from_slice(&key.starts_at.to_be_bytes());
        message.extend_from_slice(&key.ends_at.to_be_bytes());
        message.push(u8::try_from(key.suite.len()).unwrap_or(u8::MAX));
        message.extend_from_slice(key.suite.as_bytes());
    }
    message
}

impl SignedKeyList {
    /// Checks the form, that the certificate is the one of `pin`, and
    /// the signature. Keys must rise strictly by (kind, `starts_at`):
    /// one order, so that equal sets are equal lists.
    pub fn verify(&self, pin: &Token) -> Result<(), KeyListError> {
        let rising = self.keys.windows(2).all(|pair| {
            (kind_byte(pair[0].kind), pair[0].starts_at)
                < (kind_byte(pair[1].kind), pair[1].starts_at)
        });
        // The message writes the suite length in one byte: an empty
        // suite is no suite, and a longer one would not be exact.
        let suites = self
            .keys
            .iter()
            .all(|key| (1..=255).contains(&key.suite.len()));
        if self.keys.len() > MAX_LISTED_KEYS || !rising || !suites {
            return Err(KeyListError::Form);
        }
        let digest: [u8; 32] =
            Sha256::digest(self.certificate.data()).into();
        if digest != pin.0 {
            return Err(KeyListError::Pin);
        }
        let der = CertificateDer::from(self.certificate.data());
        let certificate = EndEntityCert::try_from(&der)
            .map_err(|_| KeyListError::Signature)?;
        let message = key_list_message(pin, self.counter, &self.keys);
        certificate
            .verify_signature(
                webpki::ring::ECDSA_P256_SHA256,
                &message,
                self.signature.data(),
            )
            .map_err(|_| KeyListError::Signature)
    }

    /// The two lists have the same keys in the same order.
    pub fn same_keys(&self, other: &Self) -> bool {
        self.keys == other.keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fixed;
    use rustls::{
        crypto::ring::sign::any_ecdsa_type,
        pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
        SignatureScheme,
    };
    use sha2::{Digest, Sha256};

    struct Identity {
        certificate: Vec<u8>,
        private_key: Vec<u8>,
    }

    fn identity() -> Identity {
        let made =
            rcgen::generate_simple_self_signed(vec!["localhost".into()])
                .unwrap();
        Identity {
            certificate: made.cert.der().to_vec(),
            private_key: made.signing_key.serialize_der(),
        }
    }

    fn pin(identity: &Identity) -> Token {
        Fixed(Sha256::digest(&identity.certificate).into())
    }

    // Signs as the server does: the rustls ring provider, P-256.
    fn sign(
        identity: &Identity,
        counter: u64,
        keys: Vec<ListedKey>,
    ) -> SignedKeyList {
        let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            identity.private_key.as_slice(),
        ));
        let signer = any_ecdsa_type(&der)
            .unwrap()
            .choose_scheme(&[SignatureScheme::ECDSA_NISTP256_SHA256])
            .unwrap();
        let message = key_list_message(&pin(identity), counter, &keys);
        SignedKeyList {
            counter,
            keys,
            certificate: Blob::new(identity.certificate.clone()).unwrap(),
            signature: Blob::new(signer.sign(&message).unwrap()).unwrap(),
        }
    }

    fn key(kind: TokenKind, starts_at: u64) -> ListedKey {
        ListedKey {
            kind,
            id: KeyId([starts_at as u8; 32]),
            starts_at,
            ends_at: starts_at + 100,
            suite: SUITE.to_string(),
        }
    }

    fn two_keys() -> Vec<ListedKey> {
        vec![key(TokenKind::Chat, 10), key(TokenKind::Invite, 10)]
    }

    #[test]
    fn a_signed_list_verifies_with_its_pin() {
        let gateway = identity();
        let list = sign(&gateway, 1, two_keys());
        assert_eq!(list.verify(&pin(&gateway)), Ok(()));
        let same = sign(&gateway, 1, two_keys());
        assert!(list.same_keys(&same));
        let other = sign(&gateway, 1, vec![key(TokenKind::Chat, 10)]);
        assert!(!list.same_keys(&other));
    }

    #[test]
    fn a_list_of_another_certificate_is_refused() {
        let (gateway, other) = (identity(), identity());
        let list = sign(&gateway, 1, two_keys());
        assert_eq!(list.verify(&pin(&other)), Err(KeyListError::Pin));
        // the certificate of the pin, with the signature of another key
        let mut swapped = list.clone();
        swapped.certificate =
            Blob::new(other.certificate.clone()).unwrap();
        assert_eq!(
            swapped.verify(&pin(&other)),
            Err(KeyListError::Signature)
        );
    }

    #[test]
    fn a_changed_key_or_counter_breaks_the_signature() {
        let gateway = identity();
        let list = sign(&gateway, 4, two_keys());
        let mut counter = list.clone();
        counter.counter = 5;
        assert_eq!(
            counter.verify(&pin(&gateway)),
            Err(KeyListError::Signature)
        );
        let mut changed = list.clone();
        changed.keys[0].ends_at += 1;
        assert_eq!(
            changed.verify(&pin(&gateway)),
            Err(KeyListError::Signature)
        );
        let mut id = list;
        id.keys[1].id = KeyId([7; 32]);
        assert_eq!(
            id.verify(&pin(&gateway)),
            Err(KeyListError::Signature)
        );
    }

    #[test]
    fn keys_out_of_order_are_refused() {
        let gateway = identity();
        let mut keys = two_keys();
        keys.reverse();
        let list = sign(&gateway, 1, keys);
        assert_eq!(list.verify(&pin(&gateway)), Err(KeyListError::Form));
        // two keys of one kind and one start are not in strict order
        let twice =
            vec![key(TokenKind::Chat, 10), key(TokenKind::Chat, 10)];
        let list = sign(&gateway, 1, twice);
        assert_eq!(list.verify(&pin(&gateway)), Err(KeyListError::Form));
    }

    #[test]
    fn more_than_eight_keys_are_refused() {
        let gateway = identity();
        let keys: Vec<_> =
            (0..9).map(|start| key(TokenKind::Chat, start)).collect();
        let list = sign(&gateway, 1, keys[..8].to_vec());
        assert_eq!(list.verify(&pin(&gateway)), Ok(()));
        let list = sign(&gateway, 1, keys);
        assert_eq!(list.verify(&pin(&gateway)), Err(KeyListError::Form));
    }

    #[test]
    fn a_key_with_an_empty_suite_is_refused() {
        let gateway = identity();
        let mut one = key(TokenKind::Chat, 10);
        one.suite = String::new();
        let list = sign(&gateway, 1, vec![one]);
        assert_eq!(list.verify(&pin(&gateway)), Err(KeyListError::Form));
    }

    #[test]
    fn a_key_with_a_long_suite_is_refused() {
        let gateway = identity();
        let mut one = key(TokenKind::Chat, 10);
        one.suite = "s".repeat(255);
        let list = sign(&gateway, 1, vec![one.clone()]);
        assert_eq!(list.verify(&pin(&gateway)), Ok(()));
        one.suite = "s".repeat(256);
        let list = sign(&gateway, 1, vec![one]);
        assert_eq!(list.verify(&pin(&gateway)), Err(KeyListError::Form));
    }

    #[test]
    fn the_message_has_the_fixed_form() {
        let pin: Token = Fixed([3; 32]);
        let one = ListedKey {
            kind: TokenKind::Chat,
            id: KeyId([5; 32]),
            starts_at: 0x0102,
            ends_at: 0x0304,
            suite: "s".to_string(),
        };
        let message = key_list_message(&pin, 0x0a0b, &[one]);
        let mut expected = b"im token key list v2\0".to_vec();
        expected.extend_from_slice(&[3; 32]);
        expected.extend_from_slice(&0x0a0bu64.to_be_bytes());
        expected.push(1);
        expected.push(0);
        expected.extend_from_slice(&[5; 32]);
        expected.extend_from_slice(&0x0102u64.to_be_bytes());
        expected.extend_from_slice(&0x0304u64.to_be_bytes());
        expected.push(1);
        expected.push(b's');
        assert_eq!(message, expected);
        assert_eq!(message.len(), 21 + 32 + 8 + 1 + 49 + 2);
        let invite = key(TokenKind::Invite, 5);
        let message = key_list_message(&pin, 0, &[invite]);
        assert_eq!(message[21 + 32 + 8 + 1], 1);
    }
}
