use anyhow::Result;
use im_wire::{Code, Operation, Reply};
use std::{fmt, time::Instant};

#[derive(Debug)]
pub struct ServiceError(pub Code);

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match &self.0 {
            Code::Unauthorized => "write permission rejected",
            Code::Expired => "write grant expired",
            Code::Quota => "service queue quota reached",
            Code::Invalid => "service rejected request",
            Code::Conflict => "service envelope conflict",
            Code::Unavailable => "service unavailable",
            Code::Closed => "join box closed",
            Code::Upgrade => "update the app to use this server",
        })
    }
}

impl std::error::Error for ServiceError {}

/// The server has an onion address and Tor cannot reach it now. Nothing
/// goes to the server by another path.
#[derive(Debug)]
pub struct TorNotReady;

impl fmt::Display for TorNotReady {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tor is not ready")
    }
}

impl std::error::Error for TorNotReady {}

/// A background transport dial has not completed. No RPC was sent.
#[derive(Debug)]
pub struct ConnectionPending;

impl fmt::Display for ConnectionPending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("connection is being established")
    }
}

impl std::error::Error for ConnectionPending {}

pub fn is_connection_pending(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<ConnectionPending>())
}

/// The error, or one of its causes, is that Tor is not ready.
pub fn is_tor_wait(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<TorNotReady>())
}

/// True for a host that names an onion service, in any case and with or
/// without the final dot.
pub fn is_onion(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).as_bytes();
    host.len() > 6
        && host[host.len() - 6..].eq_ignore_ascii_case(b".onion")
}

/// True for an endpoint (`HOST:PORT`, maybe with `tls://`) of an onion
/// service.
pub fn is_onion_endpoint(endpoint: &str) -> bool {
    let endpoint = endpoint.strip_prefix("tls://").unwrap_or(endpoint);
    endpoint.rsplit_once(':').is_some_and(|(host, _)| is_onion(host))
}

pub trait Mailbox: Send {
    fn request(&mut self, operation: Operation) -> Result<Reply>;

    /// Sends each request and gives the replies in the same order. A
    /// network mailbox writes all requests before it reads the first
    /// reply, so the batch waits one round trip, not one for each
    /// request.
    fn request_many(
        &mut self,
        operations: Vec<Operation>,
    ) -> Vec<Result<Reply>> {
        operations.into_iter().map(|op| self.request(op)).collect()
    }

    fn set_deadline(&mut self, _deadline: Option<Instant>) {}
}
