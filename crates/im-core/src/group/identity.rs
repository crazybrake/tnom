use crate::mls::Provider;
use anyhow::{anyhow, Result};
use im_wire::{Fixed, Token};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::{types::SignatureScheme, OpenMlsProvider};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// The identifier of a member in one chat: the signature key of that
/// chat. No other chat uses it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MemberId(pub Token);

impl Ord for MemberId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0 .0.cmp(&other.0 .0)
    }
}

impl PartialOrd for MemberId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Makes a new signer that only one chat uses, and stores it.
pub fn new_identity(
    conn: &Connection,
) -> Result<(SignatureKeyPair, CredentialWithKey, MemberId)> {
    let provider = Provider::new(conn);
    let signer = SignatureKeyPair::new(SignatureScheme::ED25519)?;
    signer.store(provider.storage())?;
    let public = signer.to_public_vec();
    let credential = CredentialWithKey {
        credential: BasicCredential::new(public.clone()).into(),
        signature_key: public.clone().into(),
    };
    let id = MemberId(Fixed(
        public.try_into().map_err(|_| anyhow!("invalid key size"))?,
    ));
    Ok((signer, credential, id))
}

pub fn load_signer(
    conn: &Connection,
    member: &MemberId,
) -> Result<SignatureKeyPair> {
    let provider = Provider::new(conn);
    SignatureKeyPair::read(
        provider.storage(),
        &member.0 .0,
        SignatureScheme::ED25519,
    )
    .ok_or_else(|| anyhow!("stored signer missing"))
}

/// Erases the signer of a member from the vault, for good.
pub fn forget_signer(conn: &Connection, member: &MemberId) -> Result<()> {
    let provider = Provider::new(conn);
    SignatureKeyPair::delete(
        provider.storage(),
        &member.0 .0,
        SignatureScheme::ED25519,
    )?;
    Ok(())
}
