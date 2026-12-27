//! The binding of a device leaf to the root of a person. The root signs
//! the leaf key for one group, and the leaf carries the signature in
//! the leaf extension `im.device.v1`.

use super::MemberId;
use anyhow::{anyhow, bail, ensure, Result};
use ed25519_dalek::{Signature, VerifyingKey};
use im_wire::{Blob, Fixed};
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_traits::signatures::Signer;
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

/// The private-range MLS leaf extension type of `im.device.v1`.
pub const DEVICE_EXTENSION_TYPE: u16 = 0xF0A4;
/// The most leaves that one root can have in a group.
pub const MAX_DEVICES: usize = 5;
/// The most leaves in a group.
pub const MAX_LEAVES: usize = 5000;
const LINK_LABEL: &[u8] = b"im-device-link-v1";
const NUMBERED_LABEL: &[u8] = b"im-device-link-v2";

/// The proof that a root accepts a leaf in one group.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceLink {
    pub root: MemberId,
    pub signature: Blob,
    /// `None` is version 1 of the link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbered: Option<Numbered>,
}

/// What the root also signs in version 2 of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbered {
    /// The time of the link in seconds, or more (`next_number`). Two
    /// links that the root signs before the first add merges can have
    /// the same number.
    pub number: u64,
    pub kind: LinkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// One more device of the person.
    Device,
    /// The person lost all devices and comes back with this leaf.
    Return,
}

/// The wire form of a link, with its version.
#[derive(Serialize, Deserialize)]
struct WireLink {
    version: u16,
    root: MemberId,
    signature: Blob,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    number: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    kind: Option<LinkKind>,
}

/// Reads a field that is there: a null is no missing field.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl DeviceLink {
    pub(crate) fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&WireLink {
            version: if self.numbered.is_some() { 2 } else { 1 },
            root: self.root.clone(),
            signature: self.signature.clone(),
            number: self.numbered.map(|numbered| numbered.number),
            kind: self.numbered.map(|numbered| numbered.kind),
        })?)
    }

    /// Each version has its own fields; a mix is refused.
    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let wire: WireLink = serde_json::from_slice(bytes)?;
        let numbered = match (wire.version, wire.number, wire.kind) {
            (1, None, None) => None,
            (2, Some(number), Some(kind)) if reads_numbered() => {
                Some(Numbered { number, kind })
            }
            _ => bail!("invalid device link"),
        };
        Ok(Self { root: wire.root, signature: wire.signature, numbered })
    }
}

/// The bytes that the root signs for one leaf in one group, in a link
/// of version 1.
pub fn link_digest(gid: &[u8], leaf: &MemberId) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(LINK_LABEL);
    hash.update([0u8]);
    hash.update(gid);
    hash.update(leaf.0 .0);
    hash.finalize().into()
}

/// The bytes that the root signs in a link of version 2.
pub fn numbered_digest(
    gid: &[u8],
    leaf: &MemberId,
    numbered: Numbered,
) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(NUMBERED_LABEL);
    hash.update([0u8]);
    hash.update(gid);
    hash.update(leaf.0 .0);
    hash.update(numbered.number.to_be_bytes());
    hash.update([match numbered.kind {
        LinkKind::Device => 0u8,
        LinkKind::Return => 1,
    }]);
    hash.finalize().into()
}

/// A link of version 1, which each client reads.
pub fn sign_link(
    root: &SignatureKeyPair,
    gid: &[u8],
    leaf: &MemberId,
) -> Result<DeviceLink> {
    sign(root, &link_digest(gid, leaf), None)
}

/// A link of version 2. A client that does not know `return-v1`
/// refuses each commit and welcome with it.
pub fn sign_numbered(
    root: &SignatureKeyPair,
    gid: &[u8],
    leaf: &MemberId,
    numbered: Numbered,
) -> Result<DeviceLink> {
    let digest = numbered_digest(gid, leaf, numbered);
    sign(root, &digest, Some(numbered))
}

/// The link of a device: with a number version 2, else version 1.
pub fn sign_device(
    root: &SignatureKeyPair,
    gid: &[u8],
    leaf: &MemberId,
    number: Option<u64>,
) -> Result<DeviceLink> {
    match number {
        Some(number) => {
            let kind = LinkKind::Device;
            sign_numbered(root, gid, leaf, Numbered { number, kind })
        }
        None => sign_link(root, gid, leaf),
    }
}

