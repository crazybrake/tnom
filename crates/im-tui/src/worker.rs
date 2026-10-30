use anyhow::{anyhow, Result};
use im_core::{
    client::{ChatId, Client, ConnectionInfo, Problem, Snapshot},
    mailbox::{Mailbox, ServiceError},
    vault::Vault,
};
use im_net::RemoteMailbox;
use im_wire::{Operation, Reply, Token};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

pub struct SetupInput {
    pub connection: ConnectionInfo,
    pub enrollment: Token,
}

pub enum Command {
    Unlock {
        path: PathBuf,
        password: Zeroizing<String>,
        setup: Option<SetupInput>,
    },
    Setup(SetupInput),
    CreateInvite,
    Import(Zeroizing<String>),
    Send(ChatId, Zeroizing<String>),
    Verify(ChatId, String),
    Draft(ChatId, Zeroizing<String>),
    Quit,
}

pub enum Event {
    NeedsSetup,
    Ready(Snapshot),
    Update(Snapshot, bool),
    Invitation(Zeroizing<String>, Snapshot),
    Imported(ChatId, Snapshot),
    Sent(ChatId, Zeroizing<String>, Snapshot),
    Verified(Snapshot),
    Failed(bool, &'static str),
    Stopped,
}

struct LazyMailbox {
    connection: ConnectionInfo,
    remote: Option<RemoteMailbox>,
    deadline: Option<Instant>,
}

enum Unlocked {
    Client(Client),
    NeedsSetup(Vault),
}

impl LazyMailbox {
    fn new(connection: ConnectionInfo) -> Self {
        Self { connection, remote: None, deadline: None }
    }
}

impl Mailbox for LazyMailbox {
    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
        if let Some(remote) = self.remote.as_mut() {
            remote.set_deadline(deadline);
        }
    }

    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let local = Instant::now() + Duration::from_secs(10);
        let deadline =
            self.deadline.map_or(local, |outer| outer.min(local));
        if self.remote.is_none() {
            self.remote = Some(RemoteMailbox::connect_with_deadline(
                &self.connection.endpoint,
                self.connection.pin.clone(),
                Some(deadline),
            )?);
        }
        if let Some(remote) = self.remote.as_mut() {
            remote.set_deadline(Some(deadline));
        }
        let result = self
            .remote
            .as_mut()
            .ok_or_else(|| anyhow!("connection unavailable"))?
            .request(operation);
        if result.as_ref().is_err_and(|error| !error.is::<ServiceError>())
        {
            self.remote = None;
        }
        result
    }
}

pub fn spawn() -> Result<(SyncSender<Command>, Receiver<Event>)> {
    let (commands, incoming) = mpsc::sync_channel(4);
    let (events, output) = mpsc::sync_channel(8);
    thread::Builder::new()
        .name("profile-worker".into())
        .spawn(move || run(incoming, events))?;
    Ok((commands, output))
}

fn unlock(
    path: PathBuf,
    password: Zeroizing<String>,
    setup: Option<SetupInput>,
) -> Result<Unlocked> {
    let vault = if path.try_exists()? {
        Vault::open(&path, password.as_bytes())?
    } else {
        Vault::create(&path, password.as_bytes())?
    };
    drop(password);
    match setup {
        Some(setup) => {
            let mailbox =
                Box::new(LazyMailbox::new(setup.connection.clone()));
            Client::initialize(
                vault,
                mailbox,
                setup.connection,
                setup.enrollment,
            )
            .map(Unlocked::Client)
        }
        None => {
            let Some(connection) = Client::connection(&vault)? else {
                return Ok(Unlocked::NeedsSetup(vault));
            };
            Client::open(vault, Box::new(LazyMailbox::new(connection)))
                .map(Unlocked::Client)
        }
    }
}

fn apply(client: &mut Client, command: Command) -> Result<Option<Event>> {
    let event = match command {
        Command::CreateInvite => {
            let text = Zeroizing::new(client.create_invitation()?);
            Event::Invitation(text, client.snapshot()?)
        }
        Command::Import(text) => {
            let chat = client.import_invitation(text.as_str())?;
            Event::Imported(chat, client.snapshot()?)
        }
        Command::Send(chat, text) => {
            client.send(chat.clone(), text.as_str())?;
            Event::Sent(chat, text, client.snapshot()?)
        }
        Command::Verify(chat, code) => {
            client.verify(chat, &code)?;
            Event::Verified(client.snapshot()?)
        }
        Command::Draft(chat, text) => {
            client.set_draft(chat, text.as_str())?;
            return Ok(None);
        }
        Command::Quit => return Ok(Some(Event::Stopped)),
        Command::Unlock { .. } | Command::Setup(_) => {
            return Err(anyhow!("already open"));
        }
    };
    Ok(Some(event))
}

