use super::device::{DeviceLink, DEVICE_EXTENSION_TYPE};
use super::MemberId;
use crate::client::unsafe_display_char;
use anyhow::{anyhow, ensure, Result};
use im_wire::{LogId, Token};
use openmls::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The private-range MLS extension type of `im.group.v2`.
pub const EXTENSION_TYPE: u16 = 0xF0A2;
const VERSION: u16 = 2;
/// The limit of a title and of a note, in UTF-8 bytes.
pub const MAX_TITLE: usize = 64;
/// The private-range MLS leaf extension type of `im.member.v1`.
pub const MEMBER_EXTENSION_TYPE: u16 = 0xF0A3;
// Version two remains reserved for the experimental revisioned writer.
const MEMBER_VERSION: u16 = 1;
/// The limit of an own name and an alias, in UTF-8 bytes: a full name in
/// Cyrillic, at two bytes a letter, fits.
pub const MAX_OWN_NAME: usize = 128;
/// The limit of a device name, in UTF-8 bytes.
pub const MAX_DEVICE_NAME: usize = 32;

/// A name readable by deployed clients, with optional device ordering.
/// Another person cannot rewrite this leaf and drop its revision.
#[derive(Serialize, Deserialize)]
struct MemberInfo {
    version: u16,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKind {
    Direct,
    Group,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Member,
    Reader,
}

/// A set of rights as bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rights(pub u8);

impl Rights {
    pub const SEND: u8 = 1;
    pub const INVITE: u8 = 2;
    pub const REMOVE: u8 = 4;
    pub const DELETE: u8 = 8;
    pub const GRANT: u8 = 16;
    pub const EDIT: u8 = 32;
    pub const ALL: u8 = 63;
    pub const ADMIN_DEFAULT: u8 = Self::SEND
        | Self::INVITE
        | Self::REMOVE
        | Self::DELETE
        | Self::EDIT;

    pub fn has(self, right: u8) -> bool {
        self.0 & right == right
    }

    pub fn contains(self, other: Rights) -> bool {
        self.0 & other.0 == other.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteKind {
    Once,
    Link,
}

/// An invitation in the group state.
/// A new field raises the version: a member writes it back, and an
/// older client would drop an unknown field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteRecord {
    pub id: Token,
    pub kind: InviteKind,
    pub uses_left: u32,
    pub expires_at: u64,
    pub approval: bool,
    pub join_box: LogId,
    pub creator: MemberId,
}

/// Group data that only members know. MLS commits change it, so each
/// member has the same value.
/// A new field raises the version: a member writes it back, and an
/// older client would drop an unknown field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupState {
    pub version: u16,
    pub kind: GroupKind,
    pub log: LogId,
    pub read: Token,
    pub write: Option<Token>,
    pub title: String,
    pub admin_rights: Rights,
    pub members_invite: bool,
    pub roles: BTreeMap<MemberId, Role>,
    pub invites: Vec<InviteRecord>,
}

/// A title shows on each screen of each member, so it must be short and
/// hold no control characters.
pub fn valid_title(title: &str) -> bool {
    valid_text(title, MAX_TITLE)
}

fn valid_text(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.len() <= max
        && !text.chars().any(unsafe_display_char)
}

impl GroupState {
    pub fn direct(log: LogId, read: Token, write: Token) -> Self {
        Self {
            version: VERSION,
            kind: GroupKind::Direct,
            log,
            read,
            write: Some(write),
            title: String::new(),
            admin_rights: Rights(Rights::ADMIN_DEFAULT),
            members_invite: false,
            roles: BTreeMap::new(),
            invites: Vec::new(),
        }
    }

    pub fn group(
        log: LogId,
        read: Token,
        title: &str,
        owner: MemberId,
    ) -> Result<Self> {
        ensure!(valid_title(title), "invalid group title");
        Ok(Self {
            version: VERSION,
            kind: GroupKind::Group,
            log,
            read,
            write: None,
            title: title.trim().to_owned(),
            admin_rights: Rights(Rights::ADMIN_DEFAULT),
            members_invite: false,
            roles: BTreeMap::from([(owner, Role::Owner)]),
            invites: Vec::new(),
        })
    }

    /// Checks a state from another member: a group has a valid title, one
    /// owner, no write token, and at most 1000 members.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == VERSION, "invalid group state");
        if self.kind == GroupKind::Group {
            let owners =
                self.roles.values().filter(|r| **r == Role::Owner).count();
            ensure!(
                valid_title(&self.title)
                    && (owners == 1 || self.roles.is_empty())
                    && self.write.is_none()
                    && self.roles.len() <= super::rules::MAX_MEMBERS,
                "invalid group state"
            );
        }
        Ok(())
    }

    pub fn rights_of(&self, member: &MemberId) -> Rights {
        if self.kind == GroupKind::Direct {
            return Rights(Rights::SEND);
        }
        Rights(match self.roles.get(member) {
            Some(Role::Owner) => Rights::ALL,
            Some(Role::Admin) => self.admin_rights.0,
            Some(Role::Member) if self.members_invite => {
                Rights::SEND | Rights::INVITE
            }
            Some(Role::Member) => Rights::SEND,
            Some(Role::Reader) | None => 0,
        })
    }

    /// True for a member that gets the manage token of the log.
    pub fn holds_manage(&self, member: &MemberId) -> bool {
        let rights = self.rights_of(member).0;
        rights & (Rights::INVITE | Rights::REMOVE | Rights::DELETE) != 0
    }