fn sign(
    root: &SignatureKeyPair,
    digest: &[u8; 32],
    numbered: Option<Numbered>,
) -> Result<DeviceLink> {
    let key: [u8; 32] = root
        .public()
        .try_into()
        .map_err(|_| anyhow!("invalid key size"))?;
    let signature =
        root.sign(digest).map_err(|_| anyhow!("link signing failed"))?;
    Ok(DeviceLink {
        root: MemberId(Fixed(key)),
        signature: Blob::new(signature)?,
        numbered,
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
    let digest = match link.numbered {
        Some(numbered) => numbered_digest(gid, leaf, numbered),
        None => link_digest(gid, leaf),
    };
    key.verify_strict(&digest, &signature).is_ok()
}

/// The number of the next link of a person: the time `now` in seconds,
/// or one more than `present`, the highest number of the leaves of the
/// person, when the clock is not later than it.
pub fn next_number(present: u64, now: u64) -> Result<u64> {
    let next = present.checked_add(1);
    let next = next.ok_or_else(|| anyhow!("no higher link number"))?;
    Ok(next.max(now))
}

#[cfg(test)]
thread_local! {
    static ROOT_CHECKS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static OLD_LINKS: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Makes the clients of this thread read links of version 1 only and
/// name no `return-v1`, as a client of before version 2 does.
#[cfg(feature = "test-hooks")]
pub(crate) fn make_old_links(on: bool) {
    OLD_LINKS.with(|old| old.set(on));
}

/// Whether this build reads a link of version 2; false only in a test.
pub(crate) fn reads_numbered() -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if OLD_LINKS.with(std::cell::Cell::get) {
        return false;
    }
    true
}

/// The count of `link_of` calls in this thread.
#[cfg(test)]
pub fn root_checks() -> usize {
    ROOT_CHECKS.with(|count| count.get())
}

/// What the link of a leaf says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeafLink {
    pub root: MemberId,
    /// 0 for a leaf with no link or with a link of version 1.
    pub number: u64,
    /// The link has the kind `LinkKind::Return`.
    pub returns: bool,
}

/// The link of a leaf. A leaf with no link is its own root. A link
/// that does not parse, has another version, binds the leaf to itself,
/// or does not verify is an error.
pub fn link_of(leaf: &LeafNode, gid: &[u8]) -> Result<LeafLink> {
    #[cfg(test)]
    ROOT_CHECKS.with(|count| count.set(count.get() + 1));
    let key: [u8; 32] = leaf
        .signature_key()
        .as_slice()
        .try_into()
        .map_err(|_| anyhow!("invalid key size"))?;
    let own = MemberId(Fixed(key));
    let Some(found) = leaf.extensions().unknown(DEVICE_EXTENSION_TYPE)
    else {
        return Ok(LeafLink { root: own, number: 0, returns: false });
    };
    let link = DeviceLink::from_bytes(&found.0)
        .map_err(|_| anyhow!("invalid device link"))?;
    ensure!(link.root != own, "invalid device link");
    ensure!(verify_link(&link, gid, &own), "invalid device link");
    let numbered = link.numbered;
    Ok(LeafLink {
        root: link.root,
        number: numbered.map_or(0, |numbered| numbered.number),
        returns: numbered
            .is_some_and(|numbered| numbered.kind == LinkKind::Return),
    })
}

/// The root of a leaf, from its link.
pub fn root_of(leaf: &LeafNode, gid: &[u8]) -> Result<MemberId> {
    Ok(link_of(leaf, gid)?.root)
}

/// A commit that adds a leaf with a return link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Return {
    /// The person that comes back.
    pub root: MemberId,
    /// The number of the return link.
    pub number: u64,
    /// The highest number of the leaves of the root before the commit.
    pub last: u64,
    /// The old leaves of the root that stay after the commit.
    pub staying: usize,
}

/// The return in a commit: the added leaf whose link has the kind
/// `return`. The maps go from leaf to link. With more than one, it is
/// the first by leaf key, and the rule refuses the second as one more
/// added device.
pub fn return_of(
    before: &BTreeMap<MemberId, LeafLink>,
    after: &BTreeMap<MemberId, LeafLink>,
) -> Option<Return> {
    let (_, added) = after
        .iter()
        .find(|(leaf, link)| link.returns && !before.contains_key(leaf))?;
    let old = || before.iter().filter(|(_, link)| link.root == added.root);
    Some(Return {
        root: added.root.clone(),
        number: added.number,
        last: old().map(|(_, link)| link.number).max().unwrap_or(0),
        staying: old()
            .filter(|(leaf, _)| after.contains_key(leaf))
            .count(),
    })
}