fn action_failure_message(error: &anyhow::Error) -> &'static str {
    Problem::from_error(error).map_or(
        "Action could not complete; check chat status",
        Problem::description,
    )
}

fn sync_online(result: &Result<()>) -> bool {
    result.is_ok()
        || result
            .as_ref()
            .is_err_and(|error| Problem::from_error(error).is_some())
}

fn run(commands: Receiver<Command>, events: SyncSender<Event>) {
    let mut client = None;
    let mut pending_vault = None;
    let mut last_sync = Instant::now();
    loop {
        match commands.recv_timeout(Duration::from_millis(100)) {
            Ok(Command::Unlock { path, password, setup })
                if client.is_none() =>
            {
                match unlock(path, password, setup) {
                    Ok(Unlocked::Client(opened)) => {
                        match opened.snapshot() {
                            Ok(snapshot) => {
                                client = Some(opened);
                                if events
                                    .send(Event::Ready(snapshot))
                                    .is_err()
                                {
                                    return;
                                }
                            }
                            Err(_) => {
                                let _ = events.send(Event::Failed(
                                    true,
                                    "Profile could not open",
                                ));
                            }
                        }
                    }
                    Ok(Unlocked::NeedsSetup(vault)) => {
                        pending_vault = Some(vault);
                        if events.send(Event::NeedsSetup).is_err() {
                            return;
                        }
                    }
                    Err(_) => {
                        let _ = events.send(Event::Failed(
                            true,
                            "Unlock or setup failed",
                        ));
                    }
                }
            }
            Ok(Command::Setup(setup)) if client.is_none() => {
                if let Some(vault) = pending_vault.take() {
                    let mailbox = Box::new(LazyMailbox::new(
                        setup.connection.clone(),
                    ));
                    let initialized = Client::initialize(
                        vault,
                        mailbox,
                        setup.connection,
                        setup.enrollment,
                    );
                    match initialized {
                        Ok(opened) => match opened.snapshot() {
                            Ok(snapshot) => {
                                client = Some(opened);
                                let _ =
                                    events.send(Event::Ready(snapshot));
                            }
                            Err(_) => {
                                let _ = events.send(Event::Failed(
                                    true,
                                    "Profile could not open",
                                ));
                            }
                        },
                        Err(_) => {
                            let _ = events.send(Event::Failed(
                                true,
                                "Setup failed; unlock to retry",
                            ));
                        }
                    }
                }
            }
            Ok(Command::Quit) => {
                let _ = events.send(Event::Stopped);
                return;
            }
            Ok(command) => {
                if let Some(client) = client.as_mut() {
                    match apply(client, command) {
                        Ok(Some(event)) => {
                            if events.send(event).is_err() {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            if events
                                .send(Event::Failed(
                                    false,
                                    action_failure_message(&error),
                                ))
                                .is_err()
                            {
                                return;
                            }
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if last_sync.elapsed() >= Duration::from_secs(1) {
            if let Some(client) = client.as_mut() {
                let result = client.sync();
                let online = sync_online(&result);
                if let Err(error) = &result {
                    if let Some(problem) = Problem::from_error(error) {
                        if events
                            .send(Event::Failed(
                                false,
                                problem.description(),
                            ))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                if let Ok(snapshot) = client.snapshot() {
                    if events
                        .send(Event::Update(snapshot, online))
                        .is_err()
                    {
                        return;
                    }
                }
            }
            last_sync = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::{client::Problem, mailbox::ServiceError};
    use im_wire::Code;

    #[test]
    fn permanent_service_failure_is_not_an_offline_connection() {
        let failure = Err(ServiceError(Code::Expired).into());
        assert!(sync_online(&failure));
    }

    #[test]
    fn quota_action_reports_quota_instead_of_reconnection_advice() {
        let failure = ServiceError(Code::Quota).into();
        assert_eq!(
            action_failure_message(&failure),
            Problem::Quota.description()
        );
    }
}
