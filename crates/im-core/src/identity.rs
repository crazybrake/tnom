use crate::{
    mls::Provider,
    vault::{record_get, record_put},
};
use anyhow::{anyhow, ensure, Result};
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{types::SignatureScheme, OpenMlsProvider};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

pub fn load_identity(conn: &Connection) -> Result<SignatureKeyPair> {
    let provider = Provider::new(conn);
    let scheme = SignatureScheme::ED25519;
    if let Some(public) = record_get::<Vec<u8>>(conn, "identity-public")? {
        ensure!(public.len() == 32, "invalid stored identity");
        return SignatureKeyPair::read(
            provider.storage(),
            &public,
            scheme,
        )
        .ok_or_else(|| anyhow!("stored signer missing"));
    }
    let signer = SignatureKeyPair::new(scheme)?;
    signer.store(provider.storage())?;
    record_put(conn, "identity-public", &signer.to_public_vec())?;
    Ok(signer)
}

pub fn verification_code(
    local: &[u8; 32],
    peer: &[u8; 32],
) -> Result<String> {
    ensure!(local != peer, "identical peer keys are invalid");
    let (first, second) =
        if local < peer { (local, peer) } else { (peer, local) };
    let mut hash = Sha256::new();
    hash.update(b"im-peer-verification-v1\0");
    hash.update(first);
    hash.update(second);
    let value = hex::encode(hash.finalize());
    Ok(value
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" "))
}
