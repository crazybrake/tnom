use crate::{
    deadline::{operation_deadline, remaining},
    Channel, Connector, TlsConnector,
};
use anyhow::{anyhow, ensure, Result};
use im_core::mailbox::{Mailbox, ServiceError};
use im_wire::{
    read_frame, write_frame, Operation, Outcome, Reply, Request, Response,
    Token, MAX_ENVELOPE,
};
use std::time::Instant;

pub struct RemoteMailbox {
    channel: Option<Box<dyn Channel>>,
    next_id: u64,
    deadline: Option<Instant>,
}

impl RemoteMailbox {
    pub fn connect(endpoint: &str, pin: Token) -> Result<Self> {
        Self::connect_with_deadline(endpoint, pin, None)
    }

    pub fn connect_with_deadline(
        endpoint: &str,
        pin: Token,
        deadline: Option<Instant>,
    ) -> Result<Self> {
        let channel = TlsConnector.connect_deadline(
            endpoint,
            pin,
            operation_deadline(deadline),
        )?;
        Ok(Self { channel: Some(channel), next_id: 1, deadline })
    }

    pub fn with_connector(
        connector: &dyn Connector,
        endpoint: &str,
        pin: Token,
    ) -> Result<Self> {
        Ok(Self {
            channel: Some(connector.connect_deadline(
                endpoint,
                pin,
                operation_deadline(None),
            )?),
            next_id: 1,
            deadline: None,
        })
    }
}

impl Mailbox for RemoteMailbox {
    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }

    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let deadline = operation_deadline(self.deadline);
        remaining(deadline)?;
        let limit = match &operation {
            Operation::Fetch { limit, .. } => {
                ensure!((1..=32).contains(limit), "invalid fetch limit");
                *limit as usize
            }
            _ => 32,
        };
        let id = self.next_id;
        self.next_id = id
            .checked_add(1)
            .ok_or_else(|| anyhow!("request ID exhausted"))?;
        let mut channel = self
            .channel
            .take()
            .ok_or_else(|| anyhow!("connection unavailable"))?;
        channel.set_deadline(Some(deadline))?;
        let request = Request { version: 1, request_id: id, operation };
        write_frame(&mut channel, &request)
            .map_err(|_| anyhow!("request write failed"))?;
        let response: Response = read_frame(&mut channel)
            .map_err(|_| anyhow!("invalid service response"))?;
        remaining(deadline)?;
        ensure!(response.version == 1, "unsupported response version");
        ensure!(response.request_id == id, "response ID mismatch");
        if let Outcome::Ok(reply) = &response.outcome {
            ensure!(
                matches!(
                    (&request.operation, reply),
                    (Operation::CreateQueue { .. }, Reply::Queue { .. })
                        | (
                            Operation::CreateGrant { .. },
                            Reply::Grant { .. }
                        )
                        | (Operation::Put { .. }, Reply::Accepted { .. })
                        | (Operation::Fetch { .. }, Reply::Items { .. })
                        | (Operation::Ack { .. }, Reply::Done)
                        | (Operation::RevokeGrant { .. }, Reply::Done)
                ),
                "response kind mismatch"
            );
        }
        if let Outcome::Ok(Reply::Items { entries }) = &response.outcome {
            ensure!(entries.len() <= limit, "invalid fetch batch");
            ensure!(
                entries.iter().all(|entry| {
                    entry.payload.data().len() <= MAX_ENVELOPE
                }),
                "invalid fetched envelope"
            );
        }
        self.channel = Some(channel);
        match response.outcome {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(code) => Err(ServiceError(code).into()),
        }
    }
}
