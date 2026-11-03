use anyhow::{anyhow, Result};
use im_core::{
    mls::Provider,
    vault::{record_get, record_put, Vault},
};
use openmls::prelude::tls_codec::Deserialize;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::OpenMlsProvider;
use rusqlite::Connection;
use std::path::Path;

pub const PASSWORD: &[u8] = b"synthetic test password";

/// One signer for each test vault, as a fixture. The product makes a new
/// signer for each chat.
pub fn load_identity(conn: &Connection) -> Result<SignatureKeyPair> {
    use openmls_traits::types::SignatureScheme;
    let provider = Provider::new(conn);
    if let Some(public) = record_get::<Vec<u8>>(conn, "test-identity")? {
        return SignatureKeyPair::read(
            provider.storage(),
            &public,
            SignatureScheme::ED25519,
        )
        .ok_or_else(|| anyhow!("stored signer missing"));
    }
    let signer = SignatureKeyPair::new(SignatureScheme::ED25519)?;
    signer.store(provider.storage())?;
    record_put(conn, "test-identity", &signer.to_public_vec())?;
    Ok(signer)
}
pub const SUITE: Ciphersuite =
    Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

pub fn credential(signer: &SignatureKeyPair) -> CredentialWithKey {
    CredentialWithKey {
        credential: BasicCredential::new(signer.to_public_vec()).into(),
        signature_key: signer.to_public_vec().into(),
    }
}

pub fn pair(root: &Path) -> Result<(Vault, Vault)> {
    let mut alice = Vault::create(&root.join("a"), PASSWORD)?;
    let mut bob = Vault::create(&root.join("b"), PASSWORD)?;
    let package = bob.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        Ok(KeyPackage::builder()
            .build(SUITE, &provider, &signer, credential(&signer))?
            .key_package()
            .clone())
    })?;
    let (group_id, welcome) = alice.transaction(|conn| {
        let provider = Provider::new(conn);
        let signer = load_identity(conn)?;
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let mut group = MlsGroup::new(
            &provider,
            &signer,
            &config,
            credential(&signer),
        )?;
        let (_, welcome, _) =
            group.add_members(&provider, &signer, &[package])?;
        group.merge_pending_commit(&provider)?;
        let id = group.group_id().as_slice().to_vec();
        record_put(conn, "group", &id)?;
        Ok((id, welcome.to_bytes()?))
    })?;
    bob.transaction(|conn| {
        let provider = Provider::new(conn);
        let message = MlsMessageIn::tls_deserialize_exact(&welcome)?;
        let MlsMessageBodyIn::Welcome(welcome) = message.extract() else {
            return Err(anyhow!("expected Welcome"));
        };
        let config = MlsGroupJoinConfig::builder()
            .sender_ratchet_configuration(SenderRatchetConfiguration::new(
                0, 0,
            ))
            .build();
        ProcessedWelcome::new_from_welcome(&provider, &config, welcome)?
            .into_staged_welcome(&provider, None)?
            .into_group(&provider)?;
        record_put(conn, "group", &group_id)?;
        Ok(())
    })?;
    Ok((alice, bob))
}

pub fn send(conn: &Connection, text: &[u8]) -> Result<Vec<u8>> {
    let ciphertext = encrypt_only(conn, text)?;
    record_put(conn, "outbox", &ciphertext)?;
    record_put(conn, "history", &String::from_utf8_lossy(text))?;
    Ok(ciphertext)
}

pub fn encrypt_only(conn: &Connection, text: &[u8]) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let signer = load_identity(conn)?;
    let id: Vec<u8> = record_get(conn, "group")?.unwrap();
    let mut group =
        MlsGroup::load(provider.storage(), &GroupId::from_slice(&id))?
            .ok_or_else(|| anyhow!("group missing"))?;
    let ciphertext =
        group.create_message(&provider, &signer, text)?.to_bytes()?;
    Ok(ciphertext)
}

pub fn mls_snapshot(conn: &Connection) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    use zeroize::Zeroizing;
    let mut query = conn.prepare(
        "SELECT group_id, data_type, group_data FROM openmls_group_data
         ORDER BY hex(group_id), data_type",
    )?;
    let rows = query.query_map([], |row| {
        Ok((
            row.get::<_, Vec<u8>>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    let mut hash = Sha256::new();
    for row in rows {
        let (id, kind, data) = row?;
        let data = Zeroizing::new(data);
        for bytes in [&id[..], kind.as_bytes(), &data[..]] {
            hash.update((bytes.len() as u64).to_be_bytes());
            hash.update(bytes);
        }
    }
    Ok(hash.finalize().into())
}

pub fn receive(conn: &Connection, ciphertext: &[u8]) -> Result<Vec<u8>> {
    let provider = Provider::new(conn);
    let id: Vec<u8> = record_get(conn, "group")?.unwrap();
    let mut group =
        MlsGroup::load(provider.storage(), &GroupId::from_slice(&id))?
            .ok_or_else(|| anyhow!("group missing"))?;
    let message = MlsMessageIn::tls_deserialize_exact(ciphertext)?;
    let processed = group.process_message(
        &provider,
        message.try_into_protocol_message()?,
    )?;
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(message) => {
            let bytes = message.into_bytes();
            record_put(conn, "received", &bytes)?;
            Ok(bytes)
        }
        _ => Err(anyhow!("expected application message")),
    }
}
