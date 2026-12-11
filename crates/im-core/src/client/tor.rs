//! The Tor bridges of a profile, in the encrypted vault.
use super::Client;
use crate::vault::{record_put, Vault};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fmt, path::Path};

const RECORD: &str = "tor/bridges";
/// The most bridge lines of a profile.
pub const MAX_BRIDGE_LINES: usize = 32;
/// The most bytes of one bridge line.
pub const MAX_BRIDGE_LINE: usize = 1024;

/// How Tor reaches the network. The default is a direct connection to
/// the Tor network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Bridges {
    #[default]
    Off,
    /// The built-in Snowflake bridge.
    Snowflake,
    /// Own bridge lines: `obfs4 ...` or `webtunnel ...`.
    Lines(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeProblem {
    Transport,
    TooMany,
    TooLong,
    Empty,
}

impl BridgeProblem {
    pub fn description(self) -> &'static str {
        match self {
            Self::Transport => {
                "A bridge line must start with obfs4 or webtunnel"
            }
            Self::TooMany => "At most 32 bridge lines",
            Self::TooLong => "A bridge line has at most 1024 bytes",
            Self::Empty => "Enter at least one bridge line",
        }
    }
}

impl fmt::Display for BridgeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for BridgeProblem {}

pub fn check_bridges(bridges: &Bridges) -> Result<(), BridgeProblem> {
    let Bridges::Lines(lines) = bridges else {
        return Ok(());
    };
    if lines.is_empty() {
        return Err(BridgeProblem::Empty);
    }
    if lines.len() > MAX_BRIDGE_LINES {
        return Err(BridgeProblem::TooMany);
    }
    for line in lines {
        if line.len() > MAX_BRIDGE_LINE {
            return Err(BridgeProblem::TooLong);
        }
        let known = ["obfs4 ", "webtunnel "].iter().any(|transport| {
            line.strip_prefix(transport)
                .is_some_and(|rest| !rest.trim().is_empty())
        });
        if !known {
            return Err(BridgeProblem::Transport);
        }
    }
    Ok(())
}

/// The bridges of the profile in `vault`.
pub fn bridges(vault: &Vault) -> Result<Bridges> {
    Ok(vault.get(RECORD)?.unwrap_or_default())
}

/// Check and keep the bridges of the profile in `vault`.
pub fn set_bridges(vault: &mut Vault, bridges: &Bridges) -> Result<()> {
    check_bridges(bridges)?;
    vault.transaction(|conn| record_put(conn, RECORD, bridges))
}

impl Client {
    pub fn bridges(&self) -> Result<Bridges> {
        bridges(&self.vault)
    }

    pub fn set_bridges(&mut self, bridges: &Bridges) -> Result<()> {
        set_bridges(&mut self.vault, bridges)
    }

    /// The file of the profile; the Tor state lives next to it.
    pub fn vault_path(&self) -> &Path {
        self.vault.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &[u8] = b"correct horse battery";

    fn vault(dir: &tempfile::TempDir) -> Vault {
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap()
    }

    fn lines(lines: &[&str]) -> Bridges {
        Bridges::Lines(
            lines.iter().map(|line| (*line).to_owned()).collect(),
        )
    }

    #[test]
    fn bridges_are_off_by_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(bridges(&vault(&dir)).unwrap(), Bridges::Off);
    }

    #[test]
    fn bridges_round_trip_and_survive_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let own = lines(&[
            "obfs4 192.0.2.1:443 0123456789ABCDEF cert=abc iat-mode=0",
            "webtunnel [2001:db8::1]:443 ABCDEF url=https://example.com/x",
        ]);
        let mut first = vault(&dir);
        set_bridges(&mut first, &own).unwrap();
        assert_eq!(bridges(&first).unwrap(), own);
        drop(first);
        let reopened =
            Vault::open(&dir.path().join("profile"), PASSWORD).unwrap();
        assert_eq!(bridges(&reopened).unwrap(), own);
        let mut reopened = reopened;
        set_bridges(&mut reopened, &Bridges::Snowflake).unwrap();
        assert_eq!(bridges(&reopened).unwrap(), Bridges::Snowflake);
    }

    #[test]
    fn a_line_of_another_transport_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = vault(&dir);
        let other = lines(&["meek_lite 192.0.2.1:443 url=https://x"]);
        assert_eq!(check_bridges(&other), Err(BridgeProblem::Transport));
        assert!(set_bridges(&mut vault, &other).is_err());
        assert_eq!(bridges(&vault).unwrap(), Bridges::Off);
        assert_eq!(
            check_bridges(&lines(&["obfs4"])),
            Err(BridgeProblem::Transport)
        );
        assert_eq!(
            BridgeProblem::Transport.description(),
            "A bridge line must start with obfs4 or webtunnel"
        );
    }

    #[test]
    fn too_many_or_too_long_lines_are_refused() {
        let line = "obfs4 192.0.2.1:443 ABC cert=x";
        let many = vec![line.to_owned(); MAX_BRIDGE_LINES + 1];
        assert_eq!(
            check_bridges(&Bridges::Lines(many)),
            Err(BridgeProblem::TooMany)
        );
        let most = vec![line.to_owned(); MAX_BRIDGE_LINES];
        assert_eq!(check_bridges(&Bridges::Lines(most)), Ok(()));
        let long = format!("obfs4 {}", "a".repeat(MAX_BRIDGE_LINE));
        assert_eq!(
            check_bridges(&Bridges::Lines(vec![long])),
            Err(BridgeProblem::TooLong)
        );
        assert_eq!(
            BridgeProblem::TooMany.description(),
            "At most 32 bridge lines"
        );
        assert_eq!(
            BridgeProblem::TooLong.description(),
            "A bridge line has at most 1024 bytes"
        );
    }

    #[test]
    fn an_empty_list_is_refused() {
        assert_eq!(
            check_bridges(&Bridges::Lines(Vec::new())),
            Err(BridgeProblem::Empty)
        );
        assert_eq!(
            BridgeProblem::Empty.description(),
            "Enter at least one bridge line"
        );
        assert_eq!(check_bridges(&Bridges::Off), Ok(()));
        assert_eq!(check_bridges(&Bridges::Snowflake), Ok(()));
    }
}
