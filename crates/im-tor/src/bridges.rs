//! The bridges and the bridge programs of the Tor configuration.
use anyhow::{anyhow, Result};
use arti_client::config::{
    pt::TransportConfigBuilder, BridgeConfigBuilder,
    TorClientConfigBuilder,
};
#[cfg(any(not(target_os = "ios"), test))]
use arti_client::{config::CfgPath, TorClientConfig};
use im_core::client::Bridges;
use im_net::TorDirs;
use std::path::{Path, PathBuf};

/// The built-in Snowflake bridges, as Tor Browser gives them.
const SNOWFLAKE: &str = include_str!("../snowflake.txt");
pub(crate) const LYREBIRD: &str = "lyrebird";
pub(crate) const SNOWFLAKE_CLIENT: &str = "snowflake-client";

/// One bridge program and the transports that it gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    pub protocols: Vec<&'static str>,
    pub path: PathBuf,
}

/// The bridge lines and the programs of a bridge setting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Transports {
    pub lines: Vec<String>,
    pub programs: Vec<Program>,
}

pub(crate) fn transports(
    bridges: &Bridges,
    programs: &Path,
) -> Transports {
    match bridges {
        Bridges::Off => Transports::default(),
        Bridges::Snowflake => Transports {
            lines: SNOWFLAKE
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect(),
            programs: vec![Program {
                protocols: vec!["snowflake"],
                path: programs.join(SNOWFLAKE_CLIENT),
            }],
        },
        Bridges::Lines(lines) => Transports {
            lines: lines.clone(),
            programs: vec![Program {
                protocols: vec!["obfs4", "webtunnel"],
                path: programs.join(LYREBIRD),
            }],
        },
    }
}

#[cfg(any(not(target_os = "ios"), test))]
pub(crate) fn config(
    dirs: &TorDirs,
    bridges: &Bridges,
    programs: &Path,
) -> Result<TorClientConfig> {
    let mut builder =
        TorClientConfigBuilder::from_directories(&dirs.state, &dirs.cache);
    let found = transports(bridges, programs);
    for line in &found.lines {
        let bridge: BridgeConfigBuilder = line
            .parse()
            .map_err(|_| anyhow!("A bridge line cannot be read"))?;
        builder.bridges().bridges().push(bridge);
    }
    for program in found.programs {
        let mut transport = TransportConfigBuilder::default();
        transport
            .protocols(
                program
                    .protocols
                    .iter()
                    .map(|name| name.parse())
                    .collect::<Result<_, _>>()?,
            )
            .path(CfgPath::new_literal(program.path))
            .run_on_startup(false);
        builder.bridges().transports().push(transport);
    }
    Ok(builder.build()?)
}

#[cfg(any(target_os = "ios", test))]
pub(crate) fn selected(bridges: &Bridges) -> Result<Vec<&'static str>> {
    let mut protocols = Vec::new();
    let lines = transports(bridges, Path::new("")).lines;
    for line in lines {
        let parsed: BridgeConfigBuilder = line
            .parse()
            .map_err(|_| anyhow!("A bridge line cannot be read"))?;
        parsed.build()?;
        let protocol = match line.split_whitespace().next() {
            Some("snowflake") if matches!(bridges, Bridges::Snowflake) => {
                "snowflake"
            }
            Some("obfs4") => "obfs4",
            Some("webtunnel") => "webtunnel",
            _ => anyhow::bail!("The bridge transport is not supported"),
        };
        if !protocols.contains(&protocol) {
            protocols.push(protocol);
        }
    }
    if matches!(bridges, Bridges::Lines(_)) && protocols.is_empty() {
        anyhow::bail!("A bridge line is required");
    }
    Ok(protocols)
}

#[cfg(any(target_os = "ios", test))]
pub(crate) fn unmanaged_builder(
    dirs: &TorDirs,
    bridges: &Bridges,
    ports: &[(&str, u16)],
) -> Result<TorClientConfigBuilder> {
    let needed = selected(bridges)?;
    if ports.len() != needed.len()
        || needed.iter().any(|protocol| {
            ports
                .iter()
                .filter(|(name, port)| name == protocol && *port != 0)
                .count()
                != 1
        })
    {
        anyhow::bail!("A bridge transport has no local endpoint");
    }
    let mut builder =
        TorClientConfigBuilder::from_directories(&dirs.state, &dirs.cache);
    for line in transports(bridges, Path::new("")).lines {
        builder.bridges().bridges().push(
            line.parse()
                .map_err(|_| anyhow!("A bridge line cannot be read"))?,
        );
    }
    for (name, port) in ports {
        let mut transport = TransportConfigBuilder::default();
        transport.protocols(vec![name.parse()?]).proxy_addr(
            std::net::SocketAddr::from(([127, 0, 0, 1], *port)),
        );
        builder.bridges().transports().push(transport);
    }
    Ok(builder)
}

#[cfg(any(target_os = "ios", test))]
pub(crate) struct Lease {
    token: std::sync::atomic::AtomicU64,
    close: Box<dyn Fn(u64) + Send + Sync>,
}

#[cfg(any(target_os = "ios", test))]
impl Lease {
    pub(crate) fn new(
        token: u64,
        close: impl Fn(u64) + Send + Sync + 'static,
    ) -> Self {
        Self { token: token.into(), close: Box::new(close) }
    }
    pub(crate) fn stop(&self) {
        let token =
            self.token.swap(0, std::sync::atomic::Ordering::AcqRel);
        if token != 0 {
            (self.close)(token);
        }
    }
}

#[cfg(any(target_os = "ios", test))]
impl Drop for Lease {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_net::tor_dirs;

