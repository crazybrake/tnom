//! The onion path: a `.onion` host goes only through a Tor dialer.

use anyhow::Result;
use std::{
    net::TcpStream,
    time::{Duration, Instant},
};

/// The time that a connect to an onion host may take: the bootstrap of
/// Tor and the circuit to the onion service.
pub const BOOTSTRAP_WAIT: Duration = Duration::from_secs(60);

/// The state of Tor in this process, as the screens show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TorStatus {
    /// No server of the profile needs Tor.
    Off,
    /// Tor connects to the network; the number is the progress, 0..=100.
    Connecting(u8),
    Ready,
    /// Tor cannot connect; the text is the reason.
    Failed(String),
}

/// A dialer of onion services. The stream it gives carries the TLS of
/// the server as a TCP stream does.
pub trait OnionDialer: Send + Sync {
    /// Open a stream to `host:port` through Tor. Streams with another
    /// `isolation` never share a circuit.
    fn dial(
        &self,
        host: &str,
        port: u16,
        deadline: Instant,
        isolation: &str,
    ) -> Result<TcpStream>;

    fn status(&self) -> TorStatus;
}

/// True for a host that names an onion service, in any case and with or
/// without the final dot.
pub fn is_onion(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).as_bytes();
    host.len() > 6
        && host[host.len() - 6..].eq_ignore_ascii_case(b".onion")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_onion_host_is_known_in_any_form() {
        assert!(is_onion("abc.onion"));
        assert!(is_onion("ABC.ONION"));
        assert!(is_onion("abc.Onion."));
        assert!(!is_onion("onion.example"));
        assert!(!is_onion("abc.onion.example"));
        assert!(!is_onion("onion"));
        assert!(!is_onion(".onion"));
        assert!(!is_onion("127.0.0.1"));
        assert!(!is_onion("жжж.onio"));
    }
}
