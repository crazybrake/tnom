//! In-process bridge listeners supplied by the UIKit host.
use crate::{bridges, Bridges, TorDirs};
use anyhow::{bail, Result};
use arti_client::TorClientConfig;

#[repr(C)]
#[derive(Default)]
struct Ports {
    lease: u64,
    snowflake: u16,
    obfs4: u16,
    webtunnel: u16,
}

unsafe extern "C" {
    fn im_ios_tor_transports_start(
        path: *const u8,
        length: usize,
        protocols: u8,
        ports: *mut Ports,
    ) -> bool;
    fn im_ios_tor_transports_stop(lease: u64);
}

pub(crate) fn configure(
    dirs: &TorDirs,
    bridges: &Bridges,
) -> Result<(TorClientConfig, Option<bridges::Lease>)> {
    let protocols = bridges::selected(bridges)?;
    if protocols.is_empty() {
        return Ok((
            bridges::unmanaged_builder(dirs, bridges, &[])?.build()?,
            None,
        ));
    }
    let mut flags = 0;
    for name in &protocols {
        flags |= match *name {
            "snowflake" => 1,
            "obfs4" => 2,
            "webtunnel" => 4,
            _ => bail!("The bridge transport is not supported on iOS"),
        };
    }
    let path = dirs.state.join("transports");
    let path = path.to_str().ok_or_else(|| {
        anyhow::anyhow!("The Tor state path cannot be read")
    })?;
    let mut ports = Ports::default();
    // The host copies the path and fills this repr(C) result in this call.
    let started = unsafe {
        im_ios_tor_transports_start(
            path.as_ptr(),
            path.len(),
            flags,
            &mut ports,
        )
    };
    if ports.lease == 0 {
        bail!("The iOS bridge transports could not start");
    }
    let lease = bridges::Lease::new(ports.lease, |id| unsafe {
        im_ios_tor_transports_stop(id);
    });
    if !started {
        bail!("The iOS bridge transports could not start");
    }
    let endpoints: Vec<_> = protocols
        .iter()
        .map(|name| {
            (
                *name,
                match *name {
                    "snowflake" => ports.snowflake,
                    "obfs4" => ports.obfs4,
                    "webtunnel" => ports.webtunnel,
                    _ => 0,
                },
            )
        })
        .collect();
    let config =
        bridges::unmanaged_builder(dirs, bridges, &endpoints)?.build()?;
    Ok((config, Some(lease)))
}
