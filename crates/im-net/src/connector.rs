use anyhow::{bail, ensure, Result};
use im_wire::Token;
use std::io::{Read, Write};

pub trait Channel: Read + Write + Send {}

impl<T: Read + Write + Send> Channel for T {}

pub trait Connector: Send + Sync {
    fn connect(
        &self,
        endpoint: &str,
        pin: Token,
    ) -> Result<Box<dyn Channel>>;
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
