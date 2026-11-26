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
