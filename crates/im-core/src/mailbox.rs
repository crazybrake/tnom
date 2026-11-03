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
            Code::StaleEpoch => "group changed; try again",
            Code::Closed => "join box closed",
        })
    }
}

impl std::error::Error for ServiceError {}

pub trait Mailbox: Send {
    fn request(&mut self, operation: Operation) -> Result<Reply>;

    fn set_deadline(&mut self, _deadline: Option<Instant>) {}
}
