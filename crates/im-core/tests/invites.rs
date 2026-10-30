use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_core::{
    identity::load_identity,
    invite::{Invitation, InviteFields},
    mls::Provider,
    vault::{record_put, Vault},
};
use im_wire::Fixed;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{
    crypto::OpenMlsCrypto, signatures::Signer, types::SignatureScheme,
};
use tls_codec::Serialize;

const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn fixture() -> Result<(tempfile::TempDir, SignatureKeyPair, InviteFields)>
{
    fixture_with(SUITE, None, 7200)
}

fn fixture_with(
    suite: Ciphersuite,
    credential_identity: Option<Vec<u8>>,
    lifetime: u64,
) -> Result<(tempfile::TempDir, SignatureKeyPair, InviteFields)> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("profile");
    let mut vault = Vault::create(&path, b"synthetic invite password")?;
    vault.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        let identity =
            credential_identity.unwrap_or_else(|| signer.to_public_vec());
        let credential = CredentialWithKey {
            credential: BasicCredential::new(identity).into(),
            signature_key: signer.to_public_vec().into(),
        };
        let bundle = KeyPackage::builder()
            .key_package_lifetime(Lifetime::new(lifetime))
            .build(suite, &provider, &signer, credential)?;
        let package = bundle.key_package().tls_serialize_detached()?;
        record_put(conn, "test-key-package", &package)
    })?;
    drop(vault);
    let mut vault = Vault::open(&path, b"synthetic invite password")?;
    let signer = vault.transaction(load_identity)?;
    let key_package: Vec<u8> = vault.get("test-key-package")?.unwrap();
    let now = now();
    let fields = InviteFields {
        id: Fixed([1; 32]),
        issued_at: now,
        expires_at: now + 3600,
        endpoint: "localhost:7443".into(),
        pin: Fixed([2; 32]),
        queue: Fixed([3; 16]),
        write: Fixed([4; 32]),
        key_package,
    };
    Ok((dir, signer, fields))
}

fn unsigned(fields: &InviteFields, signer: &SignatureKeyPair) -> Vec<u8> {
    let mut bytes = b"IMINV001".to_vec();
    bytes.extend_from_slice(&fields.id.0);
    bytes.extend_from_slice(&fields.issued_at.to_be_bytes());
    bytes.extend_from_slice(&fields.expires_at.to_be_bytes());
    bytes.extend_from_slice(signer.public());
    bytes.extend_from_slice(&(fields.endpoint.len() as u16).to_be_bytes());
    bytes.extend_from_slice(fields.endpoint.as_bytes());
    bytes.extend_from_slice(&fields.pin.0);
    bytes.extend_from_slice(&fields.queue.0);
    bytes.extend_from_slice(&fields.write.0);
    bytes.extend_from_slice(
        &(fields.key_package.len() as u32).to_be_bytes(),
    );
    bytes.extend_from_slice(&fields.key_package);
    bytes
}

fn signed(fields: &InviteFields, signer: &SignatureKeyPair) -> String {
    let mut bytes = unsigned(fields, signer);
    let signature = signer.sign(&bytes).unwrap();
    bytes.extend_from_slice(&signature);
    format!("im1:{}", URL_SAFE_NO_PAD.encode(bytes))
}

#[test]
fn real_persisted_package_roundtrips_exact_signed_binary() -> Result<()> {
    let (_dir, signer, fields) = fixture()?;
    let expected = unsigned(&fields, &signer);
    let package = fields.key_package.clone();
    let invitation = Invitation::issue(fields, &signer)?;
    let text = invitation.encode()?;
    let bytes = URL_SAFE_NO_PAD.decode(&text[4..])?;
    assert!(bytes[..bytes.len() - 64] == expected);
    openmls_rust_crypto::RustCrypto::default().verify_signature(
        SignatureScheme::ED25519,
        &expected,
        signer.public(),
        &bytes[bytes.len() - 64..],
    )?;
    let decoded = Invitation::decode(&text, now())?;
    assert_eq!(decoded.identity.0.as_slice(), signer.public());
    assert_eq!(decoded.fields.endpoint, "localhost:7443");
    assert_eq!(decoded.fields.write, Fixed([4; 32]));
    assert!(decoded.fields.key_package == package);
    assert!(decoded.key_package()?.tls_serialize_detached()? == package);
    assert!(decoded.encode()? == text);
    Ok(())
}

#[test]
fn changing_any_signed_region_or_signature_is_rejected() -> Result<()> {
    let (_dir, signer, fields) = fixture()?;
    let text = Invitation::issue(fields, &signer)?.encode()?;
    let original = URL_SAFE_NO_PAD.decode(&text[4..])?;
    for index in [0, 8, 40, 48, 56, 90, 103, original.len() - 1] {
        let mut bytes = original.clone();
        bytes[index] ^= 1;
        let changed = format!("im1:{}", URL_SAFE_NO_PAD.encode(bytes));
        assert!(Invitation::decode(&changed, now()).is_err());
    }
    Ok(())
}

#[test]
fn trailing_bytes_truncation_padding_and_non_ascii_fail() -> Result<()> {
    let (_dir, signer, fields) = fixture()?;
    let text = Invitation::issue(fields, &signer)?.encode()?;
    let original = URL_SAFE_NO_PAD.decode(&text[4..])?;
    for cut in [0, 7, 40, 90, original.len() - 1] {
        let text =
            format!("im1:{}", URL_SAFE_NO_PAD.encode(&original[..cut]));
        assert!(Invitation::decode(&text, now()).is_err());
    }
    let mut trailing = original;
    trailing.push(0);
    let trailing = format!("im1:{}", URL_SAFE_NO_PAD.encode(trailing));
    for invalid in [
        trailing,
        format!("{text}="),
        format!("{text}\n"),
        format!("im1:{}", "a".repeat(65533)),
        "im1:é".into(),
        text.replacen("im1:", "im2:", 1),
    ] {
        assert!(Invitation::decode(&invalid, now()).is_err());
    }
    Ok(())
}

