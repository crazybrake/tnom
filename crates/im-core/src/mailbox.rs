use anyhow::Result;
use im_wire::{Operation, Reply};

pub trait Mailbox: Send {
    fn request(&mut self, operation: Operation) -> Result<Reply>;
}
