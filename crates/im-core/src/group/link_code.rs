//! The code that links a new device, the sealed request of that
//! device, and the short string that a user compares on both devices.

use super::contact::{NewerCode, UnsupportedCode};
use super::{extension::valid_device_name, LogRef, MemberId};
use crate::codes::{
    check_magic, code_family, plain_family, CodeAge, CodeFamily,
    LINK_MAGICS,
};
use anyhow::{anyhow, ensure, Result};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use im_wire::{Fixed, LogId, Token, MAX_JOIN_REQUEST};
use openmls_rust_crypto::RustCrypto;
use openmls_traits::{
    crypto::OpenMlsCrypto,
    types::{
        HpkeAeadType, HpkeCiphertext, HpkeConfig, HpkeKdfType, HpkeKemType,
    },
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tls_codec::{Deserialize as _, Serialize as _};
use zeroize::Zeroizing;

pub const LINK_LIFETIME: u64 = 10 * 60;
const MAGIC: &[u8; 8] = LINK_MAGICS[0];
const MAX_ENDPOINT: usize = 1024;
/// The most bytes of the JSON list of gateway grants in a reply.
const MAX_GRANTS: usize = 64 * 1024;
const NONCE: usize = 24;
const KEY_LABEL: &[u8] = b"im-link-request-v1\0";
const SAS_LABEL: &[u8] = b"im-link-sas-v1\0";
const REPLY_LABEL: &[u8] = b"im-link-reply-v1\0";
const CLOCK_SKEW: u64 = 300;
const REPLY_INFO: &[u8] = b"im-link-reply-v2";
const GRANT_INFO: &[u8] = b"im-access-grant-v1";
/// The most bytes of a sealed grant: the HPKE form of one right.
pub const MAX_GRANT: usize = 2048;
const REPLY_HPKE: HpkeConfig = HpkeConfig(
    HpkeKemType::DhKem25519,
    HpkeKdfType::HkdfSha256,
    HpkeAeadType::ChaCha20Poly1305,
);

/// A fresh HPKE key pair for one link: the private key stays on D2,
/// the public key goes in the request and in the SAS.
pub fn new_reply_key() -> Result<(Token, Token)> {
    let ikm = Zeroizing::new(crate::vault::random_bytes::<32>()?);
    let pair = RustCrypto::default()
        .derive_hpke_keypair(REPLY_HPKE, ikm.as_slice())
        .map_err(|_| anyhow!("link key generation failed"))?;
    let private = Fixed(
        (*pair.private)
            .try_into()
            .map_err(|_| anyhow!("invalid link key"))?,
    );
    let public = Fixed(
        pair.public
            .as_slice()
            .try_into()
            .map_err(|_| anyhow!("invalid link key"))?,
    );
    Ok((private, public))
}

/// The code that D1 shows and D2 reads to start a link.
pub struct LinkCode {
    pub endpoint: String,
    pub pin: Token,
    pub join_box: LogId,
    pub write: Token,
    pub secret: Zeroizing<[u8; 32]>,
    pub expires_at: u64,
    /// The self group leaf of D1; the SAS and the welcome check use it.
    pub primary: MemberId,
}

fn invalid() -> anyhow::Error {
    anyhow!("invalid link code")
}

/// A link code that is valid but out of its lifetime.
#[derive(Debug)]
pub struct ExpiredLink;

impl std::fmt::Display for ExpiredLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("expired link code")
    }
}

impl std::error::Error for ExpiredLink {}

/// True if the text is a code of the link family (`IMLNK`), by its
/// magic only: in the envelope with any number, or an old plain code.
/// `LinkCode::decode` then tells an older or a newer code. No expiry,
/// no decode.
pub fn is_link_code(text: &str) -> bool {
    code_family(text) == Some(CodeFamily::Link)
}

impl LinkCode {
    /// Seals the code with a fresh salt.
    pub fn encode(&self) -> Result<Zeroizing<String>> {
        im_wire::envelope::seal(&self.body()?)
    }