/// One change of the leaves of a person, not of the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceChange {
    pub root: MemberId,
    pub added: bool,
    /// The leaf proposed its own removal.
    pub own_proposal: bool,
}

/// What a commit changes in the persons and in their leaves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    pub added: Vec<MemberId>,
    pub removed: Vec<MemberId>,
    pub leaving: Vec<MemberId>,
    pub devices: Vec<DeviceChange>,
    /// The most leaves of one root after the commit.
    pub most_devices: usize,
    /// The leaves of the group after the commit.
    pub leaves: usize,
}

/// Sorts the leaf changes of a commit into person changes and device
/// changes. The maps go from leaf to root. `proposed` holds the leaves
/// that a leaf of the same root proposed to remove (the leaf itself or
/// a sibling).
pub fn classify(
    before: &BTreeMap<MemberId, MemberId>,
    after: &BTreeMap<MemberId, MemberId>,
    proposed: &BTreeSet<MemberId>,
) -> Roster {
    let roots_before: BTreeSet<&MemberId> = before.values().collect();
    let mut kept: BTreeMap<&MemberId, usize> = BTreeMap::new();
    for root in after.values() {
        *kept.entry(root).or_default() += 1;
    }
    let mut roster = Roster {
        most_devices: kept.values().copied().max().unwrap_or(0),
        leaves: after.len(),
        ..Roster::default()
    };
    for (leaf, root) in after {
        if before.contains_key(leaf) {
            continue;
        }
        if leaf == root && !roots_before.contains(root) {
            roster.added.push(root.clone());
        } else {
            roster.devices.push(DeviceChange {
                root: root.clone(),
                added: true,
                own_proposal: false,
            });
        }
    }
    for root in &roots_before {
        if kept.contains_key(root) {
            continue;
        }
        let own = before
            .iter()
            .filter(|(_, r)| r == root)
            .all(|(leaf, _)| proposed.contains(leaf));
        let list =
            if own { &mut roster.leaving } else { &mut roster.removed };
        list.push((*root).clone());
    }
    for (leaf, root) in before {
        if after.contains_key(leaf) || !kept.contains_key(root) {
            continue;
        }
        roster.devices.push(DeviceChange {
            root: root.clone(),
            added: false,
            own_proposal: proposed.contains(leaf),
        });
    }
    roster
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
    /// `make` gets the signer and the key of the leaf.
    fn leaf_with(
        make: impl FnOnce(&SignatureKeyPair, &MemberId) -> Option<Vec<u8>>,
    ) -> (LeafNode, MemberId) {
        let (_directory, mut vault) = vault();
        let (package, id) = vault
            .transaction(|conn| {
                let (signer, credential, id) = new_identity(conn)?;
                let extensions = match make(&signer, &id) {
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
        let (leaf, id) = leaf_with(|_, _| None);
        assert_eq!(root_of(&leaf, &[1; 32]).unwrap(), id);
    }

    #[test]
    fn a_leaf_with_a_valid_link_has_the_root_of_the_link() {
        let root = root();
        let (leaf, _) = leaf_with(|_, id| {
            sign_link(&root, &[1; 32], id).unwrap().to_bytes().ok()
        });
        let expected = MemberId(Fixed(root.public().try_into().unwrap()));
        assert_eq!(root_of(&leaf, &[1; 32]).unwrap(), expected);
    }

    #[test]
    fn a_leaf_with_a_bad_link_is_an_error() {
        let root = root();
        let (leaf, _) = leaf_with(|_, id| {
            let mut link = sign_link(&root, &[1; 32], id).unwrap();
            let mut bytes = link.signature.data().to_vec();
            bytes[0] ^= 1;
            link.signature = Blob::new(bytes).unwrap();
            link.to_bytes().ok()
        });
        assert!(root_of(&leaf, &[1; 32]).is_err());
    }

    #[test]
    fn a_link_of_a_leaf_to_itself_is_an_error() {
        let (leaf, _) = leaf_with(|signer, id| {
            sign_link(signer, &[1; 32], id).unwrap().to_bytes().ok()
        });
        assert!(root_of(&leaf, &[1; 32]).is_err());
    }

    /// A leaf with a link of version 2 for the group `[1; 32]`. The
    /// wire form goes through `change`.
    fn numbered_leaf(
        root: &SignatureKeyPair,
        numbered: Numbered,
        change: impl FnOnce(&mut serde_json::Value),
    ) -> LeafNode {
        let make = |_: &SignatureKeyPair, id: &MemberId| {
            let link = sign_numbered(root, &[1; 32], id, numbered);
            let bytes = link.unwrap().to_bytes().unwrap();
            let mut wire = serde_json::from_slice(&bytes).unwrap();
            change(&mut wire);
            serde_json::to_vec(&wire).ok()
        };
        leaf_with(make).0
    }

    fn device(number: u64) -> Numbered {
        Numbered { number, kind: LinkKind::Device }
    }

    #[test]
    fn a_numbered_link_reads_back() {
        let root = root();
        let id = MemberId(Fixed(root.public().try_into().unwrap()));
        for (kind, returns) in
            [(LinkKind::Device, false), (LinkKind::Return, true)]
        {
            for number in [1, u64::MAX] {
                let numbered = Numbered { number, kind };
                let leaf = numbered_leaf(&root, numbered, |_| ());
                let found = link_of(&leaf, &[1; 32]).unwrap();
                let wanted =
                    LeafLink { root: id.clone(), number, returns };
                assert_eq!(found, wanted);
                assert_eq!(root_of(&leaf, &[1; 32]).unwrap(), id);
            }
        }
    }

    #[test]
    fn each_signed_field_is_checked() {
        let root = root();
        let read = |change: fn(&mut serde_json::Value)| {
            let leaf = numbered_leaf(&root, device(5), change);
            link_of(&leaf, &[1; 32])
        };
        assert!(read(|_| ()).is_ok());
        assert!(read(|wire| wire["number"] = 6.into()).is_err());
        assert!(read(|wire| wire["kind"] = "return".into()).is_err());
        let version_1 = |wire: &mut serde_json::Value| {
            wire["version"] = 1.into();
            let wire = wire.as_object_mut().unwrap();
            assert!(wire.remove("number").is_some());
            assert!(wire.remove("kind").is_some());
        };
        assert!(read(version_1).is_err());
        let leaf = numbered_leaf(&root, device(5), |_| ());
        assert!(link_of(&leaf, &[2; 32]).is_err(), "another group");
        let (leaf, _) = leaf_with(|_, _| {
            let link = sign_numbered(&root, &[1; 32], &id(9), device(5));
            link.unwrap().to_bytes().ok()
        });
        assert!(link_of(&leaf, &[1; 32]).is_err(), "another leaf");
    }

    #[test]
    fn a_link_of_version_1_has_number_zero() {
        let root = root();
        let (leaf, _) = leaf_with(|_, id| {
            sign_link(&root, &[1; 32], id).unwrap().to_bytes().ok()
        });
        let found = link_of(&leaf, &[1; 32]).unwrap();
        assert_eq!((found.number, found.returns), (0, false));
        let (leaf, id) = leaf_with(|_, _| None);
        let found = link_of(&leaf, &[1; 32]).unwrap();
        assert_eq!(
            found,
            LeafLink { root: id, number: 0, returns: false }
        );
    }

    #[test]
    fn a_link_has_the_form_of_its_version() {
        // the signatures are good: only the form is wrong
        let root = root();
        let read = |change: fn(&mut serde_json::Value)| {
            let (leaf, _) = leaf_with(|_, id| {
                let link = sign_link(&root, &[1; 32], id).unwrap();
                let bytes = link.to_bytes().unwrap();
                let mut wire = serde_json::from_slice(&bytes).unwrap();
                change(&mut wire);
                serde_json::to_vec(&wire).ok()
            });
            link_of(&leaf, &[1; 32])
        };
        assert!(read(|_| ()).is_ok());
        assert!(read(|wire| wire["number"] = 0.into()).is_err());
        assert!(read(|wire| wire["number"] = ().into()).is_err());
        assert!(read(|wire| wire["kind"] = "device".into()).is_err());
        assert!(read(|wire| wire["version"] = 2.into()).is_err());
        assert!(read(|wire| wire["version"] = 3.into()).is_err());
        let read = |change: fn(&mut serde_json::Value)| {
            let leaf = numbered_leaf(&root, device(0), change);
            link_of(&leaf, &[1; 32])
        };
        assert!(read(|_| ()).is_ok());
        assert!(read(|wire| wire["number"] = ().into()).is_err());
        assert!(read(|wire| wire["kind"] = "other".into()).is_err());
        assert!(read(|wire| wire["version"] = 1.into()).is_err());
        assert!(read(|wire| wire["version"] = 3.into()).is_err());
    }

    #[test]
    fn the_next_number_is_always_higher() {
        assert_eq!(next_number(0, 100).unwrap(), 100);
        assert_eq!(next_number(99, 100).unwrap(), 100);
        assert_eq!(next_number(100, 100).unwrap(), 101);
        assert_eq!(next_number(500, 100).unwrap(), 501);
        assert!(next_number(u64::MAX, 100).is_err());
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

    #[test]
    fn the_digest_of_version_2_is_fixed() {
        // printf 'im-device-link-v2\0' + 32 x 0x00 + 32 x 0x01
        // + 00 00 00 00 00 00 01 02 + 01 | shasum -a 256
        let numbered = Numbered { number: 0x0102, kind: LinkKind::Return };
        assert_eq!(
            hex::encode(numbered_digest(&[0; 32], &id(1), numbered)),
            concat!(
                "58eeea78005b7feebb8f45ae0880f579",
                "187a3e92c0e4c6de61d6fd43eb309475"
            )
        );
    }

    fn map(pairs: &[(u8, u8)]) -> BTreeMap<MemberId, MemberId> {
        pairs.iter().map(|(l, r)| (id(*l), id(*r))).collect()
    }

    fn set(leaves: &[u8]) -> BTreeSet<MemberId> {
        leaves.iter().map(|l| id(*l)).collect()
    }

    fn links(
        leaves: &[(u8, u8, u64, bool)],
    ) -> BTreeMap<MemberId, LeafLink> {
        let link =
            |&(leaf, root, number, returns): &(u8, u8, u64, bool)| {
                (id(leaf), LeafLink { root: id(root), number, returns })
            };
        leaves.iter().map(link).collect()
    }

    #[test]
    fn a_return_is_the_added_leaf_with_the_mark() {
        let before =
            links(&[(1, 1, 0, false), (2, 2, 0, false), (3, 2, 7, true)]);
        let mut after = before.clone();
        // a mark that is in the tree already is no return
        assert_eq!(return_of(&before, &after), None);
        after.extend(links(&[(4, 2, 8, false)]));
        assert_eq!(return_of(&before, &after), None);
        after.extend(links(&[(5, 2, 9, true)]));
        after.remove(&id(3));
        let found = return_of(&before, &after);
        let wanted =
            Return { root: id(2), number: 9, last: 7, staying: 1 };
        assert_eq!(found, Some(wanted));
        let after = links(&[(1, 1, 0, false), (6, 9, 9, true)]);
        let wanted =
            Return { root: id(9), number: 9, last: 0, staying: 0 };
        assert_eq!(return_of(&before, &after), Some(wanted));
    }

    #[test]
    fn a_new_root_is_a_new_person() {
        let roster =
            classify(&map(&[(1, 1)]), &map(&[(1, 1), (2, 2)]), &set(&[]));
        assert_eq!(roster.added, vec![id(2)]);
        assert!(roster.devices.is_empty());
    }

    #[test]
    fn a_new_leaf_of_a_known_root_is_a_device() {
        let roster =
            classify(&map(&[(1, 1)]), &map(&[(1, 1), (3, 1)]), &set(&[]));
        assert!(roster.added.is_empty());
        assert_eq!(
            roster.devices,
            vec![DeviceChange {
                root: id(1),
                added: true,
                own_proposal: false
            }]
        );
    }

    #[test]
    fn all_leaves_gone_by_commit_is_a_removal() {
        let roster = classify(
            &map(&[(1, 1), (2, 2), (3, 2)]),
            &map(&[(1, 1)]),
            &set(&[]),
        );
        assert_eq!(roster.removed, vec![id(2)]);
        assert!(roster.leaving.is_empty());
        assert!(roster.devices.is_empty());
    }

    #[test]
    fn all_leaves_gone_by_own_proposals_is_leaving() {
        let roster = classify(
            &map(&[(1, 1), (2, 2), (3, 2)]),
            &map(&[(1, 1)]),
            &set(&[2, 3]),
        );
        assert_eq!(roster.leaving, vec![id(2)]);
        assert!(roster.removed.is_empty());
        assert!(roster.devices.is_empty());
    }

    #[test]
    fn one_of_two_leaves_gone_is_a_device_change() {
        let roster =
            classify(&map(&[(1, 1), (2, 1)]), &map(&[(1, 1)]), &set(&[2]));
        assert!(roster.removed.is_empty());
        assert_eq!(
            roster.devices,
            vec![DeviceChange {
                root: id(1),
                added: false,
                own_proposal: true
            }]
        );
    }

    #[test]
    fn counts_are_after_the_commit() {
        let after = map(&[(1, 1), (2, 1), (3, 1), (4, 4)]);
        let roster = classify(&map(&[(1, 1)]), &after, &set(&[]));
        assert_eq!((roster.most_devices, roster.leaves), (3, 4));
    }
}
