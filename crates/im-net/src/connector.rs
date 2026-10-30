use crate::deadline::remaining;
use anyhow::{bail, ensure, Result};
use im_wire::Token;
use std::{
    io::{self, Read, Write},
    time::Instant,
};

pub trait Channel: Read + Write + Send {
    /// Network channels must apply this budget to each underlying syscall.
    /// The default supports nonblocking in-memory test channels.
    fn set_deadline(
        &mut self,
        _deadline: Option<Instant>,
    ) -> io::Result<()> {
        Ok(())
    }
}

pub trait Connector: Send + Sync {
    fn connect(
        &self,
        endpoint: &str,
        pin: Token,
    ) -> Result<Box<dyn Channel>>;

    /// Blocking connectors must override this with deadline-aware I/O.
    fn connect_deadline(
        &self,
        endpoint: &str,
        pin: Token,
        deadline: Instant,
    ) -> Result<Box<dyn Channel>> {
        remaining(deadline)?;
        let mut channel = self.connect(endpoint, pin)?;
        channel.set_deadline(Some(deadline))?;
        remaining(deadline)?;
        Ok(channel)
    }
}

pub struct TlsConnector;

impl Connector for TlsConnector {
    fn connect(
        &self,
        endpoint: &str,
        pin: Token,
    ) -> Result<Box<dyn Channel>> {
        crate::tls::connect(endpoint, pin)
    }

    fn connect_deadline(
        &self,
        endpoint: &str,
        pin: Token,
        deadline: Instant,
    ) -> Result<Box<dyn Channel>> {
        crate::tls::connect_deadline(endpoint, pin, deadline)
    }
}

pub(crate) fn endpoint_parts(endpoint: &str) -> Result<(&str, u16)> {
    ensure!(endpoint.len() <= 1024, "invalid endpoint");
    let endpoint = endpoint.strip_prefix("tls://").unwrap_or(endpoint);
    ensure!(
        !endpoint.contains(['/', '?', '#', '@', '\\'])
            && !endpoint.chars().any(char::is_whitespace),
        "invalid endpoint"
    );
    let Some((host, port)) = endpoint.rsplit_once(':') else {
        bail!("invalid endpoint");
    };
    let host = if host.starts_with('[') && host.ends_with(']') {
        &host[1..host.len() - 1]
    } else {
        ensure!(!host.contains(':'), "invalid endpoint");
        host
    };
    ensure!(!host.is_empty(), "invalid endpoint");
    ensure!(
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()),
        "invalid endpoint"
    );
    let port: u16 =
        port.parse().map_err(|_| anyhow::anyhow!("invalid endpoint"))?;
    ensure!(port != 0, "invalid endpoint");
    Ok((host, port))
}