    pub fn owner(&self) -> Option<&MemberId> {
        self.roles
            .iter()
            .find(|(_, role)| **role == Role::Owner)
            .map(|(member, _)| member)
    }

    pub fn to_extension(&self) -> Result<Extension> {
        Ok(Extension::Unknown(
            EXTENSION_TYPE,
            UnknownExtension(serde_json::to_vec(self)?),
        ))
    }

    pub fn from_extensions(
        extensions: &Extensions<GroupContext>,
    ) -> Result<Self> {
        let found = extensions
            .unknown(EXTENSION_TYPE)
            .ok_or_else(|| anyhow!("group state missing"))?;
        let state: Self = serde_json::from_slice(&found.0)
            .map_err(|_| anyhow!("invalid group state"))?;
        ensure!(state.version == VERSION, "invalid group state");
        Ok(state)
    }

    pub fn from_group(group: &MlsGroup) -> Result<Self> {
        Self::from_extensions(group.extensions())
    }
}

/// An own name or an alias has the characters of a title.
pub fn valid_own_name(name: &str) -> bool {
    valid_text(name, MAX_OWN_NAME)
}

pub fn valid_device_name(name: &str) -> bool {
    valid_text(name, MAX_DEVICE_NAME)
}

/// The note of a direct code or of a join request: the rules of a
/// title. Builds before 2026-12-25 read a note above 32 bytes as none.
pub fn valid_note(note: &str) -> bool {
    valid_title(note)
}

/// The leaf extensions for an own name; none removes it.
pub fn member_extensions(
    name: Option<&str>,
    link: Option<&DeviceLink>,
) -> Result<Extensions<LeafNode>> {
    member_extensions_at(name, link, None)
}

/// A revisioned name includes an explicit empty value for removal.
pub(crate) fn member_extensions_at(
    name: Option<&str>,
    link: Option<&DeviceLink>,
    revision: Option<u64>,
) -> Result<Extensions<LeafNode>> {
    let mut list = Vec::new();
    if name.is_some() || revision.is_some() {
        let info = MemberInfo {
            version: MEMBER_VERSION,
            name: name.unwrap_or("").to_owned(),
            revision,
        };
        list.push(Extension::Unknown(
            MEMBER_EXTENSION_TYPE,
            UnknownExtension(serde_json::to_vec(&info)?),
        ));
    }
    if let Some(link) = link {
        list.push(Extension::Unknown(
            DEVICE_EXTENSION_TYPE,
            UnknownExtension(link.to_bytes()?),
        ));
    }
    Extensions::from_vec(list)
        .map_err(|_| anyhow!("invalid leaf extensions"))
}

/// The raw member extension of a leaf. A commit that changes it is a
/// rename, also when the new name breaks the rules, so that all members
/// take the same commits.
pub fn member_bytes(leaf: &LeafNode) -> Option<Vec<u8>> {
    let found = leaf.extensions().unknown(MEMBER_EXTENSION_TYPE)?;
    Some(found.0.clone())
}

/// The own name in a leaf. A name that breaks the rules counts as none.
pub fn own_name_of(leaf: &LeafNode) -> Option<String> {
    own_name_record(leaf).and_then(|(name, _)| name)
}

/// Legacy names have revision zero; a revision can remove a name.
pub(crate) fn own_name_record(
    leaf: &LeafNode,
) -> Option<(Option<String>, u64)> {
    let found = leaf.extensions().unknown(MEMBER_EXTENSION_TYPE)?;
    let info: MemberInfo = serde_json::from_slice(&found.0).ok()?;
    match (info.version, info.revision) {
        (MEMBER_VERSION, None) if valid_own_name(&info.name) => {
            Some((Some(info.name), 0))
        }
        (1 | 2, Some(revision))
            if revision > 0
                && (info.name.is_empty()
                    || valid_own_name(&info.name)) =>
        {
            Some(((!info.name.is_empty()).then_some(info.name), revision))
        }
        _ => None,
    }
}

/// A same-value save still rewrites the experimental version two.
pub(crate) fn own_name_legacy_matches(
    leaf: &LeafNode,
    name: Option<&str>,
) -> bool {
    let Some(found) = leaf.extensions().unknown(MEMBER_EXTENSION_TYPE)
    else {
        return name.is_none();
    };
    let Ok(info) = serde_json::from_slice::<MemberInfo>(&found.0) else {
        return false;
    };
    info.version == MEMBER_VERSION
        && valid_own_name(&info.name).then_some(info.name.as_str()) == name
}

/// Capabilities that each key package and leaf must list.
pub fn capabilities() -> Capabilities {
    Capabilities::new(
        None,
        None,
        Some(&[
            ExtensionType::Unknown(EXTENSION_TYPE),
            ExtensionType::Unknown(MEMBER_EXTENSION_TYPE),
            ExtensionType::Unknown(DEVICE_EXTENSION_TYPE),
        ]),
        None,
        None,
    )
}

/// Group context extensions for a group state. With `devices`, each
/// leaf must list `im.device.v1`; the first device of a group sets it.
pub fn context_extensions(
    state: &GroupState,
    devices: bool,
) -> Result<Extensions<GroupContext>> {
    let mut types = vec![ExtensionType::Unknown(EXTENSION_TYPE)];
    if devices {
        types.push(ExtensionType::Unknown(DEVICE_EXTENSION_TYPE));
    }
    let required = Extension::RequiredCapabilities(
        RequiredCapabilitiesExtension::new(&types, &[], &[]),
    );
    Extensions::from_vec(vec![required, state.to_extension()?])
        .map_err(|_| anyhow!("invalid group extensions"))
}
