//! The binding of a device leaf to the root of a person. The root signs
//! the leaf key for one group, and the leaf carries the signature in
//! the leaf extension `im.device.v1`.

use super::MemberId;
use anyhow::{anyhow, ensure, Result};
use ed25519_dalek::{Signature, VerifyingKey};
use im_wire::{Blob, Fixed};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::signatures::Signer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The private-range MLS leaf extension type of `im.device.v1`.
pub const DEVICE_EXTENSION_TYPE: u16 = 0xF0A4;
/// The most leaves that one root can have in a group.
pub const MAX_DEVICES: usize = 5;
/// The most leaves in a group.
pub const MAX_LEAVES: usize = 5000;
const DEVICE_VERSION: u16 = 1;
const LINK_LABEL: &[u8] = b"im-device-link-v1";

/// The proof that a root accepts a leaf in one group.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceLink {
    pub root: MemberId,
    pub signature: Blob,
}

/// The wire form of a link, with its version.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireLink {
    version: u16,
    root: MemberId,
    signature: Blob,
}

impl DeviceLink {
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&WireLink {
            version: DEVICE_VERSION,
            root: self.root.clone(),
            signature: self.signature.clone(),
        })?)
    }
}

/// The bytes that the root signs for one leaf in one group.
pub fn link_digest(gid: &[u8], leaf: &MemberId) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(LINK_LABEL);
    hash.update([0u8]);
    hash.update(gid);
    hash.update(leaf.0 .0);
    hash.finalize().into()
}

pub fn sign_link(
    root: &SignatureKeyPair,
    gid: &[u8],
    leaf: &MemberId,
) -> Result<DeviceLink> {
    let key: [u8; 32] = root
        .public()
        .try_into()
        .map_err(|_| anyhow!("invalid key size"))?;
    let signature = root
        .sign(&link_digest(gid, leaf))
        .map_err(|_| anyhow!("link signing failed"))?;
    Ok(DeviceLink {
        root: MemberId(Fixed(key)),
        signature: Blob::new(signature)?,
    })
}

pub fn verify_link(
    link: &DeviceLink,
    gid: &[u8],
    leaf: &MemberId,
) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(&link.root.0 .0) else {
        return false;
    };
    let Ok(signature) = Signature::from_slice(link.signature.data())
    else {
        return false;
    };
    key.verify_strict(&link_digest(gid, leaf), &signature).is_ok()
}

/// The root of a leaf: the leaf key when the leaf has no link, else the
/// root of a valid link. A link that does not parse, has another
/// version, binds the leaf to itself, or does not verify is an error.
pub fn root_of(leaf: &LeafNode, gid: &[u8]) -> Result<MemberId> {
    let key: [u8; 32] = leaf
        .signature_key()
        .as_slice()
        .try_into()
        .map_err(|_| anyhow!("invalid key size"))?;
    let own = MemberId(Fixed(key));
    let Some(found) = leaf.extensions().unknown(DEVICE_EXTENSION_TYPE)
    else {
        return Ok(own);
    };
    let wire: WireLink = serde_json::from_slice(&found.0)
        .map_err(|_| anyhow!("invalid device link"))?;
    ensure!(wire.version == DEVICE_VERSION, "invalid device link");
    let link = DeviceLink { root: wire.root, signature: wire.signature };
    ensure!(link.root != own, "invalid device link");
    ensure!(verify_link(&link, gid, &own), "invalid device link");
    Ok(link.root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chat_crypto::key_package, group::new_identity, vault::Vault,
    };

    const PASSWORD: &[u8] = b"synthetic device link password";

    fn vault() -> (tempfile::TempDir, Vault) {
        let directory = tempfile::tempdir().unwrap();
        let vault =
            Vault::create(&directory.path().join("v"), PASSWORD).unwrap();
        (directory, vault)
    }

    fn root() -> SignatureKeyPair {
        let (_directory, mut vault) = vault();
        vault.transaction(|conn| Ok(new_identity(conn)?.0)).unwrap()
    }

    /// A leaf whose extension bytes come from `make`, with its key.
    fn leaf_with(
        make: impl FnOnce(&MemberId) -> Option<Vec<u8>>,
    ) -> (LeafNode, MemberId) {
        let (_directory, mut vault) = vault();
        let (package, id) = vault
            .transaction(|conn| {
                let (signer, credential, id) = new_identity(conn)?;
                let extensions = match make(&id) {
                    Some(bytes) => {
                        Extensions::from_vec(vec![Extension::Unknown(
                            DEVICE_EXTENSION_TYPE,
                            UnknownExtension(bytes),
                        )])
                        .unwrap()
                    }
                    None => Extensions::empty(),
                };
                let package =
                    key_package(conn, &signer, credential, extensions)?;
                Ok((package, id))
            })
            .unwrap();
        (package.leaf_node().clone(), id)
    }

    fn id(byte: u8) -> MemberId {
        MemberId(Fixed([byte; 32]))
    }

    #[test]
    fn a_link_verifies_for_its_group_and_leaf() {
        let link = sign_link(&root(), &[1; 32], &id(9)).unwrap();
        assert!(verify_link(&link, &[1; 32], &id(9)));
    }

    #[test]
    fn a_link_from_another_group_fails() {
        let link = sign_link(&root(), &[1; 32], &id(9)).unwrap();
        assert!(!verify_link(&link, &[2; 32], &id(9)));
    }

    #[test]
    fn a_link_over_another_leaf_fails() {
        let link = sign_link(&root(), &[1; 32], &id(9)).unwrap();
        assert!(!verify_link(&link, &[1; 32], &id(8)));
    }

    #[test]
    fn a_leaf_without_a_link_is_its_own_root() {
        let (leaf, id) = leaf_with(|_| None);
        assert_eq!(root_of(&leaf, &[1; 32]).unwrap(), id);
    }

    #[test]
    fn a_leaf_with_a_valid_link_has_the_root_of_the_link() {
        let root = root();
        let (leaf, _) = leaf_with(|id| {
            sign_link(&root, &[1; 32], id).unwrap().to_bytes().ok()
        });
        let expected = MemberId(Fixed(root.public().try_into().unwrap()));
        assert_eq!(root_of(&leaf, &[1; 32]).unwrap(), expected);
    }

    #[test]
    fn a_leaf_with_a_bad_link_is_an_error() {
        let root = root();
        let (leaf, _) = leaf_with(|id| {
            let mut link = sign_link(&root, &[1; 32], id).unwrap();
            let mut bytes = link.signature.data().to_vec();
            bytes[0] ^= 1;
            link.signature = Blob::new(bytes).unwrap();
            link.to_bytes().ok()
        });
        assert!(root_of(&leaf, &[1; 32]).is_err());
    }

    #[test]
    fn a_link_of_another_version_is_an_error() {
        let root = root();
        let (leaf, _) = leaf_with(|id| {
            let link = sign_link(&root, &[1; 32], id).unwrap();
            let wire = WireLink {
                version: 2,
                root: link.root,
                signature: link.signature,
            };
            serde_json::to_vec(&wire).ok()
        });
        assert!(root_of(&leaf, &[1; 32]).is_err());
    }

    #[test]
    fn the_digest_is_fixed() {
        // printf 'im-device-link-v1\0' + 32 x 0x00 + 32 x 0x01 | shasum
        assert_eq!(
            hex::encode(link_digest(&[0; 32], &id(1))),
            concat!(
                "e9440cdb3caae351367e42adfa220b3a",
                "74936f44d2c6c3c8620b0811ca346356"
            )
        );
    }
}