    /// Seals the code with a given salt: the same code and salt give
    /// the same text, so that an open code shows as one text.
    pub fn encode_with_salt(
        &self,
        salt: &[u8; im_wire::envelope::SALT],
    ) -> Result<Zeroizing<String>> {
        im_wire::envelope::seal_with_salt(&self.body()?, salt)
    }

    /// The body in the envelope: the magic first.
    fn body(&self) -> Result<Zeroizing<Vec<u8>>> {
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
        bytes.extend_from_slice(&self.primary.0 .0);
        bytes.extend_from_slice(
            &(self.endpoint.len() as u16).to_be_bytes(),
        );
        bytes.extend_from_slice(self.endpoint.as_bytes());
        Ok(bytes)
    }

    /// Accepts only the canonical form, so that one code has one text,
    /// and only a code that is not expired. An old plain link code (the
    /// form before the envelope) gives `UnsupportedCode`.
    pub fn decode(text: &str, now: u64) -> Result<Self> {
        let Some(bytes) = im_wire::envelope::open(text) else {
            return Err(match plain_family(text) {
                Some(CodeFamily::Link) => UnsupportedCode.into(),
                _ => invalid(),
            });
        };
        let mut input = bytes.as_slice();
        let mut take = |length: usize| -> Result<&[u8]> {
            ensure!(input.len() >= length, "invalid link code");
            let (head, tail) = input.split_at(length);
            input = tail;
            Ok(head)
        };
        let magic = take(8)?;
        match check_magic(magic, &LINK_MAGICS) {
            Err(CodeAge::Newer) => return Err(NewerCode.into()),
            Err(CodeAge::Older) => return Err(UnsupportedCode.into()),
            _ => {}
        }
        ensure!(magic == MAGIC, "invalid link code");
        let expires_at = u64::from_be_bytes(take(8)?.try_into()?);
        let pin = Fixed(take(32)?.try_into()?);
        let join_box = Fixed(take(32)?.try_into()?);
        let write = Fixed(take(32)?.try_into()?);
        let secret = Zeroizing::new(take(32)?.try_into()?);
        let primary = MemberId(Fixed(take(32)?.try_into()?));
        let length = u16::from_be_bytes(take(2)?.try_into()?) as usize;
        ensure!((1..=MAX_ENDPOINT).contains(&length), "invalid link code");
        let endpoint = std::str::from_utf8(take(length)?)
            .map_err(|_| invalid())?
            .to_owned();
        ensure!(input.is_empty(), "invalid link code");
        ensure!(
            expires_at > now
                && expires_at <= now + LINK_LIFETIME + CLOCK_SKEW,
            ExpiredLink
        );
        Ok(Self {
            endpoint,
            pin,
            join_box,
            write,
            secret,
            expires_at,
            primary,
        })
    }
}

/// What D2 posts to the join box: its self group key package and its
/// name. D1 answers in the answer slot of the post.
#[derive(Serialize, Deserialize)]
pub struct LinkRequest {
    pub version: u16,
    /// The self group key package of D2.
    pub key_package: Vec<u8>,
    pub name: String,
    /// The HPKE public key of D2 for this link; D1 seals the reply
    /// to it, so the code alone cannot open the reply.
    pub reply_key: Token,
}

fn cipher(secret: &[u8; 32]) -> XChaCha20Poly1305 {
    labeled_cipher(KEY_LABEL, secret)
}

fn labeled_cipher(label: &[u8], secret: &[u8; 32]) -> XChaCha20Poly1305 {
    let mut hash = Sha256::new();
    hash.update(label);
    hash.update(secret);
    let key = Zeroizing::new(<[u8; 32]>::from(hash.finalize()));
    XChaCha20Poly1305::new(key.as_slice().into())
}