    const OBFS4: &str = "obfs4 192.0.2.1:443 0123456789ABCDEF0123456789ABCDEF01234567 cert=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA iat-mode=0";
    const WEBTUNNEL: &str = "webtunnel [2001:db8::1]:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://example.com/path ver=0.0.1";

    fn dirs(dir: &tempfile::TempDir) -> TorDirs {
        tor_dirs(&dir.path().join("profile"))
    }

    #[test]
    fn off_gives_no_bridges() {
        let found = transports(&Bridges::Off, Path::new("/pt"));
        assert_eq!(found, Transports::default());
        let dir = tempfile::tempdir().unwrap();
        config(&dirs(&dir), &Bridges::Off, Path::new("/pt")).unwrap();
    }

    #[test]
    fn snowflake_uses_the_built_in_line_and_program() {
        let found = transports(&Bridges::Snowflake, Path::new("/pt"));
        assert!(!found.lines.is_empty());
        assert!(found.lines.iter().all(|line| line
            .starts_with("snowflake ")
            && line.contains("url=")
            && line.contains("fronts=")
            && line.contains("ice=")));
        assert_eq!(
            found.programs,
            [Program {
                protocols: vec!["snowflake"],
                path: PathBuf::from("/pt/snowflake-client"),
            }]
        );
        let dir = tempfile::tempdir().unwrap();
        config(&dirs(&dir), &Bridges::Snowflake, Path::new("/pt"))
            .unwrap();
    }

    #[test]
    fn own_lines_use_lyrebird() {
        let own = Bridges::Lines(vec![OBFS4.into(), WEBTUNNEL.into()]);
        let found = transports(&own, Path::new("/pt"));
        assert_eq!(found.lines, [OBFS4, WEBTUNNEL]);
        assert_eq!(
            found.programs,
            [Program {
                protocols: vec!["obfs4", "webtunnel"],
                path: PathBuf::from("/pt/lyrebird"),
            }]
        );
        let dir = tempfile::tempdir().unwrap();
        config(&dirs(&dir), &own, Path::new("/pt")).unwrap();
    }

    #[test]
    fn a_broken_bridge_line_is_an_error() {
        let own = Bridges::Lines(vec!["obfs4 not-an-address".into()]);
        let dir = tempfile::tempdir().unwrap();
        assert!(config(&dirs(&dir), &own, Path::new("/pt")).is_err());
    }

    #[test]
    fn an_onion_client_uses_vanguards() {
        // With no `vanguards` feature, Arti keeps the mode disabled, and a
        // hostile onion service can look for the guard of the client.
        let dir = tempfile::tempdir().unwrap();
        for bridges in [Bridges::Off, Bridges::Snowflake] {
            let config =
                config(&dirs(&dir), &bridges, Path::new("/pt")).unwrap();
            let vanguards: &tor_guardmgr::VanguardConfig = config.as_ref();
            assert_eq!(vanguards.mode().to_string(), "lite");
        }
    }

    #[test]
    fn the_dirs_follow_the_vault_path() {
        assert_eq!(
            tor_dirs(Path::new("/p/profile")),
            TorDirs {
                state: PathBuf::from("/p/profile.tor/state"),
                cache: PathBuf::from("/p/profile.tor/cache"),
            }
        );
    }

    #[test]
    fn unmanaged_snowflake_has_only_a_loopback_proxy() {
        assert_eq!(selected(&Bridges::Snowflake).unwrap(), ["snowflake"]);
        assert!(selected(&Bridges::Off).unwrap().is_empty());
        let dir = tempfile::tempdir().unwrap();
        let builder = unmanaged_builder(
            &dirs(&dir),
            &Bridges::Snowflake,
            &[("snowflake", 4242)],
        )
        .unwrap();
        let value = serde_json::to_value(&builder).unwrap();
        let transport = &value["bridges"]["transports"][0];
        assert_eq!(transport["proxy_addr"], "127.0.0.1:4242");
        assert!(transport["path"].is_null());
        builder.build().unwrap();
    }

    #[test]
    fn unmanaged_own_bridges_need_the_selected_protocols() {
        let own = Bridges::Lines(vec![OBFS4.into(), WEBTUNNEL.into()]);
        assert_eq!(selected(&own).unwrap(), ["obfs4", "webtunnel"]);
        let dir = tempfile::tempdir().unwrap();
        assert!(unmanaged_builder(
            &dirs(&dir),
            &own,
            &[("obfs4", 1), ("webtunnel", 2)]
        )
        .unwrap()
        .build()
        .is_ok());
        assert!(
            unmanaged_builder(&dirs(&dir), &own, &[("obfs4", 1)]).is_err()
        );
        assert!(unmanaged_builder(
            &dirs(&dir),
            &Bridges::Snowflake,
            &[("snowflake", 0)]
        )
        .is_err());
        assert!(unmanaged_builder(
            &dirs(&dir),
            &Bridges::Off,
            &[("snowflake", 1)]
        )
        .is_err());
        assert!(selected(&Bridges::Lines(vec![
            "obfs4 invalid-address".into()
        ]))
        .is_err());
    }

    #[test]
    fn a_native_lease_stops_once_and_releases_on_error() {
        use std::sync::{Arc, Mutex};
        let stopped = Arc::new(Mutex::new(Vec::new()));
        let calls = stopped.clone();
        let lease =
            Lease::new(7, move |id| calls.lock().unwrap().push(id));
        lease.stop();
        lease.stop();
        drop(lease);
        assert_eq!(*stopped.lock().unwrap(), [7]);
        let calls = stopped.clone();
        let fail = || -> Result<()> {
            let _lease =
                Lease::new(9, move |id| calls.lock().unwrap().push(id));
            anyhow::bail!("fixture failure");
        };
        assert!(fail().is_err());
        assert_eq!(*stopped.lock().unwrap(), [7, 9]);
    }
}
