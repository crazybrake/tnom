use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_wire::{Fixed, QueueId, Token};
use openmls::prelude::{
    BasicCredential, Ciphersuite, CredentialType, KeyPackage,
    KeyPackageIn, ProtocolVersion,
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::RustCrypto;
use openmls_traits::{
    crypto::OpenMlsCrypto, signatures::Signer, types::SignatureScheme,
};
use std::time::{SystemTime, UNIX_EPOCH};
use tls_codec::Deserialize;
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"IMINV001";
const MAX_INPUT: usize = 65536;
const MAX_ENDPOINT: usize = 1024;
const MAX_PACKAGE: usize = 16384;
const MAX_LIFETIME: u64 = 24 * 60 * 60;
const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

#[derive(Clone)]
pub struct InviteFields {
    pub id: Token,
    pub issued_at: u64,
    pub expires_at: u64,
    pub endpoint: String,
    pub pin: Token,
    pub queue: QueueId,
    pub write: Token,
    pub key_package: Vec<u8>,
}

#[derive(Clone)]
pub struct Invitation {
    pub fields: InviteFields,
    pub identity: Token,
    signature: [u8; 64],
}

fn invalid() -> anyhow::Error {
    anyhow!("invalid invitation")
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid())?
        .as_secs())
}

impl Invitation {
    pub fn issue(
        fields: InviteFields,
        signer: &SignatureKeyPair,
    ) -> Result<Self> {
        ensure!(
            signer.signature_scheme() == SignatureScheme::ED25519,
            "invalid invitation"
        );
        let identity =
            Fixed(signer.public().try_into().map_err(|_| invalid())?);
        let mut invitation = Self { fields, identity, signature: [0; 64] };
        let unsigned = invitation.unsigned()?;
        let signature = signer.sign(&unsigned).map_err(|_| invalid())?;
        invitation.signature =
            signature.try_into().map_err(|_| invalid())?;
        invitation.validate(now()?)?;
        Ok(invitation)
    }

    pub fn encode(&self) -> Result<String> {
        self.validate(now()?)?;
        let mut bytes = self.unsigned()?;
        bytes.extend_from_slice(&self.signature);
        let encoded = Zeroizing::new(URL_SAFE_NO_PAD.encode(&*bytes));
        let text = format!("im1:{}", encoded.as_str());
        ensure!(text.len() <= MAX_INPUT, "invalid invitation");
        Ok(text)
    }

    pub fn decode(text: &str, now: u64) -> Result<Self> {
        ensure!(
            text.len() <= MAX_INPUT && text.is_ascii(),
            "invalid invitation"
        );
        let encoded = text.strip_prefix("im1:").ok_or_else(invalid)?;
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD.decode(encoded).map_err(|_| invalid())?,
        );
        let canonical = Zeroizing::new(URL_SAFE_NO_PAD.encode(&*bytes));
        ensure!(canonical.as_str() == encoded, "invalid invitation");
        let mut input = Input { bytes: &bytes, offset: 0 };
        ensure!(input.take(8)? == MAGIC, "invalid invitation");
        let id = Fixed(input.fixed()?);
        let issued_at = u64::from_be_bytes(input.fixed()?);
        let expires_at = u64::from_be_bytes(input.fixed()?);
        let identity = Fixed(input.fixed()?);
        let endpoint_len = u16::from_be_bytes(input.fixed()?) as usize;
        ensure!(
            (1..=MAX_ENDPOINT).contains(&endpoint_len),
            "invalid invitation"
        );
        let endpoint = std::str::from_utf8(input.take(endpoint_len)?)
            .map_err(|_| invalid())?
            .to_owned();
        let pin = Fixed(input.fixed()?);
        let queue = Fixed(input.fixed()?);
        let write = Fixed(input.fixed()?);
        let package_len = u32::from_be_bytes(input.fixed()?) as usize;
        ensure!(
            (1..=MAX_PACKAGE).contains(&package_len),
            "invalid invitation"
        );
        let key_package = input.take(package_len)?.to_vec();
        let signature = input.fixed()?;
        ensure!(input.offset == bytes.len(), "invalid invitation");
        let fields = InviteFields {
            id,
            issued_at,
            expires_at,
            endpoint,
            pin,
            queue,
            write,
            key_package,
        };
        let invitation = Self { fields, identity, signature };
        invitation.validate(now)?;
        Ok(invitation)
    }

    pub fn key_package(&self) -> Result<KeyPackage> {
        self.validate(now()?)
    }

    fn unsigned(&self) -> Result<Zeroizing<Vec<u8>>> {
        let fields = &self.fields;
        ensure!(
            (1..=MAX_ENDPOINT).contains(&fields.endpoint.len()),
            "invalid invitation"
        );
        ensure!(
            (1..=MAX_PACKAGE).contains(&fields.key_package.len()),
            "invalid invitation"
        );
        let mut bytes = Zeroizing::new(Vec::with_capacity(
            238 + fields.endpoint.len() + fields.key_package.len(),
        ));
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&fields.id.0);
        bytes.extend_from_slice(&fields.issued_at.to_be_bytes());
        bytes.extend_from_slice(&fields.expires_at.to_be_bytes());
        bytes.extend_from_slice(&self.identity.0);
        bytes.extend_from_slice(
            &(fields.endpoint.len() as u16).to_be_bytes(),
        );
        bytes.extend_from_slice(fields.endpoint.as_bytes());
        bytes.extend_from_slice(&fields.pin.0);
        bytes.extend_from_slice(&fields.queue.0);
        bytes.extend_from_slice(&fields.write.0);
        bytes.extend_from_slice(
            &(fields.key_package.len() as u32).to_be_bytes(),
        );
        bytes.extend_from_slice(&fields.key_package);
        Ok(bytes)
    }

    fn validate(&self, now: u64) -> Result<KeyPackage> {
        let fields = &self.fields;
        ensure!(
            fields.issued_at < fields.expires_at
                && fields.expires_at > now
                && fields.issued_at <= now.saturating_add(300)
                && fields.expires_at - fields.issued_at <= MAX_LIFETIME,
            "invalid invitation"
        );
        let crypto = RustCrypto::default();
        let unsigned = self.unsigned()?;
        crypto
            .verify_signature(
                SignatureScheme::ED25519,
                &unsigned,
                &self.identity.0,
                &self.signature,
            )
            .map_err(|_| invalid())?;
        let package =
            KeyPackageIn::tls_deserialize_exact(&fields.key_package)
                .map_err(|_| invalid())?
                .validate(&crypto, ProtocolVersion::Mls10)
                .map_err(|_| invalid())?;
        ensure!(package.ciphersuite() == SUITE, "invalid invitation");
        let leaf = package.leaf_node();
        ensure!(
            leaf.credential().credential_type() == CredentialType::Basic,
            "invalid invitation"
        );
        let credential =
            BasicCredential::try_from(leaf.credential().clone())
                .map_err(|_| invalid())?;
        ensure!(
            credential.identity() == self.identity.0
                && leaf.signature_key().as_slice() == self.identity.0,
            "invalid invitation"
        );
        let lifetime = package.life_time();
        ensure!(
            lifetime.has_acceptable_range()
                && lifetime.not_before() <= now
                && lifetime.not_after() > now
                && fields.expires_at <= lifetime.not_after(),
            "invalid invitation"
        );
        Ok(package)
    }
}

struct Input<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Input<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self.offset.checked_add(length).ok_or_else(invalid)?;
        let bytes =
            self.bytes.get(self.offset..end).ok_or_else(invalid)?;
        self.offset = end;
        Ok(bytes)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.take(N)?.try_into().map_err(|_| invalid())
    }
}