/// Encrypts a link request. Only a holder of the code can make one.
pub fn seal_link_request(
    secret: &[u8; 32],
    request: &LinkRequest,
) -> Result<Vec<u8>> {
    ensure!(valid_device_name(&request.name), "invalid device name");
    let plaintext = Zeroizing::new(serde_json::to_vec(request)?);
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = cipher(secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|_| anyhow!("request encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    ensure!(sealed.len() <= MAX_JOIN_REQUEST, "link request too large");
    Ok(sealed)
}

pub fn open_link_request(
    secret: &[u8; 32],
    bytes: &[u8],
) -> Result<LinkRequest> {
    ensure!(
        bytes.len() > NONCE && bytes.len() <= MAX_JOIN_REQUEST,
        "invalid link request"
    );
    let (nonce, ciphertext) = bytes.split_at(NONCE);
    let plaintext = Zeroizing::new(
        cipher(secret)
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| anyhow!("invalid link request"))?,
    );
    let request: LinkRequest = serde_json::from_slice(&plaintext)
        .map_err(|_| anyhow!("invalid link request"))?;
    ensure!(
        request.version == LINK_REQUEST_VERSION
            && valid_device_name(&request.name),
        "invalid link request"
    );
    Ok(request)
}

/// The version of a link request that this build writes and reads.
pub const LINK_REQUEST_VERSION: u16 = 1;
/// The version of a gateway grant that this build writes and reads.
pub const GRANT_VERSION: u16 = 1;

fn grant_version() -> u16 {
    GRANT_VERSION
}

/// A gateway of the profile, given to a device that links or that is
/// linked. It holds secrets, so it has no `Debug`.
#[derive(Clone, Serialize, Deserialize)]
pub struct GatewayGrant {
    /// A grant of an older profile has no version: it is version 1.
    #[serde(default = "grant_version")]
    pub version: u16,
    pub endpoint: String,
    pub pin: Token,
    pub name: String,
    /// The secret of the registration of the profile on the gateway.
    #[serde(default)]
    pub registration: Option<Token>,
    /// The enrollment secret of the gateway.
    #[serde(default)]
    pub enrollment: Option<Token>,
}

/// What D1 puts in the reply log of D2: the self log, the gateways of
/// the profile with their secrets, and the welcome. The first gateway
/// is the first entry. No chat token is in a reply: each device
/// issues its own. Only a holder of the code can read the secrets.
pub struct LinkReply {
    pub log: LogRef,
    pub gateways: Vec<GatewayGrant>,
    pub welcome: Vec<u8>,
}

/// Seals the reply to the HPKE key of D2 (bound to its leaf), then
/// with the link secret. The plain text is the three tokens of the
/// self log, the length of the list of grants (4 bytes, big-endian),
/// the JSON of the list, and the welcome.
pub fn seal_link_reply(
    secret: &[u8; 32],
    reply: &LinkReply,
    to: &Token,
    device: &MemberId,
) -> Result<Vec<u8>> {
    ensure!(!reply.gateways.is_empty(), "link reply has no gateway");
    let grants = Zeroizing::new(serde_json::to_vec(&reply.gateways)?);
    ensure!(grants.len() <= MAX_GRANTS, "too many gateways for a link");
    let mut plaintext = Zeroizing::new(Vec::with_capacity(
        100 + grants.len() + reply.welcome.len(),
    ));
    plaintext.extend_from_slice(&reply.log.log.0);
    plaintext.extend_from_slice(&reply.log.read.0);
    plaintext.extend_from_slice(&reply.log.write.0);
    plaintext.extend_from_slice(&(grants.len() as u32).to_be_bytes());
    plaintext.extend_from_slice(&grants);
    plaintext.extend_from_slice(&reply.welcome);
    seal_plain(secret, &plaintext, to, device)
}

/// The two layers of a reply: HPKE to the key of D2, then the secret
/// of the link.
fn seal_plain(
    secret: &[u8; 32],
    plaintext: &[u8],
    to: &Token,
    device: &MemberId,
) -> Result<Vec<u8>> {
    let inner = RustCrypto::default()
        .hpke_seal(REPLY_HPKE, &to.0, REPLY_INFO, &device.0 .0, plaintext)
        .map_err(|_| anyhow!("reply encryption failed"))?
        .tls_serialize_detached()?;
    let plaintext = Zeroizing::new(inner);
    let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
    let ciphertext = labeled_cipher(REPLY_LABEL, secret)
        .encrypt(XNonce::from_slice(&nonce), plaintext.as_slice())
        .map_err(|_| anyhow!("reply encryption failed"))?;
    let mut sealed = nonce.to_vec();
    sealed.extend_from_slice(&ciphertext);
    Ok(sealed)
}

pub fn open_link_reply(
    secret: &[u8; 32],
    bytes: &[u8],
    key: &Token,
    device: &MemberId,
) -> Result<LinkReply> {
    ensure!(bytes.len() > NONCE, "invalid link reply");
    let (nonce, ciphertext) = bytes.split_at(NONCE);
    let plaintext = Zeroizing::new(
        labeled_cipher(REPLY_LABEL, secret)
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| anyhow!("invalid link reply"))?,
    );
    let inner =
        HpkeCiphertext::tls_deserialize_exact(plaintext.as_slice())
            .map_err(|_| anyhow!("invalid link reply"))?;
    let plaintext = Zeroizing::new(
        RustCrypto::default()
            .hpke_open(
                REPLY_HPKE,
                &inner,
                &key.0,
                REPLY_INFO,
                &device.0 .0,
            )
            .map_err(|_| anyhow!("invalid link reply"))?,
    );
    ensure!(plaintext.len() >= 100, "invalid link reply");
    let fixed = |at: usize| -> Result<Fixed<32>> {
        Ok(Fixed(plaintext[at..at + 32].try_into()?))
    };
    let length =
        u32::from_be_bytes(plaintext[96..100].try_into()?) as usize;
    ensure!(
        length <= MAX_GRANTS && plaintext.len() >= 100 + length,
        "invalid link reply"
    );
    let gateways: Vec<GatewayGrant> =
        serde_json::from_slice(&plaintext[100..100 + length])
            .map_err(|_| anyhow!("invalid link reply"))?;
    ensure!(
        !gateways.is_empty()
            && gateways.iter().all(|grant| grant.version == GRANT_VERSION),
        "invalid link reply"
    );
    Ok(LinkReply {
        log: LogRef {
            log: fixed(0)?,
            read: fixed(32)?,
            write: fixed(64)?,
        },
        gateways,
        welcome: plaintext[100 + length..].to_vec(),
    })
}

