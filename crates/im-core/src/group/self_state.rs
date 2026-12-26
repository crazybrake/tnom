//! The state of the self group: the devices of one person. The self
//! group context holds it in the extension `im.self.v1`.

use super::device::MAX_DEVICES;
use super::extension::valid_device_name;
use super::MemberId;
use anyhow::{anyhow, ensure, Result};
use openmls::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The private-range MLS group context extension type of `im.self.v1`.
pub const SELF_EXTENSION_TYPE: u16 = 0xF0A5;
const SELF_VERSION: u16 = 1;

/// One device of the person: its leaf in the self group.
/// A new field raises the version: a member writes it back, and an
/// older client would drop an unknown field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub leaf: MemberId,
    pub name: String,
    pub added_at: u64,
}

/// The device list of a person and the device that may commit.
/// A new field raises the version: a member writes it back, and an
/// older client would drop an unknown field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfState {
    pub devices: Vec<DeviceEntry>,
    pub primary: MemberId,
}

/// The JSON form of `im.self.v1`.
#[derive(Serialize, Deserialize)]
struct Wire {
    version: u16,
    devices: Vec<DeviceEntry>,
    primary: MemberId,
}

impl SelfState {
    /// Checks a state: 1 to 5 devices with unique leaves and valid
    /// names, and the primary is one of them.
    pub fn validate(&self) -> Result<()> {
        let leaves: BTreeSet<_> =
            self.devices.iter().map(|entry| &entry.leaf).collect();
        ensure!(
            (1..=MAX_DEVICES).contains(&self.devices.len())
                && leaves.len() == self.devices.len()
                && leaves.contains(&self.primary)
                && self
                    .devices
                    .iter()
                    .all(|entry| valid_device_name(&entry.name)),
            "invalid self state"
        );
        Ok(())
    }

    /// The leaf keys of the device list.
    pub fn leaves(&self) -> BTreeSet<MemberId> {
        self.devices.iter().map(|entry| entry.leaf.clone()).collect()
    }

    pub fn to_extension(&self) -> Result<Extension> {
        let wire = Wire {
            version: SELF_VERSION,
            devices: self.devices.clone(),
            primary: self.primary.clone(),
        };
        Ok(Extension::Unknown(
            SELF_EXTENSION_TYPE,
            UnknownExtension(serde_json::to_vec(&wire)?),
        ))
    }

    /// Reads and checks the state of a self group context.
    pub fn from_extensions(
        extensions: &Extensions<GroupContext>,
    ) -> Result<Self> {
        let found = extensions
            .unknown(SELF_EXTENSION_TYPE)
            .ok_or_else(|| anyhow!("self state missing"))?;
        let wire: Wire = serde_json::from_slice(&found.0)
            .map_err(|_| anyhow!("invalid self state"))?;
        ensure!(wire.version == SELF_VERSION, "invalid self state");
        let state = Self { devices: wire.devices, primary: wire.primary };
        state.validate()?;
        Ok(state)
    }
}

/// Capabilities that each leaf of a self group must list. A chat key
/// package does not list `im.self.v1`, so MLS refuses it here.
pub fn self_capabilities() -> Capabilities {
    Capabilities::new(
        None,
        None,
        Some(&[ExtensionType::Unknown(SELF_EXTENSION_TYPE)]),
        None,
        None,
    )
}

/// The group context extensions of a self group with this state.
pub fn self_context_extensions(
    state: &SelfState,
) -> Result<Extensions<GroupContext>> {
    let types = [ExtensionType::Unknown(SELF_EXTENSION_TYPE)];
    let required = Extension::RequiredCapabilities(
        RequiredCapabilitiesExtension::new(&types, &[], &[]),
    );
    Extensions::from_vec(vec![required, state.to_extension()?])
        .map_err(|_| anyhow!("invalid self group extensions"))
}
