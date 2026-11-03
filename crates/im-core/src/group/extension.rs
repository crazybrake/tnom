use anyhow::{anyhow, Result};
use im_wire::{LogId, Token};
use openmls::prelude::*;
use serde::{Deserialize, Serialize};

/// The private-range MLS extension type of `im.group.v1`.
pub const EXTENSION_TYPE: u16 = 0xF0A1;
const VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupKind {
    Direct,
    Group,
}

/// Group data that only members know. MLS commits change it, so each
/// member has the same value.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupState {
    pub version: u16,
    pub kind: GroupKind,
    pub log: LogId,
    pub read: Token,
    pub write: Token,
}

impl GroupState {
    pub fn direct(log: LogId, read: Token, write: Token) -> Self {
        Self {
            version: VERSION,
            kind: GroupKind::Direct,
            log,
            read,
            write,
        }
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
        anyhow::ensure!(state.version == VERSION, "invalid group state");
        Ok(state)
    }

    pub fn from_group(group: &MlsGroup) -> Result<Self> {
        Self::from_extensions(group.extensions())
    }
}

/// Capabilities that each key package and leaf must list.
pub fn capabilities() -> Capabilities {
    Capabilities::new(
        None,
        None,
        Some(&[ExtensionType::Unknown(EXTENSION_TYPE)]),
        None,
        None,
    )
}

/// Group context extensions for a new group.
pub fn context_extensions(
    state: &GroupState,
) -> Result<Extensions<GroupContext>> {
    let required = Extension::RequiredCapabilities(
        RequiredCapabilitiesExtension::new(
            &[ExtensionType::Unknown(EXTENSION_TYPE)],
            &[],
            &[],
        ),
    );
    Extensions::from_vec(vec![required, state.to_extension()?])
        .map_err(|_| anyhow!("invalid group extensions"))
}
