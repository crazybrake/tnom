//! The bridges and the bridge programs of the Tor configuration.
use anyhow::{anyhow, Result};
use arti_client::config::{
    pt::TransportConfigBuilder, BridgeConfigBuilder, CfgPath,
    TorClientConfigBuilder,
};
use arti_client::TorClientConfig;
use im_core::client::Bridges;
use std::path::{Path, PathBuf};

/// The built-in Snowflake bridges, as Tor Browser gives them.
const SNOWFLAKE: &str = include_str!("../snowflake.txt");
pub(crate) const LYREBIRD: &str = "lyrebird";
pub(crate) const SNOWFLAKE_CLIENT: &str = "snowflake-client";

/// The folders of the Tor state of a profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TorDirs {
    pub state: PathBuf,
    pub cache: PathBuf,
}

/// The Tor folders of the profile at `vault`: `<vault>.tor/state` and
/// `<vault>.tor/cache`.
pub fn tor_dirs(vault: &Path) -> TorDirs {
    let mut base = vault.as_os_str().to_owned();
    base.push(".tor");
    let base = PathBuf::from(base);
    TorDirs { state: base.join("state"), cache: base.join("cache") }
}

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_dirs_follow_the_vault_path() {
        assert_eq!(
            tor_dirs(Path::new("/p/profile")),
            TorDirs {
                state: PathBuf::from("/p/profile.tor/state"),
                cache: PathBuf::from("/p/profile.tor/cache"),
            }
        );
    }
}