/// Seals the plain text of an access grant with HPKE to the one-time
/// key of an ask, bound to the leaf of the asking device.
pub fn seal_grant(
    plaintext: &[u8],
    to: &Token,
    asker: &MemberId,
) -> Result<Vec<u8>> {
    let sealed = RustCrypto::default()
        .hpke_seal(REPLY_HPKE, &to.0, GRANT_INFO, &asker.0 .0, plaintext)
        .map_err(|_| anyhow!("grant encryption failed"))?
        .tls_serialize_detached()?;
    ensure!(sealed.len() <= MAX_GRANT, "grant too large");
    Ok(sealed)
}

/// Opens a grant with the private key of the ask on the asking device
/// `asker`. Another key or another leaf gives an error.
pub fn open_grant(
    bytes: &[u8],
    key: &[u8; 32],
    asker: &MemberId,
) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(bytes.len() <= MAX_GRANT, "invalid grant");
    let sealed = HpkeCiphertext::tls_deserialize_exact(bytes)
        .map_err(|_| anyhow!("invalid grant"))?;
    Ok(Zeroizing::new(
        RustCrypto::default()
            .hpke_open(REPLY_HPKE, &sealed, key, GRANT_INFO, &asker.0 .0)
            .map_err(|_| anyhow!("invalid grant"))?,
    ))
}