#[test]
fn expiry_ranges_and_future_skew_are_enforced() -> Result<()> {
    let (_dir, signer, fields) = fixture_with(SUITE, None, 172800)?;
    let current = now();
    let text = signed(&fields, &signer);
    assert!(Invitation::decode(&text, fields.expires_at).is_err());
    let mut maximum = fields.clone();
    maximum.expires_at = maximum.issued_at + 86400;
    Invitation::decode(&signed(&maximum, &signer), current)?;
    let mut future = fields.clone();
    future.issued_at = current + 300;
    future.expires_at = current + 3600;
    Invitation::decode(&signed(&future, &signer), current)?;
    future.issued_at = current + 301;
    assert!(
        Invitation::decode(&signed(&future, &signer), current).is_err()
    );
    for (issued_at, expires_at) in [
        (current, current),
        (current + 10, current),
        (current, current + 86401),
        (current, u64::MAX),
    ] {
        let mut changed = fields.clone();
        changed.issued_at = issued_at;
        changed.expires_at = expires_at;
        assert!(Invitation::decode(&signed(&changed, &signer), current)
            .is_err());
        assert!(Invitation::issue(changed, &signer).is_err());
    }
    Ok(())
}

#[test]
fn endpoint_and_key_package_bounds_are_checked() -> Result<()> {
    let (_dir, signer, fields) = fixture()?;
    for endpoint in [String::new(), "a".repeat(1025)] {
        let mut changed = fields.clone();
        changed.endpoint = endpoint;
        assert!(
            Invitation::decode(&signed(&changed, &signer), now()).is_err()
        );
        assert!(Invitation::issue(changed, &signer).is_err());
    }
    for key_package in [vec![], vec![0; 16385]] {
        let mut changed = fields.clone();
        changed.key_package = key_package;
        assert!(
            Invitation::decode(&signed(&changed, &signer), now()).is_err()
        );
        assert!(Invitation::issue(changed, &signer).is_err());
    }
    let mut changed = fields;
    changed.endpoint = "a".repeat(1024);
    let text = Invitation::issue(changed, &signer)?.encode()?;
    Invitation::decode(&text, now())?;
    Ok(())
}

#[test]
fn valid_signature_cannot_bind_another_identity_key_package() -> Result<()>
{
    let (_dir, signer, fields) = fixture()?;
    Invitation::issue(fields.clone(), &signer)?;
    let other = SignatureKeyPair::new(SignatureScheme::ED25519)?;
    assert!(Invitation::decode(&signed(&fields, &other), now()).is_err());
    assert!(Invitation::issue(fields, &other).is_err());
    Ok(())
}

#[test]
fn basic_credential_identity_must_match_signature_key() -> Result<()> {
    let (_dir, signer, fields) =
        fixture_with(SUITE, Some(vec![7; 32]), 7200)?;
    assert!(Invitation::decode(&signed(&fields, &signer), now()).is_err());
    assert!(Invitation::issue(fields, &signer).is_err());
    Ok(())
}

#[test]
fn wrong_suite_and_key_package_trailing_data_are_rejected() -> Result<()> {
    let other_suite =
        Ciphersuite::MLS_128_DHKEMX25519_CHACHA20POLY1305_SHA256_Ed25519;
    let (_dir, signer, fields) = fixture_with(other_suite, None, 7200)?;
    assert!(Invitation::decode(&signed(&fields, &signer), now()).is_err());
    assert!(Invitation::issue(fields, &signer).is_err());
    let (_dir, signer, mut fields) = fixture()?;
    fields.key_package.push(0);
    assert!(Invitation::decode(&signed(&fields, &signer), now()).is_err());
    assert!(Invitation::issue(fields, &signer).is_err());
    Ok(())
}

#[test]
fn invitation_cannot_outlive_real_key_package() -> Result<()> {
    let (_dir, signer, fields) = fixture_with(SUITE, None, 120)?;
    assert!(Invitation::decode(&signed(&fields, &signer), now()).is_err());
    assert!(Invitation::issue(fields, &signer).is_err());
    Ok(())
}

#[test]
fn valid_outer_signature_does_not_hide_invalid_key_package_signature(
) -> Result<()> {
    let (_dir, signer, mut fields) = fixture()?;
    Invitation::issue(fields.clone(), &signer)?;
    let last = fields.key_package.len() - 1;
    fields.key_package[last] ^= 1;
    assert!(Invitation::decode(&signed(&fields, &signer), now()).is_err());
    assert!(Invitation::issue(fields, &signer).is_err());
    Ok(())
}

#[test]
fn noncanonical_base64_unused_bits_are_rejected() -> Result<()> {
    let (_dir, signer, mut fields) = fixture()?;
    while (unsigned(&fields, &signer).len() + 64).is_multiple_of(3) {
        fields.endpoint.push('a');
    }
    let text = Invitation::issue(fields, &signer)?.encode()?;
    let alphabet = concat!(
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "abcdefghijklmnopqrstuvwxyz0123456789-_"
    )
    .as_bytes();
    let mut bytes = text.into_bytes();
    let last = bytes.len() - 1;
    let position =
        alphabet.iter().position(|b| *b == bytes[last]).unwrap();
    bytes[last] = alphabet[position ^ 1];
    let changed = String::from_utf8(bytes)?;
    assert!(Invitation::decode(&changed, now()).is_err());
    Ok(())
}
