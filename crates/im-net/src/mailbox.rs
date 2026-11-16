use crate::{
    deadline::{operation_deadline, remaining},
    Channel, Connector, TlsConnector,
};
use anyhow::{anyhow, ensure, Result};
use im_core::mailbox::{Mailbox, ServiceError};
use im_wire::{
    read_frame, write_frame, Operation, Outcome, Reply, Request, Response,
    Token, PROTOCOL_VERSION,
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
        let request = Request {
            version: PROTOCOL_VERSION,
            request_id: id,
            operation,
        };
        write_frame(&mut channel, &request)
            .map_err(|_| anyhow!("request write failed"))?;
        let response: Response = read_frame(&mut channel)
            .map_err(|_| anyhow!("invalid service response"))?;
        remaining(deadline)?;
        ensure!(
            response.version == PROTOCOL_VERSION,
            "unsupported response version"
        );
        ensure!(response.request_id == id, "response ID mismatch");
        if let Outcome::Ok(reply) = &response.outcome {
            ensure!(
                matches!(
                    (&request.operation, reply),
                    (Operation::Hello {}, Reply::Hello { .. })
                        | (Operation::CheckEnrollment { .. }, Reply::Done)
                        | (Operation::CreateLog { .. }, Reply::Log { .. })
                        | (
                            Operation::Append { .. },
                            Reply::Appended { .. }
                        )
                        | (Operation::Fetch { .. }, Reply::Records { .. })
                        | (
                            Operation::CreateJoinBox { .. },
                            Reply::JoinBox { .. }
                        )
                        | (
                            Operation::PostJoin { .. },
                            Reply::Posted { .. }
                        )
                        | (Operation::Answer { .. }, Reply::Done)
                        | (
                            Operation::FetchAnswer { .. },
                            Reply::Answer { .. }
                        )
                        | (
                            Operation::FetchJoins { .. },
                            Reply::Joins { .. }
                        )
                        | (Operation::CloseJoinBox { .. }, Reply::Done)
                        | (Operation::RotateTokens { .. }, Reply::Done)
                        | (Operation::DeleteRecord { .. }, Reply::Done)
                        | (
                            Operation::TokenKeys { .. },
                            Reply::TokenKeys { .. }
                        )
                        | (
                            Operation::Redeem { .. },
                            Reply::Registered { .. }
                        )
                        | (Operation::Issue { .. }, Reply::Issued { .. })
                        | (
                            Operation::Exchange { .. },
                            Reply::Issued { .. }
                        )
                        | (Operation::MakeRight { .. }, Reply::Done)
                        | (
                            Operation::Balance { .. },
                            Reply::Balance { .. }
                        )
                        | (
                            Operation::DeleteLog { .. },
                            Reply::Refunded { .. }
                        )
                ),
                "response kind mismatch"
            );
        }
        match &response.outcome {
            Outcome::Ok(Reply::Records { records, .. }) => {
                ensure!(records.len() <= limit, "invalid fetch batch");
            }
            Outcome::Ok(Reply::Joins { requests }) => {
                ensure!(requests.len() <= 32, "invalid join batch");
            }
            _ => {}
        }
        self.channel = Some(channel);
        match response.outcome {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(code) => Err(ServiceError(code).into()),
        }
    }
}