/// 6 digits as "123 456". Both devices show it for a visual compare.
pub fn sas(
    secret: &[u8; 32],
    primary: &MemberId,
    device: &MemberId,
    reply_key: &Token,
) -> String {
    let mut hash = Sha256::new();
    hash.update(SAS_LABEL);
    hash.update(secret);
    hash.update(primary.0 .0);
    hash.update(device.0 .0);
    hash.update(reply_key.0);
    let digest = hash.finalize();
    let number =
        u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
            % 1_000_000;
    format!("{:03} {:03}", number / 1000, number % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::contact::{ContactCode, UnsupportedCode};

    fn code() -> LinkCode {
        LinkCode {
            endpoint: "127.0.0.1:7000".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 1_000 + LINK_LIFETIME,
            primary: MemberId(Fixed([5; 32])),
        }
    }

    fn request(name: &str) -> LinkRequest {
        LinkRequest {
            version: LINK_REQUEST_VERSION,
            key_package: vec![9; 40],
            name: name.into(),
            reply_key: Fixed([10; 32]),
        }
    }

    #[test]
    fn a_link_request_of_another_version_is_refused() {
        let mut other = request("Phone");
        other.version = 2;
        let sealed = seal_link_request(&[4; 32], &other).unwrap();
        assert!(open_link_request(&[4; 32], &sealed).is_err());
    }

    #[test]
    fn a_gateway_grant_of_another_version_is_refused() {
        let mut other = grant(1, true, false);
        other.version = 2;
        let (private, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        let sealed =
            seal_link_reply(&[4; 32], &reply(vec![other]), &public, &leaf)
                .unwrap();
        assert!(
            open_link_reply(&[4; 32], &sealed, &private, &leaf).is_err()
        );
    }

    #[test]
    fn a_link_code_round_trips() {
        let text = code().encode().unwrap();
        assert!(is_link_code(&text));
        let back = LinkCode::decode(&text, 1_000).unwrap();
        assert_eq!(back.endpoint, "127.0.0.1:7000");
        assert_eq!(back.pin, Fixed([1; 32]));
        assert_eq!(back.join_box, Fixed([2; 32]));
        assert_eq!(back.write, Fixed([3; 32]));
        assert_eq!(*back.secret, [4; 32]);
        assert_eq!(back.expires_at, 1_000 + LINK_LIFETIME);
        assert_eq!(back.primary, MemberId(Fixed([5; 32])));
        assert!(!is_link_code("tnom:abc"));
        assert!(!is_link_code("hello"));
    }

    #[test]
    fn a_link_code_has_one_text() {
        let mut one = code();
        // 416 bytes in the envelope: the last character has spare bits.
        one.endpoint = "127.0.0.1:70".into();
        let text = one.encode().unwrap();
        // The last character carries unused bits: change them.
        let mut other = text.to_string();
        let last = other.pop().unwrap();
        let alt = if last == 'A' { 'B' } else { 'A' };
        other.push(alt);
        assert!(LinkCode::decode(&other, 1_000).is_err());
        assert!(LinkCode::decode(&format!("{}=", text.as_str()), 1_000)
            .is_err());
    }

    #[test]
    fn an_expired_link_code_fails() {
        let text = code().encode().unwrap();
        let at = code().expires_at;
        assert!(LinkCode::decode(&text, at - 1).is_ok());
        let late = LinkCode::decode(&text, at + 1).err().unwrap();
        assert!(late.is::<ExpiredLink>());
        // Too far in the future: not a code of this lifetime.
        assert!(LinkCode::decode(&text, 0).is_err());
    }

    #[test]
    fn a_link_request_opens_only_with_its_secret() {
        let sealed =
            seal_link_request(&[4; 32], &request("Phone")).unwrap();
        let back = open_link_request(&[4; 32], &sealed).unwrap();
        assert_eq!(back.name, "Phone");
        assert_eq!(back.key_package, vec![9; 40]);
        assert!(open_link_request(&[5; 32], &sealed).is_err());
    }

    fn grant(
        pin: u8,
        registration: bool,
        enrollment: bool,
    ) -> GatewayGrant {
        GatewayGrant {
            version: GRANT_VERSION,
            endpoint: format!("gw{pin}.test:7443"),
            pin: Fixed([pin; 32]),
            name: format!("gw{pin}.test"),
            registration: registration.then(|| Fixed([pin + 1; 32])),
            enrollment: enrollment.then(|| Fixed([pin + 2; 32])),
        }
    }

    fn reply(gateways: Vec<GatewayGrant>) -> LinkReply {
        LinkReply {
            log: LogRef {
                log: Fixed([6; 32]),
                read: Fixed([7; 32]),
                write: Fixed([8; 32]),
            },
            gateways,
            welcome: vec![3; 50],
        }
    }

    #[test]
    fn a_link_reply_opens_only_with_its_secret() {
        let reply = reply(vec![grant(20, false, true)]);
        let (private, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        let sealed =
            seal_link_reply(&[4; 32], &reply, &public, &leaf).unwrap();
        let back =
            open_link_reply(&[4; 32], &sealed, &private, &leaf).unwrap();
        assert_eq!(back.log.read, Fixed([7; 32]));
        assert_eq!(back.log.write, Fixed([8; 32]));
        assert_eq!(back.gateways[0].enrollment, Some(Fixed([22; 32])));
        assert_eq!(back.welcome, vec![3; 50]);
        assert!(
            open_link_reply(&[5; 32], &sealed, &private, &leaf).is_err()
        );
        // The code holder has the link secret but not the HPKE key,
        // and the reply is bound to the leaf of D2.
        let (other, _) = new_reply_key().unwrap();
        assert!(open_link_reply(&[4; 32], &sealed, &other, &leaf).is_err());
        let wrong = MemberId(Fixed([12; 32]));
        assert!(
            open_link_reply(&[4; 32], &sealed, &private, &wrong).is_err()
        );
        // A request key does not open a reply.
        assert!(open_link_request(&[4; 32], &sealed).is_err());
    }

    #[test]
    fn a_link_reply_carries_the_gateways() {
        let gateways = vec![
            grant(20, true, true),
            grant(30, true, false),
            grant(40, false, true),
        ];
        let (private, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        let sealed =
            seal_link_reply(&[4; 32], &reply(gateways), &public, &leaf)
                .unwrap();
        let back =
            open_link_reply(&[4; 32], &sealed, &private, &leaf).unwrap();
        // the order stays: the first entry is the first gateway
        let pins: Vec<u8> =
            back.gateways.iter().map(|g| g.pin.0[0]).collect();
        assert_eq!(pins, [20, 30, 40]);
        let first = &back.gateways[0];
        assert_eq!(first.endpoint, "gw20.test:7443");
        assert_eq!(first.name, "gw20.test");
        assert_eq!(first.registration, Some(Fixed([21; 32])));
        assert_eq!(first.enrollment, Some(Fixed([22; 32])));
        assert_eq!(back.gateways[1].enrollment, None);
        assert_eq!(back.gateways[2].registration, None);
        // the welcome follows the list
        assert_eq!(back.welcome, vec![3; 50]);
        assert_eq!(back.log.log, Fixed([6; 32]));
    }

    #[test]
    fn a_link_reply_with_too_many_grants_is_refused() {
        let gateways =
            (0..400).map(|i| grant((i % 200) as u8, true, true));
        let too_big = reply(gateways.collect());
        let (_, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        assert!(
            seal_link_reply(&[4; 32], &too_big, &public, &leaf).is_err()
        );
        // a reply with no gateway has no first gateway
        let none = reply(Vec::new());
        assert!(seal_link_reply(&[4; 32], &none, &public, &leaf).is_err());
    }

    /// The sealed text of a plain text that `seal_link_reply` would
    /// never make.
    fn sealed_raw(plaintext: &[u8]) -> (Vec<u8>, Token, MemberId) {
        let (private, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        let sealed =
            seal_plain(&[4; 32], plaintext, &public, &leaf).unwrap();
        (sealed, private, leaf)
    }

    fn opens(plaintext: &[u8]) -> bool {
        let (sealed, private, leaf) = sealed_raw(plaintext);
        open_link_reply(&[4; 32], &sealed, &private, &leaf).is_ok()
    }

    /// Three tokens, the length of the grants, the grants, the welcome.
    fn plain(length: u32, grants: &[u8], welcome: &[u8]) -> Vec<u8> {
        let mut plain = vec![1; 96];
        plain.extend_from_slice(&length.to_be_bytes());
        plain.extend_from_slice(grants);
        plain.extend_from_slice(welcome);
        plain
    }

    #[test]
    fn a_damaged_link_reply_is_refused() {
        let good =
            serde_json::to_vec(&vec![grant(20, true, true)]).unwrap();
        let length = good.len() as u32;
        assert!(opens(&plain(length, &good, b"welcome")));
        // an empty welcome opens here; the join of the group refuses it
        assert!(opens(&plain(length, &good, b"")));
        // too short for the fixed part
        assert!(!opens(&[1; 99]));
        // a length longer than the text
        assert!(!opens(&plain(length + 1, &good, b"")));
        // a length over the limit
        let mut padded = good.clone();
        padded.resize(MAX_GRANTS + 1, b' ');
        let big = padded.len() as u32;
        assert!(!opens(&plain(big, &padded, b"")));
        // grants that are not a list of grants
        assert!(!opens(&plain(2, b"{}", b"welcome")));
        assert!(!opens(&plain(4, b"nope", b"welcome")));
        // an empty list has no first gateway
        assert!(!opens(&plain(2, b"[]", b"welcome")));
        // bytes that are too short, or damaged
        let (private, public) = new_reply_key().unwrap();
        let leaf = MemberId(Fixed([11; 32]));
        let sealed = seal_link_reply(
            &[4; 32],
            &reply(vec![grant(20, true, true)]),
            &public,
            &leaf,
        )
        .unwrap();
        assert!(open_link_reply(&[4; 32], &sealed[..24], &private, &leaf)
            .is_err());
        let mut damaged = sealed.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 1;
        assert!(
            open_link_reply(&[4; 32], &damaged, &private, &leaf).is_err()
        );
    }

    #[test]
    fn a_bad_device_name_is_refused() {
        assert!(seal_link_request(&[4; 32], &request("")).is_err());
        assert!(seal_link_request(&[4; 32], &request("a\nb")).is_err());
    }

    #[test]
    fn the_sas_is_fixed() {
        let a = MemberId(Fixed([1; 32]));
        let b = MemberId(Fixed([2; 32]));
        let mut hash = Sha256::new();
        hash.update(b"im-link-sas-v1\0");
        hash.update([4u8; 32]);
        hash.update([1u8; 32]);
        hash.update([2u8; 32]);
        hash.update([13u8; 32]);
        let d = hash.finalize();
        let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
        let key = Fixed([13; 32]);
        let text = sas(&[4; 32], &a, &b, &key);
        assert_eq!(text, format!("{:03} {:03}", n / 1000, n % 1000));
        assert_eq!(text.len(), 7);
        assert_eq!(text, sas(&[4; 32], &a, &b, &key));
        assert_eq!(text, FIXED_SAS);
    }

    const FIXED_SAS: &str = "325 581";

    #[test]
    fn the_sas_changes_with_each_key() {
        let a = MemberId(Fixed([1; 32]));
        let b = MemberId(Fixed([2; 32]));
        let c = MemberId(Fixed([3; 32]));
        let key = Fixed([13; 32]);
        let base = sas(&[4; 32], &a, &b, &key);
        assert_ne!(base, sas(&[5; 32], &a, &b, &key));
        assert_ne!(base, sas(&[4; 32], &c, &b, &key));
        assert_ne!(base, sas(&[4; 32], &a, &c, &key));
        assert_ne!(base, sas(&[4; 32], &a, &b, &Fixed([14; 32])));
    }

    /// The plain form before the envelope.
    fn plain_code(bytes: &[u8]) -> String {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        format!("tnom:{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    fn sealed(bytes: &[u8]) -> String {
        im_wire::envelope::seal(bytes).unwrap().to_string()
    }

    /// The body of today, with another magic.
    fn body(magic: &[u8; 8]) -> Vec<u8> {
        let text = code().encode().unwrap();
        let mut bytes = im_wire::envelope::open(&text).unwrap().to_vec();
        bytes[..8].copy_from_slice(magic);
        bytes
    }

    #[test]
    fn a_link_code_round_trips_in_the_envelope() {
        let text = code().encode().unwrap();
        let bytes = im_wire::envelope::open(&text).unwrap();
        assert_eq!(&bytes[..8], b"IMLNK005");
        // The layout after the magic is that of IMLNK004.
        assert_eq!(bytes.len(), 8 + 8 + 32 * 5 + 2 + 14);
        let wrapped = format!(" {}\n{} ", &text[..40], &text[40..]);
        let back = LinkCode::decode(&wrapped, 1_000).unwrap();
        assert_eq!(back.primary, MemberId(Fixed([5; 32])));
        assert!(is_link_code(&text));
        // The plain form of today's layout is from an older version.
        let old = plain_code(&body(b"IMLNK004"));
        assert!(is_link_code(&old));
        let error = LinkCode::decode(&old, 1_000).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
    }

    #[test]
    fn an_old_link_code_is_invalid() {
        let mut bytes = vec![];
        bytes.extend_from_slice(b"IMLNK001");
        bytes.extend_from_slice(&(1_000 + LINK_LIFETIME).to_be_bytes());
        bytes.extend_from_slice(&[7; 32 * 5]);
        bytes.extend_from_slice(&5u16.to_be_bytes());
        bytes.extend_from_slice(b"a:700");
        let text = plain_code(&bytes);
        // Of the link family, so that the guard keeps it out of a chat.
        assert!(is_link_code(&text));
        let error = LinkCode::decode(&text, 1_000).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
        let error = ContactCode::read(&text).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
    }

    #[test]
    fn an_imlnk009_code_is_from_a_newer_version() {
        let text = sealed(&body(b"IMLNK009"));
        assert!(is_link_code(&text));
        let error = LinkCode::decode(&text, 1_000).err().unwrap();
        assert!(error.downcast_ref::<NewerCode>().is_some());
        // An older magic in the envelope is older.
        let text = sealed(&body(b"IMLNK004"));
        let error = LinkCode::decode(&text, 1_000).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
    }

    #[test]
    fn a_contact_reader_calls_a_higher_link_magic_newer() {
        let text = sealed(&body(b"IMLNK009"));
        let error = ContactCode::read(&text).err().unwrap();
        assert!(error.downcast_ref::<NewerCode>().is_some());
    }

    #[test]
    fn a_contact_code_reader_refuses_a_link_code() {
        let text = code().encode().unwrap();
        let err = ContactCode::read(&text).err().unwrap();
        assert!(err
            .downcast_ref::<super::super::contact::DeviceLinkCode>()
            .is_some());
    }

    #[test]
    fn a_chat_code_is_no_link_code() {
        let mut bytes = body(b"IMINV008");
        bytes.truncate(40);
        let text = sealed(&bytes);
        assert!(!is_link_code(&text));
        assert!(LinkCode::decode(&text, 1_000).is_err());
        assert!(!is_link_code(&plain_code(&bytes)));
        assert!(!is_link_code("tnom:abc"));
    }

    #[test]
    fn an_imlnk003_code_is_older() {
        let mut bytes = vec![];
        bytes.extend_from_slice(b"IMLNK003");
        bytes.extend_from_slice(&(1_000 + LINK_LIFETIME).to_be_bytes());
        bytes.extend_from_slice(&[7; 32 * 7]);
        bytes.extend_from_slice(&5u16.to_be_bytes());
        bytes.extend_from_slice(b"a:700");
        let text = plain_code(&bytes);
        let error = LinkCode::decode(&text, 1_000).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
    }

    #[test]
    fn an_imlnk002_code_is_refused_as_unsupported() {
        let mut bytes = vec![];
        bytes.extend_from_slice(b"IMLNK002");
        bytes.extend_from_slice(&(1_000 + LINK_LIFETIME).to_be_bytes());
        bytes.extend_from_slice(&[7; 32 * 6]);
        bytes.extend_from_slice(&5u16.to_be_bytes());
        bytes.extend_from_slice(b"a:700");
        let text = plain_code(&bytes);
        let error = LinkCode::decode(&text, 1_000).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
        let error = ContactCode::read(&text).err().unwrap();
        assert!(error.downcast_ref::<UnsupportedCode>().is_some());
    }
}
