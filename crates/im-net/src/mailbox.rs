use crate::{
    deadline::{operation_deadline, remaining, request_deadline},
    Cancellation, Channel, Connector, OnionDialer, TlsConnector,
};
use anyhow::{anyhow, ensure, Context, Result};
use im_core::mailbox::{Mailbox, ServiceError};
use im_wire::{
    read_frame, write_frame, Operation, Outcome, Reply, Request, Response,
    Token, PROTOCOL_VERSION,
};
use std::{sync::Arc, time::Instant};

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

    pub fn connect_cancellable(
        endpoint: &str,
        pin: Token,
        deadline: Instant,
        cancellation: Cancellation,
        onion: Option<Arc<dyn OnionDialer>>,
    ) -> Result<Self> {
        let channel = crate::tls::connect_cancellable(
            endpoint,
            pin,
            operation_deadline(Some(deadline)),
            Some(cancellation),
            onion.as_ref(),
        )?;
        Ok(Self {
            channel: Some(channel),
            next_id: 1,
            deadline: Some(deadline),
        })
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
        let deadline = request_deadline(&operation, self.deadline);
        remaining(deadline)?;
        let (request, limit) = self.prepare(operation)?;
        let mut channel = self
            .channel
            .take()
            .ok_or_else(|| anyhow!("connection unavailable"))?;
        channel.set_deadline(Some(deadline))?;
        write_frame(&mut channel, &request)
            .map_err(|_| anyhow!("request write failed"))?;
        let response: Response = read_frame(&mut channel)
            .context("could not read service response")?;
        remaining(deadline)?;
        let outcome = check(&request, limit, response)?;
        self.channel = Some(channel);
        outcome
    }

    fn request_many(
        &mut self,
        operations: Vec<Operation>,
    ) -> Vec<Result<Reply>> {
        let count = operations.len();
        let failed = |count: usize, why: &'static str| {
            (0..count).map(|_| Err(anyhow!(why))).collect::<Vec<_>>()
        };
        let deadline = operation_deadline(self.deadline);
        if remaining(deadline).is_err() {
            return failed(count, "network deadline exceeded");
        }
        let prepared: Vec<Result<(Request, usize)>> =
            operations.into_iter().map(|op| self.prepare(op)).collect();
        let Some(mut channel) = self.channel.take() else {
            return failed(count, "connection unavailable");
        };
        if channel.set_deadline(Some(deadline)).is_err() {
            return failed(count, "connection unavailable");
        }
        // Each request goes out before the first reply is read, so the
        // batch waits one round trip.
        for (request, _) in prepared.iter().flatten() {
            if write_frame(&mut channel, request).is_err() {
                return failed(count, "request write failed");
            }
        }
        let mut replies = Vec::with_capacity(count);
        for prepared in prepared {
            let (request, limit) = match prepared {
                Ok(prepared) => prepared,
                Err(error) => {
                    replies.push(Err(error));
                    continue;
                }
            };
            let response = read_frame::<_, Response>(&mut channel)
                .context("could not read service response")
                .and_then(|response| {
                    remaining(deadline)?;
                    check(&request, limit, response)
                });
            match response {
                Ok(outcome) => replies.push(outcome),
                // The connection is no longer in step: it goes, and the
                // rest of the batch fails.
                Err(error) => {
                    replies.push(Err(error));
                    let rest = count - replies.len();
                    replies.extend(failed(rest, "connection unavailable"));
                    return replies;
                }
            }
        }
        self.channel = Some(channel);
        replies
    }
}

impl RemoteMailbox {
    /// Checks the bounds of a request and gives it its ID.
    fn prepare(
        &mut self,
        operation: Operation,
    ) -> Result<(Request, usize)> {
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
        let request = Request {
            version: PROTOCOL_VERSION,
            request_id: id,
            operation,
        };
        Ok((request, limit))
    }
}

/// Checks a response against its request. The outer error means that
/// the connection is out of step; the inner one is the error of the
/// service.
fn check(
    request: &Request,
    limit: usize,
    response: Response,
) -> Result<Result<Reply>> {
    ensure!(
        response.version == PROTOCOL_VERSION,
        "unsupported response version"
    );
    ensure!(
        response.request_id == request.request_id,
        "response ID mismatch"
    );
    if let Outcome::Ok(reply) = &response.outcome {
        ensure!(
            matches!(
                (&request.operation, reply),
                (Operation::Hello {}, Reply::Hello { .. })
                    | (Operation::CheckEnrollment { .. }, Reply::Done)
                    | (Operation::CreateLog { .. }, Reply::Log { .. })
                    | (Operation::Append { .. }, Reply::Appended { .. })
                    | (Operation::Fetch { .. }, Reply::Records { .. })
                    | (
                        Operation::CreateJoinBox { .. },
                        Reply::JoinBox { .. }
                    )
                    | (Operation::PostJoin { .. }, Reply::Posted { .. })
                    | (Operation::Answer { .. }, Reply::Done)
                    | (
                        Operation::FetchAnswer { .. },
                        Reply::Answer { .. }
                    )
                    | (Operation::FetchJoins { .. }, Reply::Joins { .. })
                    | (Operation::CloseJoinBox { .. }, Reply::Done)
                    | (Operation::RotateTokens { .. }, Reply::Done)
                    | (Operation::DeleteRecord { .. }, Reply::Done)
                    | (
                        Operation::TokenKeys { .. },
                        Reply::TokenKeys { .. }
                    )
                    | (Operation::Redeem { .. }, Reply::Registered { .. })
                    | (Operation::Issue { .. }, Reply::Issued { .. })
                    | (Operation::Exchange { .. }, Reply::Issued { .. })
                    | (Operation::MakeRight { .. }, Reply::Done)
                    | (Operation::Balance { .. }, Reply::Balance { .. })
                    | (
                        Operation::InviteState { .. },
                        Reply::InviteState { .. }
                    )
                    | (
                        Operation::DeleteLog { .. },
                        Reply::Refunded { .. }
                    )
                    | (Operation::Watch { .. }, Reply::Changed { .. })
                    | (Operation::Objects { .. }, Reply::Objects { .. })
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
    Ok(match response.outcome {
        Outcome::Ok(reply) => Ok(reply),
        Outcome::Error(code) => Err(ServiceError(code).into()),
    })
}
