use crate::backup::Backups;
use crate::tor::{SleepWatch, Tor, TorFactory};
use crate::watcher::{Backoff, Wake, Watchers};
use anyhow::{anyhow, Result};
use im_core::backup::FileError;
use im_core::client::{
    delete_restored, restore, restored_views, Appearance, AppearanceField,
    BackupView, ChatView, Restore, Roots, WatchPlan,
};
use im_core::vault::{profile_exists, NotAProfile};
use im_core::{
    client::{check_bridges, vault_bridges, Bridges},
    client::{
        ChatId, ChatServerDown, Client, ConnectionInfo, Connector,
        DeviceProblem, GatewayId, GroupProblem, InviteOptions,
        JoinProblem, NewDirect, Problem, RedeemProblem, Snapshot,
    },
    group::{MemberId, Rights, Role},
    mailbox::{Mailbox, ServiceError},
    profile_lock::ProfileBusy,
    vault::{Vault, WrongPassword},
};
use im_net::{Cancellation, OnionDialer, TorStatus};
use im_wire::{Operation, Reply, Token};
use std::{
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
        Arc, Weak,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use zeroize::Zeroizing;

#[derive(Clone)]
pub struct SetupInput {
    pub connection: ConnectionInfo,
    pub enrollment: Token,
}

/// A link code and the name of this device. The code holds a secret.
#[derive(Clone)]
pub struct LinkInput {
    pub code: Zeroizing<String>,
    pub name: String,
}

/// A voucher code of a gateway. The code holds a right, so it is a
/// secret.
#[derive(Clone)]
pub struct VoucherInput {
    pub code: Zeroizing<String>,
}

/// A contact code or a group code. The code holds a secret.
#[derive(Clone)]
pub struct CodeInput {
    pub code: Zeroizing<String>,
}

/// The general text of an action that failed for no known reason.
pub const ACTION_FAILED: &str =
    "Action could not complete; check the connection";

/// The notice of a start whose personal code had a used right.
pub const RIGHT_USED: &str =
    "This invitation was already used; you have the chat only";

/// The notice of a profile that opened with no chat.
pub const CHAT_NOT_OPEN: &str =
    "The chat could not open; ask for a new code";

/// The notices of a change of the code warning.
pub const WARNING_ON: &str =
    "A warning shows before a code goes into a chat";
pub const WARNING_OFF: &str = "A code goes into a chat with no warning";

/// How a new profile gets its service: a server code with the
/// enrollment secret, a link code of the first device, a voucher
/// code of a gateway, or a contact or group code (one chat, no
/// access).
#[derive(Clone)]
pub enum Start {
    Server(SetupInput),
    Link(LinkInput),
    Voucher(VoucherInput),
    Code(CodeInput),
}

impl From<SetupInput> for Start {
    fn from(setup: SetupInput) -> Self {
        Self::Server(setup)
    }
}

impl Start {
    /// Makes the client of a new profile. The notice is set when the
    /// profile opened but its first chat did not (a personal code
    /// registered it, then the join failed).
    fn begin(
        self,
        vault: Vault,
        cancellation: &Cancellation,
        tor: &Arc<Tor>,
    ) -> Result<(Client, Option<&'static str>)> {
        let opened = |client| Ok((client, None));
        match self {
            Self::Server(setup) => Client::initialize(
                vault,
                connector(cancellation, tor),
                setup.connection,
                setup.enrollment,
            )
            .and_then(opened),
            Self::Link(link) => Client::initialize_from_link(
                vault,
                connector(cancellation, tor),
                &link.code,
                &link.name,
            )
            .map(|(client, _)| (client, None)),
            Self::Voucher(voucher) => Client::initialize_with_voucher(
                vault,
                connector(cancellation, tor),
                &voucher.code,
            )
            .and_then(opened),
            Self::Code(chat) => {
                let (client, joined) = Client::start_from_code(
                    vault,
                    connector(cancellation, tor),
                    &chat.code,
                )?;
                let notice = match joined {
                    Err(_) => Some(CHAT_NOT_OPEN),
                    Ok(_) if client.right_used() => Some(RIGHT_USED),
                    Ok(_) => None,
                };
                Ok((client, notice))
            }
        }
    }
}

pub enum Command {
    NativeSettings {
        view: crate::view::ViewId,
        request: u64,
        operation: crate::native_settings::SettingsOperation,
    },
    /// Retain the vault, but pause network work outside iOS runtime.
    NetworkActive(bool, u64),
    Unlock {
        path: PathBuf,
        password: Zeroizing<String>,
        setup: Option<Start>,
    },
    Setup(Start),
    CreateContact(NewDirect),
    CreatePersonalInvitation {
        view: crate::view::ViewId,
        request: u64,
        server: im_core::client::ServerKey,
        new: NewDirect,
        with_access: bool,
    },
    CreateContactOn(im_core::client::GatewayId, NewDirect),
    /// A contact code with a right to register (a personal
    /// invitation).
    CreateInvitation(NewDirect),
    CreateInvitationOn(im_core::client::GatewayId, NewDirect),
    Import(Zeroizing<String>, Option<String>),
    Send(ChatId, Zeroizing<String>),
    PreviewSend(ChatId, String, Zeroizing<String>),
    Verify(ChatId, String),
    Draft(ChatId, Zeroizing<String>),
    /// The chat of the main view, kept in the encrypted profile.
    LastChat(Option<ChatId>),
    /// The warning before a code goes into a chat, kept in the profile.
    SetCodeWarning(bool),
    RememberGroupServer(im_core::client::ServerKey),
    RemoveServer(im_core::client::ServerKey),
    SetServerAlias(im_core::client::ServerKey, Option<String>),
    LoadAppearance,
    SetAppearance(Option<ChatId>, AppearanceField, Option<u32>),
    Rename(ChatId, String),
    MarkRead(ChatId),
    /// Drop the open vault and connection but keep the worker alive.
    Lock,
    Quit,
    CreateGroup(String),
    CreateGroupAt(im_core::client::ServerKey, String),
    CreateGroupOn(im_core::client::GatewayId, String),
    CreateInvite(ChatId, InviteOptions),
    Revoke(ChatId, usize),
    Approve(ChatId, usize),
    Reject(ChatId, usize),
    SetRole(ChatId, MemberId, Role),
    SetAdminRights(ChatId, Rights),
    Remove(ChatId, MemberId),
    Leave(ChatId),
    DeleteHere(ChatId),
    VerifyMember(ChatId, MemberId, String),
    Enroll(Token),
    /// Uses a voucher code on a gateway of this profile.
    Redeem {
        code: Zeroizing<String>,
    },
    /// Lifts the halt of a gateway after a key split or a bad key.
    ResumeGateway {
        id: GatewayId,
    },
    SetName(ChatId, Option<String>),
    Alias(ChatId, MemberId, Option<String>),
    Title(ChatId, String),
    DeleteMessage(ChatId, String),
    /// Asks a member for access; the gateway of the chat pays.
    AskAccess(ChatId, MemberId),
    OfferAccess(ChatId, MemberId),
    AnswerAsk(ChatId, Token, bool),
    CancelAsk(ChatId, Token),
    LinkDevice(crate::view::ViewId, Zeroizing<String>),
    /// Removes another own device; the password is checked again.
    RemoveDevice(im_core::group::MemberId, Zeroizing<String>),
    JoinDevice(Zeroizing<String>, String),
    ConfirmLink(bool),
    AskHistory,
    OpenSaved,
    /// The Tor bridges of the profile. Before a profile opens they are
    /// kept for it and its first connection.
    SetBridges(Bridges),
    /// A recovery key that the person wrote down.
    RecoveryKey(im_core::backup::RecoveryKey),
    /// The same after the person accepted that chats are lost.
    RecoveryKeyWithLoss(im_core::backup::RecoveryKey),
    /// The words of the recovery key on the device that took the place
    /// of a lost primary.
    TakeRoots {
        key: im_core::backup::RecoveryKey,
    },
    /// The person closed the guide of the restore.
    CloseGuide,
    BackupFolder(PathBuf),
    /// Reads the chats of an archive into a profile with no server yet.
    Restore {
        file: PathBuf,
        key: im_core::backup::RecoveryKey,
    },
    BackupNow,
    /// The person does not want a recovery key or an archive now.
    BackupLater,
    /// Write one file into this directory for the person to send.
    ShareBackup(PathBuf),
    /// True when the person sent the file. The file goes.
    BackupSent(bool),
}

pub enum Event {
    NativeSettings {
        view: crate::view::ViewId,
        request: u64,
        result:
            Result<crate::native_settings::SettingsApplied, &'static str>,
    },
    GroupServerSaved(im_core::client::ServerKey, Result<(), &'static str>),
    ServerRemoved(im_core::client::ServerKey, Snapshot),
    AccessAnswerFailed(ChatId, &'static str),
    Locked,
    NeedsSetup,
    /// A chat to open in the active view, with no notice.
    Opened(ChatId, Snapshot),
    Ready(Snapshot),
    Appearance(Appearance),
    AppearanceSaved(Result<Appearance, &'static str>),
    Update(Snapshot, bool),
    /// A sync attempt started or ended on the worker.
    Connecting(bool),
    /// The worker crossed the foreground generation boundary.
    NetworkResumed(u64),
    Invitation(Zeroizing<String>, Snapshot),
    PersonalInvitationReady(
        crate::view::ViewId,
        u64,
        Zeroizing<String>,
        Snapshot,
    ),
    PersonalInvitationFailed(crate::view::ViewId, u64, &'static str),
    /// The code of a device link; it is also in the snapshot.
    LinkCode(crate::view::ViewId, Zeroizing<String>, Snapshot),
    LinkFailed(crate::view::ViewId, &'static str),
    /// The check words of a device link.
    LinkSas(String, Snapshot),
    /// The primary accepted (true) or rejected the device by this name.
    LinkDone(bool, String, Snapshot),
    Imported(ChatId, Snapshot),
    Sent(ChatId, Zeroizing<String>, Snapshot),
    /// A send of this text to this chat failed; the text goes back to the
    /// composer.
    SendFailed(ChatId, Zeroizing<String>, &'static str),
    PreviewSent(ChatId, String, Snapshot),
    PreviewSendFailed(ChatId, String),
    /// The text is in the outbox, but the snapshot after it failed. It
    /// goes out later, so it is not a failed send.
    SendStored(ChatId, Zeroizing<String>),
    PreviewStored(ChatId, String),
    Verified(Snapshot),
    Renamed(Snapshot),
    Read(Snapshot),
    /// A group change is saved; it reaches the others with the next
    /// sync.
    Changed(&'static str, Snapshot),
    ChatLeft(ChatId, &'static str, Snapshot),
    LeaveFailed(ChatId, &'static str),
    /// An own name change is sent. It names other own groups with the
    /// same own name.
    Named(Vec<String>, Snapshot),
    Created(ChatId, Snapshot),
    GroupCreationFailed(&'static str),
    Synced(u64),
    Failed(bool, &'static str),
    /// The profile did not open; the reason is typed.
    UnlockFailed(UnlockFailure),
    /// A failure with no link to the action that the user waits for.
    Problem(&'static str),
    /// A leave could not reach the server of this chat; the chat stays.
    ServerDown(ChatId),
    /// The state of Tor changed.
    Tor(TorStatus),
    /// The Tor bridges of the profile, after an unlock or a change.
    Bridges(Bridges),
    /// The state of the backups, after an unlock and when it changed.
    Backup(BackupView),
    /// The file of `ShareBackup`, or why there is none.
    BackupFile(Result<PathBuf, im_core::client::BackupProblem>),
    /// The chats of a backup in a profile that has no server yet.
    Restored(Vec<ChatView>),
    /// One of them is deleted before the setup; these stay.
    RestoredDeleted(Vec<ChatView>),
    RestoreFailed(&'static str),
    /// The answer to `TakeRoots`.
    RootsTaken(Result<Roots, &'static str>),
    Stopped,
}

/// Why a profile did not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnlockFailure {
    /// Another client holds the profile.
    Busy,
    /// The password is wrong.
    Password,
    /// A contact or group code was refused; the text names the reason
    /// (a damaged, an older, or a newer code) and has no secret.
    Code(&'static str),
    Storage,
    Connection,
    /// The code names no `HOST:PORT`.
    Endpoint,
    /// The key of the server is not the pin of the code.
    ServerKey,
    /// Tor did not reach the onion server.
    Tor,
    /// Nothing listens at the address.
    Refused,
    /// No answer before the deadline.
    NoAnswer,
    Service,
    Device(DeviceProblem),
    /// A newer version made the profile; it stays as it is.
    Newer,
    /// The profile directory holds files that are not of a profile.
    OtherFiles,
    Other,
}

impl UnlockFailure {
    /// Fixed text only: never expose endpoint, code, or library errors.
    pub fn setup_description(self) -> Option<&'static str> {
        Some(match self {
            Self::Code(text) => text,
            Self::Storage => "The protected profile could not be opened",
            Self::Connection => {
                "Could not connect securely to the server; \
                 check network access and try again"
            }
            Self::Endpoint => crate::onboard::NO_ADDRESS,
            Self::ServerKey => {
                "The server key does not match the code; ask for a new \
                 code"
            }
            Self::Tor => {
                "Tor could not reach the server; check the network and \
                 try again"
            }
            Self::Refused => {
                "The server refused the connection; it may be down"
            }
            Self::NoAnswer => {
                "The server did not answer in time; try again"
            }
            Self::Service => {
                "The server refused the setup request; try again later"
            }
            Self::Device(problem) => problem.description(),
            Self::Newer => {
                "This profile was made by a newer version of tnom. \
                 Update the app."
            }
            Self::OtherFiles => {
                "The profile folder holds other files; choose an empty \
                 or a new folder"
            }
            Self::Busy | Self::Password | Self::Other => return None,
        })
    }
}

impl std::fmt::Display for UnlockFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.setup_description().unwrap_or("Unlock failed"))
    }
}
impl std::error::Error for UnlockFailure {}

/// Why a start failed. A refused code, a device link, the storage, the
/// network, or the service give a fixed reason; any other error stays
/// the general failure.
fn failure_of(error: &anyhow::Error) -> UnlockFailure {
    if error.is::<ProfileBusy>() {
        UnlockFailure::Busy
    } else if error.is::<WrongPassword>() {
        UnlockFailure::Password
    } else if error.is::<im_core::vault::NewerProfile>() {
        UnlockFailure::Newer
    } else if error.is::<NotAProfile>() {
        UnlockFailure::OtherFiles
    } else if let Some(problem) = error.downcast_ref::<JoinProblem>() {
        UnlockFailure::Code(problem.description())
    } else if let Some(problem) = error.downcast_ref::<RedeemProblem>() {
        UnlockFailure::Code(problem.description())
    } else if let Some(problem) = error.downcast_ref::<DeviceProblem>() {
        UnlockFailure::Device(*problem)
    } else if error.is::<ServiceError>() {
        UnlockFailure::Service
    } else if let Some(failure) = error.downcast_ref::<TransportFailure>()
    {
        connection_failure(&failure.0)
    } else {
        error
            .downcast_ref::<UnlockFailure>()
            .copied()
            .unwrap_or(UnlockFailure::Other)
    }
}

/// The cause of a failed connection, in fixed words: no address, key,
/// or text of a library goes out.
fn connection_failure(error: &anyhow::Error) -> UnlockFailure {
    use std::io::ErrorKind;
    if error.is::<im_net::InvalidEndpoint>() {
        return UnlockFailure::Endpoint;
    }
    if error.is::<im_core::mailbox::TorNotReady>() {
        return UnlockFailure::Tor;
    }
    if format!("{error:#}").contains(im_net::PIN_MISMATCH) {
        return UnlockFailure::ServerKey;
    }
    let kind = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    match kind {
        Some(ErrorKind::ConnectionRefused) => UnlockFailure::Refused,
        Some(ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
            UnlockFailure::NoAnswer
        }
        _ => UnlockFailure::Connection,
    }
}

#[derive(Debug)]
struct TransportFailure(anyhow::Error);

impl std::fmt::Display for TransportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for TransportFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

/// A connect may take longer than the request: through Tor it waits up
/// to `BOOTSTRAP_WAIT`. The request then gets its own time again.
fn after_connect(deadline: Instant, budget: Duration) -> Instant {
    deadline.max(Instant::now() + budget)
}

type Dial = Box<
    dyn FnMut(&ConnectionInfo, Instant) -> Result<Box<dyn Mailbox>> + Send,
>;

/// The connector of the client: one `LazyMailbox` for each gateway. An
/// onion server goes through `tor`.
fn connector(
    cancellation: &Cancellation,
    tor: &Arc<Tor>,
) -> Box<dyn Connector> {
    Box::new(crate::connections::Connections::new(
        cancellation.clone(),
        tor.clone(),
    ))
}

pub(crate) struct LazyMailbox {
    connection: ConnectionInfo,
    connect: Dial,
    remote: Option<Box<dyn Mailbox>>,
    deadline: Option<Instant>,
    cancellation: Cancellation,
}

enum Unlocked {
    Client(Box<Client>, Option<&'static str>),
    NeedsSetup(Vault),
}

impl LazyMailbox {
    pub(crate) fn with_dial(
        connection: ConnectionInfo,
        cancellation: Cancellation,
        connect: Dial,
    ) -> Self {
        Self {
            connection,
            cancellation,
            connect,
            remote: None,
            deadline: None,
        }
    }
    #[cfg(test)]
    fn new(
        connection: ConnectionInfo,
        cancellation: Cancellation,
        tor: Arc<Tor>,
    ) -> Self {
        let signal = cancellation.clone();
        Self {
            connection,
            connect: Box::new(move |connection, deadline| {
                let remote = im_net::RemoteMailbox::connect_cancellable(
                    &connection.endpoint,
                    connection.pin.clone(),
                    deadline,
                    signal.clone(),
                    Some(tor.clone() as Arc<dyn im_net::OnionDialer>),
                )?;
                Ok(Box::new(remote) as Box<dyn Mailbox>)
            }),
            remote: None,
            deadline: None,
            cancellation,
        }
    }

    #[cfg(test)]
    fn with_connector(connection: ConnectionInfo, connect: Dial) -> Self {
        Self {
            connection,
            connect,
            remote: None,
            deadline: None,
            cancellation: Cancellation::default(),
        }
    }

    fn send(
        &mut self,
        operation: Operation,
        deadline: Instant,
    ) -> Result<Reply> {
        if self.cancellation.is_cancelled() {
            return Err(anyhow!("network operation cancelled"));
        }
        let mut deadline = deadline;
        if self.remote.is_none() {
            let budget =
                deadline.saturating_duration_since(Instant::now());
            self.remote =
                Some((self.connect)(&self.connection, deadline)?);
            deadline = after_connect(deadline, budget);
        }
        let remote = self
            .remote
            .as_mut()
            .ok_or_else(|| anyhow!("connection unavailable"))?;
        remote.set_deadline(Some(deadline));
        let result = remote.request(operation);
        if result.as_ref().is_err_and(|error| !error.is::<ServiceError>())
        {
            self.remote = None;
        }
        result
    }

    fn send_many(
        &mut self,
        operations: Vec<Operation>,
        deadline: Instant,
    ) -> Vec<Result<Reply>> {
        let mut deadline = deadline;
        if self.remote.is_none() {
            let budget =
                deadline.saturating_duration_since(Instant::now());
            match (self.connect)(&self.connection, deadline) {
                Ok(remote) => {
                    self.remote = Some(remote);
                    deadline = after_connect(deadline, budget);
                }
                Err(error) => {
                    let text = format!("{error:#}");
                    let tor = im_core::mailbox::is_tor_wait(&error);
                    let pending =
                        im_core::mailbox::is_connection_pending(&error);
                    return operations
                        .iter()
                        .map(|_| {
                            Err(if tor {
                                im_core::mailbox::TorNotReady.into()
                            } else if pending {
                                im_core::mailbox::ConnectionPending.into()
                            } else {
                                anyhow!(text.clone())
                            })
                        })
                        .collect();
                }
            }
        }
        let Some(remote) = self.remote.as_mut() else {
            return operations
                .iter()
                .map(|_| Err(anyhow!("connection unavailable")))
                .collect();
        };
        remote.set_deadline(Some(deadline));
        let replies = remote.request_many(operations);
        if replies.iter().any(|reply| {
            reply.as_ref().is_err_and(|error| !error.is::<ServiceError>())
        }) {
            self.remote = None;
        }
        replies
    }
}

impl Mailbox for LazyMailbox {
    fn request_many(
        &mut self,
        operations: Vec<Operation>,
    ) -> Vec<Result<Reply>> {
        for operation in &operations {
            tracing::debug!(operation = operation.kind(), "request");
        }
        let local = Instant::now() + Duration::from_secs(10);
        let deadline =
            self.deadline.map_or(local, |outer| outer.min(local));
        // As for one request: an old connection that the server closed
        // fails before the batch arrives, and one new connection tries
        // again. A batch holds reads only.
        let reused = self.remote.is_some();
        let replies = self.send_many(operations.clone(), deadline);
        if reused && self.remote.is_none() {
            return self.send_many(operations, deadline);
        }
        replies
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
        if let Some(remote) = self.remote.as_mut() {
            remote.set_deadline(deadline);
        }
    }

    fn request(&mut self, operation: Operation) -> Result<Reply> {
        tracing::debug!(operation = operation.kind(), "request");
        let deadline = im_net::request_deadline(&operation, self.deadline);
        // The server closes an idle connection, so a request on an old
        // connection can fail before it arrives. One new connection then
        // tries again; the client handles a record that came twice.
        let kind = operation.kind();
        let reused = self.remote.is_some();
        let result = self.send(operation.clone(), deadline);
        let result = if reused
            && self.remote.is_none()
            && !self.cancellation.is_cancelled()
        {
            self.send(operation, deadline)
        } else {
            result
        };
        result.map_err(|error| {
            if error.is::<ServiceError>() {
                error
            } else {
                if !self.cancellation.is_cancelled() {
                    tracing::debug!(
                        operation = kind,
                        error = %format_args!("{error:#}"),
                        "mailbox request failed"
                    );
                }
                TransportFailure(error).into()
            }
        })
    }
}

pub fn spawn() -> Result<(SyncSender<Command>, Receiver<Event>)> {
    spawn_cancellable(Cancellation::default())
        .map(|(commands, events, _)| (commands, events))
}

pub(crate) fn spawn_cancellable(
    cancellation: Cancellation,
) -> Result<(SyncSender<Command>, Receiver<Event>, TorChoice)> {
    spawn_tor(cancellation, arti())
}

/// The Tor of all clients: Arti with platform bridge transports.
fn arti() -> TorFactory {
    Arc::new(im_tor::arti)
}

/// How often the worker looks at the state of Tor.
const TOR_STATUS_EVERY: Duration = Duration::from_millis(250);

/// The screens apply a choice of bridges at once, not after the pass of
/// the worker: a pass that waits for a Tor that does not work can take
/// minutes, and a restart of Tor is the way out of it. The thread of the
/// Tor state restarts Tor, so that the screens do not wait for the stop
/// of the old one; a dial that waits then goes to the new Tor.
enum TorControl {
    Choose(Bridges),
    Pause,
    Resume,
}

pub(crate) struct TorChoice {
    tor: Weak<Tor>,
    choices: mpsc::Sender<TorControl>,
}

impl TorChoice {
    /// A choice that goes nowhere, for a session with no worker.
    #[cfg(test)]
    pub(crate) fn none() -> Self {
        Self { tor: Weak::new(), choices: mpsc::channel().0 }
    }

    pub(crate) fn automatic_bridges(&self, enabled: bool) {
        if let Some(tor) = self.tor.upgrade() {
            tor.automatic_fallback
                .store(enabled, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Stop Tor for the background, also while the worker is busy.
    pub(crate) fn pause(&self) {
        let _ = self.choices.send(TorControl::Pause);
    }

    /// Wake Tor independently of a worker blocked in an old dial.
    pub(crate) fn resume(&self) {
        let _ = self.choices.send(TorControl::Resume);
    }

    /// Restart Tor with these bridges now. The worker saves them when it
    /// reads `Command::SetBridges`, and does not restart Tor again.
    pub(crate) fn choose(&self, bridges: Bridges) {
        let Some(tor) = self.tor.upgrade() else {
            return;
        };
        tor.expect(bridges.clone());
        drop(tor);
        let _ = self.choices.send(TorControl::Choose(bridges));
    }
}

#[cfg(test)]
pub(crate) fn spawn_with(
    cancellation: Cancellation,
    factory: TorFactory,
) -> Result<(SyncSender<Command>, Receiver<Event>)> {
    spawn_tor(cancellation, factory)
        .map(|(commands, events, _)| (commands, events))
}

pub(crate) fn spawn_tor(
    cancellation: Cancellation,
    factory: TorFactory,
) -> Result<(SyncSender<Command>, Receiver<Event>, TorChoice)> {
    let (commands, incoming) = mpsc::sync_channel(4);
    let (events, output) = mpsc::sync_channel(8);
    let (choose, choices) = mpsc::channel::<TorControl>();
    let tor = Tor::new(factory);
    let choice = TorChoice { tor: Arc::downgrade(&tor), choices: choose };
    // The state of Tor shows while a pass waits for a connection.
    let watched = Arc::downgrade(&tor);
    let status = events.clone();
    thread::Builder::new().name("tor-status".into()).spawn(move || {
        let mut last = TorStatus::Off;
        let mut sleep = SleepWatch::new();
        loop {
            let controlled = match choices.recv_timeout(TOR_STATUS_EVERY) {
                Ok(control) => match watched.upgrade() {
                    Some(tor) => {
                        match control {
                            TorControl::Choose(bridges) => {
                                tor.choose(bridges)
                            }
                            TorControl::Resume => {
                                tor.resume();
                            }
                            TorControl::Pause => tor.pause(),
                        }
                        true
                    }
                    None => return,
                },
                Err(RecvTimeoutError::Timeout) => false,
                // the screens are gone; the worker may still stop
                Err(RecvTimeoutError::Disconnected) => {
                    thread::sleep(TOR_STATUS_EVERY);
                    false
                }
            };
            let Some(tor) = watched.upgrade() else {
                return;
            };
            let woke = sleep.woke(Instant::now(), SystemTime::now());
            if woke && !controlled && tor.restart() {
                tracing::info!("the computer woke: Tor restarts");
            }
            let fallback = tor.fallback(Instant::now());
            let now = tor.status();
            drop(tor);
            if let Some(bridges) = fallback {
                tracing::info!("Tor makes no progress: Snowflake");
                if status.send(Event::Bridges(bridges)).is_err() {
                    return;
                }
            }
            if now != last {
                last = now.clone();
                if status.send(Event::Tor(now)).is_err() {
                    return;
                }
            }
        }
    })?;
    thread::Builder::new()
        .name("profile-worker".into())
        .spawn(move || run(incoming, events, cancellation, tor))?;
    Ok((commands, output, choice))
}

fn unlock(
    path: PathBuf,
    password: Zeroizing<String>,
    setup: Option<Start>,
    cancellation: &Cancellation,
    tor: &Arc<Tor>,
) -> Result<Unlocked> {
    let vault = if profile_exists(&path)? {
        Vault::open(&path, password.as_bytes())
    } else {
        Vault::create(&path, password.as_bytes())
    }
    .map_err(|error| error.context(UnlockFailure::Storage))?;
    drop(password);
    // The bridges are known before the first connection of a setup.
    tor.open(
        im_net::tor_dirs(&path),
        vault_bridges(&vault).unwrap_or_default(),
    );
    match setup {
        Some(start) => start.begin(vault, cancellation, tor).map(
            |(client, notice)| Unlocked::Client(Box::new(client), notice),
        ),
        None => {
            if Client::connection(&vault)?.is_none() {
                return Ok(Unlocked::NeedsSetup(vault));
            }
            Client::open(vault, connector(cancellation, tor))
                .map(|client| Unlocked::Client(Box::new(client), None))
        }
    }
}

const RESTORED_LOCKED: &str =
    "The restore is done, but the profile did not open. Unlock it to go \
     on";
const NOT_SAVED: &str = "The history could not be saved";

fn restore_file(
    vault: &mut Vault,
    file: &std::path::Path,
    key: &im_core::backup::RecoveryKey,
) -> Result<Restore, &'static str> {
    let input = std::fs::File::open(file)
        .map_err(|_| FileError::Io.description())?;
    restore(vault, std::io::BufReader::new(input), key).map_err(|error| {
        tracing::info!(%error, "restore failed");
        error
            .downcast_ref::<FileError>()
            .map_or(NOT_SAVED, |problem| problem.description())
    })
}

/// The profile keeps the bridges that the person chose before it
/// opened.
fn keep_bridges(client: &mut Client, tor: &Tor) {
    if let Some(bridges) = tor.take_unsaved() {
        if let Err(error) = client.set_bridges(&bridges) {
            tracing::warn!(error = %format_args!("{error:#}"), "bridges");
        }
    }
}

struct PendingReconnect {
    view: crate::view::ViewId,
    request: u64,
    key: im_core::client::ServerKey,
    deadline: Instant,
}

impl PendingReconnect {
    fn result(
        &self,
        snapshot: &Snapshot,
        now: Instant,
    ) -> Option<
        Result<crate::native_settings::SettingsApplied, &'static str>,
    > {
        let Some(server) =
            snapshot.gateways.iter().find(|server| server.key == self.key)
        else {
            return Some(Err("Server is no longer available"));
        };
        if server.confirmed
            && server.problem.is_none()
            && server.halted.is_none()
        {
            return Some(Ok(crate::native_settings::SettingsApplied {
                snapshot: snapshot.clone(),
                appearance: None,
                bridges: None,
                code: None,
            }));
        }
        if now < self.deadline
            && server.halted.is_none()
            && (server.problem.is_none()
                || matches!(
                    server.problem,
                    Some(Problem::WaitingForTor | Problem::Connecting)
                ))
        {
            return None;
        }
        Some(Err("Could not reconnect; check the server status"))
    }
}

fn apply_settings_with_tor(
    client: Option<&mut Client>,
    operation: crate::native_settings::SettingsOperation,
    tor: &Tor,
) -> Result<crate::native_settings::SettingsApplied, &'static str> {
    let ahead = match &operation {
        crate::native_settings::SettingsOperation::Bridges(bridges) => {
            tor.applied_ahead(bridges)
        }
        _ => false,
    };
    let result =
        client.ok_or("The profile is closed").and_then(|client| {
            apply_settings(client, operation)
                .map_err(|e| action_failure_message(&e))
        });
    if let Ok(applied) = &result {
        if let Some(bridges) = &applied.bridges {
            if !ahead {
                tor.choose(bridges.clone());
            }
            tor.take_unsaved();
        }
    }
    result
}

fn apply_settings(
    client: &mut Client,
    operation: crate::native_settings::SettingsOperation,
) -> Result<crate::native_settings::SettingsApplied> {
    use crate::native_settings::{SettingsApplied, SettingsOperation};
    let mut code = None;
    let mut appearance = None;
    let mut bridges = None;
    match operation {
        SettingsOperation::Reconnect(key) => {
            client.reconnect_server(key)?;
        }
        SettingsOperation::ServerAlias(key, alias) => {
            client.set_server_alias(key, alias.as_deref())?;
        }
        SettingsOperation::CodeWarning(on) => {
            client.set_code_warning(on)?
        }
        SettingsOperation::Bridges(choice) => {
            check_bridges(&choice)?;
            client.set_bridges(&choice)?;
            bridges = Some(choice);
        }
        SettingsOperation::Background(color) => {
            client.set_appearance(
                None,
                AppearanceField::Background,
                color,
            )?;
            appearance = Some(client.appearance_for_chats()?);
        }
        SettingsOperation::AskHistory => client.ask_history()?,
        SettingsOperation::Link(password) => {
            code = Some(Zeroizing::new(
                client.link_device(password.as_bytes())?,
            ));
        }
        SettingsOperation::Remove(leaf, password) => {
            client.remove_device(&leaf, password.as_bytes())?;
        }
        SettingsOperation::Join { code, name } => {
            client.join_device(&code, &name)?;
        }
        SettingsOperation::Confirm { expected, accept } => {
            let current = client.snapshot()?.link;
            anyhow::ensure!(
                current.is_some_and(|l| l.expires_at
                    == expected.expires_at
                    && l.request == Some((expected.name, expected.sas))),
                "device request changed"
            );
            client.confirm_link(accept)?;
        }
    }
    Ok(SettingsApplied {
        snapshot: client.snapshot()?,
        appearance,
        bridges,
        code,
    })
}

// The text is in the outbox already: a snapshot that fails after it must
// not show the send as failed, or the person sends it twice.
fn sent(
    chat: ChatId,
    text: Zeroizing<String>,
    snapshot: Result<Snapshot>,
) -> Event {
    match snapshot {
        Ok(snapshot) => Event::Sent(chat, text, snapshot),
        Err(error) => {
            log_lost_snapshot(&error);
            Event::SendStored(chat, text)
        }
    }
}

fn preview_sent(
    chat: ChatId,
    preview: String,
    snapshot: Result<Snapshot>,
) -> Event {
    match snapshot {
        Ok(snapshot) => Event::PreviewSent(chat, preview, snapshot),
        Err(error) => {
            log_lost_snapshot(&error);
            Event::PreviewStored(chat, preview)
        }
    }
}

fn log_lost_snapshot(error: &anyhow::Error) {
    let problem = action_failure_message(error);
    tracing::warn!(problem, "no snapshot after a stored send");
}

fn apply(client: &mut Client, command: Command) -> Result<Option<Event>> {
    let event = match command {
        Command::RememberGroupServer(id) => Event::GroupServerSaved(
            id,
            client
                .remember_group_server(id)
                .map_err(|_| "Could not remember the server"),
        ),
        Command::RemoveServer(id) => {
            client.remove_server(id)?;
            Event::ServerRemoved(id, client.snapshot()?)
        }

        Command::SetServerAlias(id, name) => {
            client.set_server_alias(id, name.as_deref())?;
            Event::Changed("Server alias saved", client.snapshot()?)
        }
        Command::CreatePersonalInvitation {
            view,
            request,
            server,
            new,
            with_access,
        } => {
            let snapshot = client.snapshot()?;
            let Some(gateway) =
                snapshot.gateways.iter().find(|g| g.key == server)
            else {
                return Ok(Some(Event::PersonalInvitationFailed(
                    view,
                    request,
                    "The selected server is no longer available",
                )));
            };
            let problem = if with_access {
                crate::servers::invitation_problem(gateway)
            } else {
                crate::servers::creation_problem(gateway)
            };
            if let Some(problem) = problem {
                return Ok(Some(Event::PersonalInvitationFailed(
                    view, request, problem,
                )));
            }
            let code = if with_access {
                client.create_invitation_on(gateway.id, &new)?
            } else {
                client.create_contact_on(gateway.id, &new)?
            };
            Event::PersonalInvitationReady(
                view,
                request,
                Zeroizing::new(code),
                client.snapshot()?,
            )
        }
        Command::CreateContactOn(gateway, new) => {
            let text =
                Zeroizing::new(client.create_contact_on(gateway, &new)?);
            Event::Invitation(text, client.snapshot()?)
        }
        Command::CreateInvitationOn(gateway, new) => {
            let text = Zeroizing::new(
                client.create_invitation_on(gateway, &new)?,
            );
            Event::Invitation(text, client.snapshot()?)
        }
        Command::CreateGroupAt(key, name) => {
            let id = client.create_group_at(key, &name)?;
            Event::Created(id, client.snapshot()?)
        }
        Command::CreateGroupOn(gateway, name) => {
            let chat = client.create_group_on(gateway, &name)?;
            Event::Created(chat, client.snapshot()?)
        }
        Command::CreateContact(new) => {
            let text = Zeroizing::new(client.create_contact(&new)?);
            Event::Invitation(text, client.snapshot()?)
        }
        Command::CreateInvitation(new) => {
            let text = Zeroizing::new(client.create_invitation(&new)?);
            Event::Invitation(text, client.snapshot()?)
        }
        Command::Import(text, note) => {
            let chat =
                client.join_with_note(text.as_str(), note.as_deref())?;
            Event::Imported(chat, client.snapshot()?)
        }
        Command::Send(chat, text) => {
            client.send(chat.clone(), text.as_str())?;
            // The text goes now, not at the next sync; a failure leaves
            // it in the outbox for the sync.
            let _ = client.push();
            sent(chat, text, client.snapshot())
        }
        Command::PreviewSend(chat, preview, text) => {
            client.send(chat.clone(), text.as_str())?;
            preview_sent(chat, preview, client.snapshot())
        }
        Command::Verify(chat, code) => {
            client.verify(chat, &code)?;
            Event::Verified(client.snapshot()?)
        }
        Command::Draft(chat, text) => {
            client.set_draft(chat, text.as_str())?;
            return Ok(None);
        }
        Command::LastChat(chat) => {
            client.set_last_chat(chat)?;
            // The person left the chat: its read marker goes now.
            send_reads(client);
            return Ok(None);
        }
        Command::LoadAppearance => {
            Event::Appearance(client.appearance_for_chats()?)
        }
        Command::SetAppearance(chat, field, color) => {
            Event::AppearanceSaved(
                client
                    .set_appearance(chat, field, color)
                    .map_err(|_| "Could not save colors"),
            )
        }
        Command::SetCodeWarning(on) => {
            client.set_code_warning(on)?;
            let text = if on { WARNING_ON } else { WARNING_OFF };
            Event::Changed(text, client.snapshot()?)
        }
        // An empty name resets the local name.
        Command::Rename(chat, name) if name.trim().is_empty() => {
            client.clear_label(chat)?;
            Event::Renamed(client.snapshot()?)
        }
        Command::Rename(chat, name) => {
            client.rename(chat, &name)?;
            Event::Renamed(client.snapshot()?)
        }
        Command::MarkRead(chat) => {
            client.mark_read(chat)?;
            Event::Read(client.snapshot()?)
        }
        Command::CreateGroup(name) => {
            let chat = client.create_group(&name)?;
            Event::Created(chat, client.snapshot()?)
        }
        Command::CreateInvite(chat, options) => {
            let text =
                Zeroizing::new(client.create_invite(chat, options)?);
            Event::Invitation(text, client.snapshot()?)
        }
        Command::Revoke(chat, number) => {
            client.revoke_invite(chat, number)?;
            Event::Changed("Invitation revoked", client.snapshot()?)
        }
        Command::Approve(chat, number) => {
            client.approve(chat, number)?;
            Event::Changed("Request approved", client.snapshot()?)
        }
        Command::Reject(chat, number) => {
            client.reject(chat, number)?;
            Event::Changed("Request rejected", client.snapshot()?)
        }
        Command::SetRole(chat, member, role) => {
            client.set_role(chat, &member, role)?;
            Event::Changed("Role change sent", client.snapshot()?)
        }
        Command::SetAdminRights(chat, rights) => {
            client.set_admin_rights(chat, rights)?;
            Event::Changed("Admin rights change sent", client.snapshot()?)
        }
        Command::Remove(chat, member) => {
            client.remove_member(chat, &member)?;
            Event::Changed("Removal sent", client.snapshot()?)
        }
        Command::SetName(chat, name) => {
            let links = client.set_own_name(chat, name.as_deref())?;
            Event::Named(links, client.snapshot()?)
        }
        Command::Alias(chat, member, alias) => {
            client.set_alias(chat, &member, alias.as_deref())?;
            Event::Changed(
                "Alias saved on this device",
                client.snapshot()?,
            )
        }
        Command::Title(chat, title) => {
            client.set_title(chat, &title)?;
            Event::Changed("Title change sent", client.snapshot()?)
        }
        Command::DeleteMessage(chat, message) => {
            client.delete_message(chat, &message)?;
            Event::Changed("Message deleted", client.snapshot()?)
        }
        Command::AskAccess(chat, member) => {
            client.ask_access(&chat, &member, None)?;
            Event::Changed("Ask sent", client.snapshot()?)
        }
        Command::OfferAccess(chat, member) => {
            client.offer_access(&chat, &member, None)?;
            Event::Changed("Offer sent", client.snapshot()?)
        }
        Command::AnswerAsk(chat, ask, accept) => {
            client.answer_ask(&chat, &ask, accept)?;
            let snapshot = client.snapshot().map_err(|error| {
                error
                    .context(im_core::client::AccessFailure::RefreshStatus)
            })?;
            Event::Changed(
                if accept {
                    "Answer sent: yes"
                } else {
                    "Answer sent: no"
                },
                snapshot,
            )
        }
        Command::CancelAsk(chat, ask) => {
            client.cancel_ask(&chat, &ask)?;
            Event::Changed("Ask cancelled", client.snapshot()?)
        }
        Command::Leave(chat) => {
            let direct = client.snapshot()?.chats.iter().any(|c| {
                c.id == chat && c.kind == im_core::group::GroupKind::Direct
            });
            if let Err(error) = client.leave(chat.clone()) {
                if error.downcast_ref::<ChatServerDown>().is_some() {
                    return Ok(Some(Event::ServerDown(chat)));
                }
                return Err(error);
            }
            let text =
                if direct { "Chat deleted" } else { "You left the group" };
            Event::ChatLeft(chat, text, client.snapshot()?)
        }
        Command::DeleteHere(chat) => {
            client.delete_here(chat.clone())?;
            Event::ChatLeft(
                chat,
                "Chat deleted on this device",
                client.snapshot()?,
            )
        }
        Command::VerifyMember(chat, member, code) => {
            client.verify_member(chat, &member, &code)?;
            Event::Verified(client.snapshot()?)
        }
        Command::Enroll(token) => {
            client.set_enrollment(token)?;
            Event::Changed("Enrollment secret updated", client.snapshot()?)
        }
        Command::Redeem { code } => {
            client.redeem(&code)?;
            Event::Changed(
                "Access to the server added",
                client.snapshot()?,
            )
        }
        Command::ResumeGateway { id } => {
            client.resume_gateway(id)?;
            Event::Changed("Server resumed", client.snapshot()?)
        }
        Command::LinkDevice(view, password) => {
            let text =
                Zeroizing::new(client.link_device(password.as_bytes())?);
            Event::LinkCode(view, text, client.snapshot()?)
        }
        Command::RemoveDevice(leaf, password) => {
            client.remove_device(&leaf, password.as_bytes())?;
            Event::Changed("Removed a device", client.snapshot()?)
        }
        Command::JoinDevice(code, name) => {
            let sas = client.join_device(&code, &name)?;
            Event::LinkSas(sas, client.snapshot()?)
        }
        Command::ConfirmLink(accept) => {
            let name = client
                .snapshot()?
                .link
                .and_then(|link| link.request)
                .map(|(name, _)| name)
                .unwrap_or_default();
            client.confirm_link(accept)?;
            Event::LinkDone(accept, name, client.snapshot()?)
        }
        Command::OpenSaved => {
            let chat = client.saved_chat()?;
            Event::Opened(chat, client.snapshot()?)
        }
        Command::AskHistory => {
            client.ask_history()?;
            Event::Changed("Older messages asked for", client.snapshot()?)
        }
        Command::RecoveryKey(key) => {
            client.set_recovery_key(&key)?;
            return Ok(None);
        }
        Command::RecoveryKeyWithLoss(key) => {
            client.set_recovery_key_with_loss(&key)?;
            return Ok(None);
        }
        Command::TakeRoots { key } => {
            let taken = client.take_roots(&key);
            Event::RootsTaken(taken.map_err(|error| {
                error.downcast_ref::<FileError>().map_or_else(
                    || action_failure_message(&error),
                    |problem| problem.description(),
                )
            }))
        }
        Command::CloseGuide => {
            client.close_guide()?;
            return Ok(None);
        }
        Command::BackupFolder(folder) => {
            client.set_backup_folder(&folder)?;
            return Ok(None);
        }
        Command::BackupLater => {
            client.backup_later()?;
            return Ok(None);
        }
        Command::BackupNow
        | Command::ShareBackup(_)
        | Command::BackupSent(_) => return Ok(None),
        Command::Quit => return Ok(Some(Event::Stopped)),
        // the run loop keeps the bridges; it needs the Tor of the worker
        Command::SetBridges(_) => return Ok(None),
        Command::NativeSettings { .. }
        | Command::Unlock { .. }
        | Command::Setup(_)
        | Command::Restore { .. }
        | Command::Lock
        | Command::NetworkActive(..) => {
            return Err(anyhow!("already open"));
        }
    };
    Ok(Some(event))
}

/// The reason of a failed device link, as a short text.
fn device_failure_message(error: &anyhow::Error) -> Option<&'static str> {
    Some(match error.downcast_ref::<DeviceProblem>()? {
        DeviceProblem::WrongPassword => "Wrong password",
        DeviceProblem::Limit => "You have 5 devices",
        DeviceProblem::NotEmpty => "Use a new profile for a new device",
        DeviceProblem::Used => "This code was used",
        DeviceProblem::Expired => "This code expired",
        DeviceProblem::OtherService => "This code is for another server",
        DeviceProblem::Newer => DeviceProblem::Newer.description(),
        DeviceProblem::Older => DeviceProblem::Older.description(),
        DeviceProblem::Busy => DeviceProblem::Busy.description(),
        DeviceProblem::NotLinked => DeviceProblem::NotLinked.description(),
        DeviceProblem::NotPrimary => {
            DeviceProblem::NotPrimary.description()
        }
        DeviceProblem::RemoveSelf => {
            DeviceProblem::RemoveSelf.description()
        }
        DeviceProblem::NoRoots => DeviceProblem::NoRoots.description(),
        DeviceProblem::NoCopy => DeviceProblem::NoCopy.description(),
    })
}

fn action_failure_message(error: &anyhow::Error) -> &'static str {
    if let Some(text) = device_failure_message(error) {
        return text;
    }
    if let Some(problem) = error.downcast_ref::<JoinProblem>() {
        return problem.description();
    }
    if let Some(problem) = error.downcast_ref::<RedeemProblem>() {
        return problem.description();
    }
    if let Some(problem) = error.downcast_ref::<GroupProblem>() {
        return problem.description();
    }
    if let Some(problem) = Problem::from_error(error) {
        return problem.description();
    }
    error
        .downcast_ref::<im_core::client::AccessFailure>()
        .map_or(ACTION_FAILED, |failure| failure.description())
}

/// The failure of a new invitation code. The server limits the open
/// codes of one group, so a quota there names them.
fn invite_failure_message(error: &anyhow::Error) -> &'static str {
    match Problem::from_error(error) {
        Some(Problem::Quota) => {
            "Too many open invitations in this group; revoke one"
        }
        _ => action_failure_message(error),
    }
}

/// The shortest time between two reads of the invitation balance.
const BALANCE_EVERY: Duration = Duration::from_secs(60 * 60);

/// Reads the balance of each registered gateway for the screens. A
/// gateway that cannot answer shows no balance.
// A read marker that does not go now goes at the next sync.
fn send_reads(client: &mut Client) {
    if let Err(error) = client.flush_reads() {
        tracing::debug!(%error, "read markers wait");
    }
}

fn refresh_balances(client: &mut Client) {
    let Ok(snapshot) = client.snapshot() else { return };
    for gateway in snapshot.gateways.iter().filter(|g| g.registered) {
        if let Err(error) = client.refresh_balance(gateway.id) {
            tracing::debug!(%error, "balance not read");
        }
    }
}

/// A registered gateway with no balance in memory: an action dropped
/// it (a spent invitation), so it is read again in the next sync, not
/// an hour later.
fn balance_dropped(gateways: &[im_core::client::GatewayView]) -> bool {
    gateways.iter().any(|gateway| {
        gateway.registered && gateway.invite_balance.is_none()
    })
}

/// The profile is online when the sync had no network error, or when
/// at least one gateway gave a reply in it: one server that is down
/// does not make each chat offline. A gateway that got no request in
/// the pass is no answer.
/// A failed pass (a refused push, a busy server) runs again a second
/// later; but when a server is down, the pass fails each time, and the
/// pause of that server decides.
fn retry_soon(failed: bool, plan: &WatchPlan) -> bool {
    failed && !plan.down
}

fn sync_online(result: &Result<()>, answered: bool) -> bool {
    result.is_ok()
        || result
            .as_ref()
            .is_err_and(|error| Problem::from_error(error).is_some())
        || answered
}

/// The screens learn the bridges of the profile after it is ready.
fn publish_bridges(client: &Client, events: &SyncSender<Event>) -> bool {
    let bridges = client.bridges().unwrap_or_default();
    events.send(Event::Bridges(bridges)).is_ok()
}

fn publish_ready(
    client: &mut Client,
    snapshot: Snapshot,
    events: &SyncSender<Event>,
) -> bool {
    // The first open screen needs the saved colors even if sync blocks.
    match client.appearance_for_chats() {
        Ok(appearance) => {
            if events.send(Event::Appearance(appearance)).is_err() {
                return false;
            }
        }
        Err(error) => tracing::warn!(%error, "appearance could not load"),
    }
    events.send(Event::Ready(snapshot)).is_ok()
}

/// The program that shows the events is gone.
#[derive(Debug)]
struct NobodyListens;

/// Opens the client of a profile that a restore made.
fn open_restored(
    vault: Vault,
    connector: Box<dyn Connector>,
    events: &SyncSender<Event>,
    tor: &Tor,
) -> Result<Option<Client>, NobodyListens> {
    let opened = match Client::open(vault, connector) {
        Ok(new) => show_opened(new, None, events, tor)?,
        Err(error) => {
            tracing::warn!(%error, "a restored profile did not open");
            None
        }
    };
    if opened.is_none() {
        let _ = events.send(Event::Failed(true, RESTORED_LOCKED));
    }
    Ok(opened)
}

/// Shows a client that opened, before any server answers. None when
/// its state could not be read.
fn show_opened(
    mut opened: Client,
    notice: Option<&'static str>,
    events: &SyncSender<Event>,
    tor: &Tor,
) -> Result<Option<Client>, NobodyListens> {
    keep_bridges(&mut opened, tor);
    let Ok(snapshot) = opened.snapshot() else {
        let failed = Event::Failed(true, "Profile could not open");
        let _ = events.send(failed);
        return Ok(None);
    };
    if !publish_ready(&mut opened, snapshot, events)
        || !publish_bridges(&opened, events)
    {
        return Err(NobodyListens);
    }
    if let Some(notice) = notice {
        let _ = events.send(Event::Problem(notice));
    }
    Ok(Some(opened))
}

/// A pass with no other cause: the heartbeat.
const HEARTBEAT: Duration = Duration::from_secs(300);
/// The wait of one `watch`.
const WATCH_WAIT: u32 = 60;
/// The least time between two passes that a command or a poll asks.
const POLL_EVERY: Duration = Duration::from_secs(1);

fn run(
    commands: Receiver<Command>,
    events: SyncSender<Event>,
    cancellation: Cancellation,
    tor: Arc<Tor>,
) {
    let mut client = None;
    let mut pending_vault = None;
    let mut last_sync = Instant::now();
    let mut send_waiting_for_sync = false;
    // The balance of the invitations is read at most once an hour.
    let mut last_balance: Option<Instant> = None;
    // A pass runs at once on a wake of a watcher, a second after a
    // command, each second while a server has no watch, and each
    // HEARTBEAT.
    let mut watchers = Watchers::new(WATCH_WAIT);
    let mut polling = true;
    let mut network_active = true;
    let mut reconnecting: Option<PendingReconnect> = None;
    // a server that does not answer: the next pass after a pause, so
    // that it does not make a pass each second on the other servers
    let mut down = Backoff::default();
    let mut down_retry: Option<Instant> = None;
    let mut failed = false;
    let mut asked = true;
    let mut backups = Backups::default();
    loop {
        // Finish local commands already in the channel before starting
        // network work for a batch of outgoing messages.
        let wait = if send_waiting_for_sync {
            Duration::ZERO
        } else {
            Duration::from_millis(100)
        };
        let received = commands.recv_timeout(wait);
        // a fallback of Tor to Snowflake goes into the open profile
        if let Some(client) = client.as_mut() {
            keep_bridges(client, &tor);
        }
        let idle = matches!(received, Err(RecvTimeoutError::Timeout));
        asked |= received.is_ok();
        let mut look = received.is_ok();
        match &received {
            Ok(
                Command::RecoveryKey(_)
                | Command::RecoveryKeyWithLoss(_)
                | Command::TakeRoots { .. }
                | Command::BackupFolder(_),
            ) => {
                backups.check_now();
            }
            Ok(Command::BackupNow) => backups.write_now(),
            Ok(Command::ShareBackup(directory)) => {
                backups.share(directory.clone());
            }
            Ok(Command::BackupSent(sent)) => {
                if let Some(client) = client.as_mut() {
                    backups.sent(client, *sent);
                }
            }
            _ => {}
        }
        let mut woken = false;
        let wakes: Vec<Wake> = watchers.wakes().try_iter().collect();
        for wake in wakes {
            woken = true;
            watchers.handle(wake);
        }
        match received {
            Ok(Command::Unlock { path, password, setup })
                if client.is_none() =>
            {
                let result =
                    unlock(path, password, setup, &cancellation, &tor);
                tracing::info!(opened = result.is_ok(), "unlock");
                match result {
                    Ok(Unlocked::Client(opened, notice)) => {
                        match show_opened(*opened, notice, &events, &tor) {
                            Ok(opened) => client = opened,
                            Err(_) => return,
                        }
                        last_sync = Instant::now() - HEARTBEAT;
                    }
                    Ok(Unlocked::NeedsSetup(vault)) => {
                        let old =
                            restored_views(&vault).unwrap_or_default();
                        pending_vault = Some(vault);
                        if events.send(Event::NeedsSetup).is_err() {
                            return;
                        }
                        if !old.is_empty()
                            && events.send(Event::Restored(old)).is_err()
                        {
                            return;
                        }
                    }
                    Err(error) => {
                        let failure = failure_of(&error);
                        let _ = events.send(Event::UnlockFailed(failure));
                    }
                }
            }
            Ok(Command::Setup(setup)) if client.is_none() => {
                if let Some(vault) = pending_vault.take() {
                    let initialized =
                        setup.begin(vault, &cancellation, &tor);
                    match initialized {
                        Ok((opened, notice)) => {
                            match show_opened(
                                opened, notice, &events, &tor,
                            ) {
                                Ok(opened) => client = opened,
                                Err(_) => return,
                            }
                            last_sync = Instant::now() - HEARTBEAT;
                        }
                        Err(error) => {
                            let failure = failure_of(&error);
                            let event =
                                if failure.setup_description().is_some() {
                                    Event::UnlockFailed(failure)
                                } else {
                                    Event::Failed(
                                        true,
                                        "Setup failed; unlock to retry",
                                    )
                                };
                            let _ = events.send(event);
                        }
                    }
                }
            }
            Ok(Command::Restore { file, key }) => {
                let result = match pending_vault.as_mut() {
                    Some(vault) => restore_file(vault, &file, &key),
                    None => Err("Restore works in a new profile only"),
                };
                let event = match result {
                    // the file made a profile: it needs no setup
                    Ok(done) if done.profile => None,
                    Ok(_) => pending_vault
                        .as_ref()
                        .and_then(|vault| restored_views(vault).ok())
                        .map(Event::Restored)
                        .or(Some(Event::RestoreFailed(NOT_SAVED))),
                    Err(problem) => Some(Event::RestoreFailed(problem)),
                };
                if let Some(event) = event {
                    if events.send(event).is_err() {
                        return;
                    }
                } else if let Some(vault) = pending_vault.take() {
                    let connector = connector(&cancellation, &tor);
                    match open_restored(vault, connector, &events, &tor) {
                        Ok(opened) => client = opened,
                        Err(_) => return,
                    }
                    last_sync = Instant::now() - HEARTBEAT;
                }
            }
            Ok(Command::DeleteHere(id)) if pending_vault.is_some() => {
                let left = pending_vault
                    .as_mut()
                    .map(|vault| delete_restored(vault, &id));
                let event = match left {
                    Some(Ok(chats)) => Event::RestoredDeleted(chats),
                    _ => Event::Failed(false, "The chat is still here"),
                };
                if events.send(event).is_err() {
                    return;
                }
            }
            Ok(Command::NetworkActive(active, generation)) => {
                network_active = active;
                if !active {
                    if let Some(client) = client.as_mut() {
                        client.pause_connections();
                    }
                    if let Some(pending) = reconnecting.take() {
                        let _ = events.send(Event::NativeSettings {
                            view: pending.view,
                            request: pending.request,
                            result: Err("Reconnect paused in background"),
                        });
                    }
                    watchers.stop();
                    let _ = events.send(Event::Connecting(false));
                } else {
                    if events
                        .send(Event::NetworkResumed(generation))
                        .is_err()
                    {
                        return;
                    }
                    last_sync = Instant::now() - HEARTBEAT;
                    asked = true;
                }
            }
            Ok(Command::NativeSettings { view, request, operation }) => {
                let reconnect = match &operation {
                    crate::native_settings::SettingsOperation::Reconnect(
                        key,
                    ) => Some(*key),
                    _ => None,
                };
                let result = apply_settings_with_tor(
                    client.as_mut(),
                    operation,
                    &tor,
                );
                if let (Some(key), Ok(applied)) = (reconnect, &result) {
                    if let Some(server) = applied
                        .snapshot
                        .gateways
                        .iter()
                        .find(|g| g.key == key)
                    {
                        watchers.lost(server.id);
                        watchers.heard(server.id);
                    }
                    down.reset();
                    down_retry = None;
                    asked = true;
                    last_sync = Instant::now() - HEARTBEAT;
                }
                if let (Some(key), true) = (reconnect, result.is_ok()) {
                    reconnecting = Some(PendingReconnect {
                        view,
                        request,
                        key,
                        deadline: Instant::now() + im_net::BOOTSTRAP_WAIT,
                    });
                } else if events
                    .send(Event::NativeSettings { view, request, result })
                    .is_err()
                {
                    return;
                }
            }
            Ok(Command::SetBridges(bridges)) => {
                let saved =
                    match (check_bridges(&bridges), client.as_mut()) {
                        (Err(problem), _) => Err(problem.description()),
                        (Ok(()), Some(client)) => client
                            .set_bridges(&bridges)
                            .map_err(|_| "The bridges could not be saved"),
                        (Ok(()), None) => Ok(()),
                    };
                // the screens restarted Tor for a valid choice already
                let applied = check_bridges(&bridges).is_ok()
                    && tor.applied_ahead(&bridges);
                match saved {
                    Ok(()) => {
                        if !applied {
                            tor.choose(bridges.clone());
                        }
                        if client.is_some() {
                            tor.take_unsaved();
                        }
                        asked = true;
                        if events.send(Event::Bridges(bridges)).is_err() {
                            return;
                        }
                    }
                    Err(problem) => {
                        if events
                            .send(Event::Failed(false, problem))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
            Ok(Command::Lock) => {
                reconnecting = None;
                backups.stop();
                tor.close();
                network_active = true;
                watchers.stop();
                polling = true;
                down.reset();
                down_retry = None;
                client = None;
                pending_vault = None;
                send_waiting_for_sync = false;
                cancellation.reset();
                if events.send(Event::Locked).is_err() {
                    return;
                }
            }
            Ok(Command::Quit) => {
                if let Some(client) = client.as_mut() {
                    send_reads(client);
                }
                tracing::info!("stop");
                backups.stop();
                tor.close();
                let _ = events.send(Event::Stopped);
                return;
            }
            Ok(command) => {
                if let Some(client) = client.as_mut() {
                    let background = matches!(
                        command,
                        Command::Draft(..)
                            | Command::MarkRead(_)
                            | Command::LastChat(_)
                    );
                    let personal = match &command {
                        Command::CreatePersonalInvitation {
                            view,
                            request,
                            ..
                        } => Some((*view, *request)),
                        _ => None,
                    };
                    let link = match &command {
                        Command::LinkDevice(view, _) => Some(*view),
                        _ => None,
                    };
                    let access = match &command {
                        Command::AnswerAsk(chat, ..) => Some(chat.clone()),
                        _ => None,
                    };
                    let invite =
                        matches!(command, Command::CreateInvite(..));
                    let send = match &command {
                        Command::Send(chat, text) => {
                            Some((chat.clone(), text.clone()))
                        }
                        _ => None,
                    };
                    let create = matches!(
                        command,
                        Command::CreateGroup(_)
                            | Command::CreateGroupOn(..)
                            | Command::CreateGroupAt(..)
                    );
                    let leaving = match &command {
                        Command::Leave(chat) => Some(chat.clone()),
                        _ => None,
                    };
                    let preview = match &command {
                        Command::PreviewSend(chat, id, _) => {
                            Some((chat.clone(), id.clone()))
                        }
                        _ => None,
                    };
                    match apply(client, command) {
                        Ok(Some(event)) => {
                            let phone_send = matches!(
                                event,
                                Event::PreviewSent(..)
                                    | Event::PreviewStored(..)
                            );
                            if events.send(event).is_err() {
                                return;
                            }
                            if phone_send {
                                send_waiting_for_sync = true;
                                if let Some((chat, _)) = &preview {
                                    let _ =
                                        client.retry_chat_connection(chat);
                                }
                            } else if !background
                                && client.snapshot().is_ok_and(|s| {
                                    balance_dropped(&s.gateways)
                                })
                            {
                                last_balance = None;
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            let problem = if invite {
                                invite_failure_message(&error)
                            } else {
                                action_failure_message(&error)
                            };
                            tracing::info!(problem, "action failed");
                            let event = if let Some((view, request)) =
                                personal
                            {
                                Event::PersonalInvitationFailed(
                                    view, request, problem,
                                )
                            } else if let Some((chat, text)) = send {
                                Event::SendFailed(chat, text, problem)
                            } else if background {
                                Event::Problem(problem)
                            } else if create {
                                Event::GroupCreationFailed(problem)
                            } else if let Some(chat) = leaving {
                                Event::LeaveFailed(chat, problem)
                            } else if let Some((chat, id)) = preview {
                                Event::PreviewSendFailed(chat, id)
                            } else if let Some(view) = link {
                                Event::LinkFailed(view, problem)
                            } else if let Some(chat) = access {
                                Event::AccessAnswerFailed(chat, problem)
                            } else {
                                Event::Failed(false, problem)
                            };
                            if events.send(event).is_err() {
                                return;
                            }
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let since = last_sync.elapsed();
        let connection_changed =
            client.as_mut().is_some_and(Client::connections_changed);
        if network_active
            && !cancellation.is_cancelled()
            && ((idle && send_waiting_for_sync)
                || connection_changed
                || woken
                || ((asked || polling) && since >= POLL_EVERY)
                || down_retry.is_some_and(|at| Instant::now() >= at)
                || since >= HEARTBEAT)
        {
            send_waiting_for_sync = false;
            asked = false;
            look = true;
            if let Some(client) = client.as_mut() {
                let _ = client.background_connections(true);
                let started = Instant::now();
                if events.send(Event::Connecting(true)).is_err() {
                    return;
                }
                let result = client.sync();
                if events.send(Event::Connecting(false)).is_err() {
                    return;
                }
                if cancellation.is_cancelled() {
                    let _ = client.background_connections(false);
                    continue;
                }
                failed = result.is_err();
                let online =
                    sync_online(&result, client.last_pass_answered());
                let snapshot = client.snapshot();
                let registered = snapshot.as_ref().is_ok_and(|s| {
                    s.gateways.iter().any(|gateway| gateway.registered)
                });
                let spent = started.elapsed().as_millis() as u64;
                let _ = events.try_send(Event::Synced(spent));
                tracing::debug!(spent_ms = spent, online, "sync");
                if let Err(error) = &result {
                    if let Some(problem) = Problem::from_error(error) {
                        if events
                            .send(Event::Problem(problem.description()))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
                let reconnect_result =
                    reconnecting.as_ref().and_then(|pending| {
                        match &snapshot {
                            Ok(snapshot) => {
                                pending.result(snapshot, Instant::now())
                            }
                            Err(_) => {
                                Some(Err("Could not read server status"))
                            }
                        }
                    });
                if let Ok(snapshot) = snapshot {
                    let lost = snapshot.removal_lost.is_some();
                    if events
                        .send(Event::Update(snapshot, online))
                        .is_err()
                    {
                        return;
                    }
                    // the app shows the lost removal once
                    if lost {
                        let _ = client.clear_removal_lost();
                    }
                }
                if let Some(result) = reconnect_result {
                    let pending = reconnecting.take().unwrap();
                    if events
                        .send(Event::NativeSettings {
                            view: pending.view,
                            request: pending.request,
                            result,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
                if online
                    && registered
                    && last_balance
                        .is_none_or(|at| at.elapsed() >= BALANCE_EVERY)
                {
                    last_balance = Some(Instant::now());
                    refresh_balances(client);
                    if let Ok(snapshot) = client.snapshot() {
                        if events
                            .send(Event::Update(snapshot, online))
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            }
            if let Some(client) = client.as_mut() {
                let plan = client.watch_plan().unwrap_or(WatchPlan {
                    polled: true,
                    ..WatchPlan::default()
                });
                polling = plan.polled;
                asked |= retry_soon(failed, &plan);
                down_retry = if plan.down {
                    Some(Instant::now() + down.fail())
                } else {
                    down.reset();
                    None
                };
                watchers.update(plan.targets, |gateway| {
                    client.watch_mailbox(gateway)
                });
                polling |= watchers.retrying();
                let _ = client.background_connections(false);
            }
            last_sync = Instant::now();
        }
        if let Some(client) = client.as_mut() {
            look |= backups.step(client);
            if let Some(ready) = backups.take_ready() {
                if events.send(Event::BackupFile(ready)).is_err() {
                    return;
                }
            }
            let news = if look { backups.news(client) } else { None };
            if let Some(view) = news {
                if events.send(Event::Backup(view)).is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use im_core::{client::Bridges, mailbox::TorNotReady};
    use im_core::{
        client::{single, Problem},
        mailbox::ServiceError,
    };
    use im_net::TorDirs;
    use im_server::QueueService;
    use im_wire::{Code, Fixed, Outcome, Request};
    use std::sync::{atomic::Ordering::SeqCst, Arc, Mutex};

    const PASSWORD: &[u8] = b"synthetic worker password";

    #[test]
    fn a_restore_before_the_setup_stays_after_a_lock() {
        let (root, alice, _bob, _) = pair();
        let key = im_core::backup::RecoveryKey::generate().unwrap();
        let words = key.words();
        let job = alice.archive_job(key.keys()).unwrap();
        let file = root.path().join("old.tnombackup");
        std::fs::write(&file, job.write(Vec::new()).unwrap()).unwrap();
        let (commands, events) = spawn().unwrap();
        let next = || events.recv_timeout(Duration::from_secs(15));
        let open = || Command::Unlock {
            path: root.path().join("new"),
            password: String::from_utf8(PASSWORD.to_vec()).unwrap().into(),
            setup: None,
        };
        commands.send(open()).unwrap();
        while !matches!(next().unwrap(), Event::NeedsSetup) {}
        let parse =
            || im_core::backup::RecoveryKey::parse(&words).unwrap();
        let away = root.path().join("no-such-file");
        commands
            .send(Command::Restore { file: away, key: parse() })
            .unwrap();
        assert!(matches!(
            next().unwrap(),
            Event::RestoreFailed("The backup file could not be read")
        ));
        commands.send(Command::Restore { file, key: parse() }).unwrap();
        let Event::Restored(chats) = next().unwrap() else {
            panic!("no chats")
        };
        assert!(chats.len() == 1 && chats[0].restored);
        commands.send(Command::Lock).unwrap();
        while !matches!(next().unwrap(), Event::Locked) {}
        commands.send(open()).unwrap();
        while !matches!(next().unwrap(), Event::NeedsSetup) {}
        assert!(
            matches!(next().unwrap(), Event::Restored(c) if c.len() == 1)
        );
        let id = chats[0].id.clone();
        commands.send(Command::DeleteHere(id)).unwrap();
        assert!(matches!(
            next().unwrap(),
            Event::RestoredDeleted(left) if left.is_empty()
        ));
        commands.send(Command::Quit).unwrap();
    }

    /// The public recovery key of the tests: 32 bytes of `byte`.
    fn words(byte: u8) -> im_core::backup::RecoveryKey {
        let (eight, last) = match byte {
            7 => (
                "alpha deal scrub asthma idea logic bright thought",
                "truly",
            ),
            8 => (
                "amount doctor acoustic avoid letter advice cage absurd",
                "again",
            ),
            9 => (
                "animal embark drastic bamboo mountain loyal category \
                 cancel",
                "cover",
            ),
            _ => panic!("no key of {byte}"),
        };
        let all = [eight; 3].join(" ");
        let (first, _) = all.rsplit_once(' ').unwrap();
        let all = format!("{first} {last}");
        im_core::backup::RecoveryKey::parse(&all).unwrap()
    }

    fn open(path: PathBuf) -> Command {
        let password = String::from_utf8(PASSWORD.to_vec()).unwrap();
        Command::Unlock { path, password: password.into(), setup: None }
    }

    /// The events until `wanted`, which is the last one.
    fn until(
        events: &Receiver<Event>,
        wanted: impl Fn(&Event) -> bool,
    ) -> Vec<Event> {
        let mut seen = Vec::new();
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let event = events.recv_timeout(left).unwrap();
            let last = wanted(&event);
            seen.push(event);
            if last {
                return seen;
            }
        }
    }

    fn opened(events: &Receiver<Event>) -> Snapshot {
        let seen = until(events, |e| matches!(e, Event::Ready(_)));
        let other = |e: &Event| {
            matches!(e, Event::NeedsSetup | Event::Restored(_))
        };
        assert!(!seen.iter().any(other), "no setup");
        let Some(Event::Ready(snapshot)) = seen.into_iter().last() else {
            panic!("not open")
        };
        snapshot
    }

    /// A file of Alice with the copy of her keys, for the words of 7.
    fn file_with_keys(root: &tempfile::TempDir, alice: &mut Client) {
        alice.set_recovery_key(&words(7)).unwrap();
        let keys = alice.backup_keys().unwrap().unwrap();
        let job = alice.archive_job(keys).unwrap();
        let bytes = job.write(Vec::new()).unwrap();
        std::fs::write(root.path().join("file"), bytes).unwrap();
    }

    #[test]
    fn a_restore_with_keys_opens_the_client() {
        let (root, mut alice, _bob, _) = pair();
        file_with_keys(&root, &mut alice);
        drop(alice);
        let new = || open(root.path().join("new"));
        let (commands, events) = spawn().unwrap();
        commands.send(new()).unwrap();
        until(&events, |e| matches!(e, Event::NeedsSetup));
        let file = root.path().join("file");
        let restore = Command::Restore { file, key: words(7) };
        commands.send(restore).unwrap();
        let seen = opened(&events);
        assert_eq!((seen.returning, seen.guide), (1, Some(true)));
        assert!(seen.chats.len() == 1 && seen.chats[0].restored);
        // the sync starts by itself, and its server is away
        until(&events, |e| matches!(e, Event::Connecting(true)));
        until(
            &events,
            |e| matches!(e, Event::Update(s, false) if s.returning == 1),
        );
        let close = || {
            commands.send(Command::Lock).unwrap();
            until(&events, |e| matches!(e, Event::Locked));
        };
        close();
        // the next start needs no words, and the guide is still open
        commands.send(new()).unwrap();
        let seen = opened(&events);
        assert_eq!((seen.returning, seen.guide), (1, Some(true)));
        commands.send(Command::CloseGuide).unwrap();
        close();
        commands.send(new()).unwrap();
        assert_eq!(opened(&events).guide, Some(false));
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn a_restore_with_a_server_and_no_chat_opens_the_client() {
        let served = Served::new();
        let right = served.service.lock().unwrap().add_voucher().unwrap();
        let voucher = im_wire::voucher::VoucherCode {
            endpoint: served.address.to_string(),
            pin: served.pin(),
            right,
        };
        let mut bob = served.bob();
        bob.redeem(&voucher.encode()).unwrap();
        let chat = bob.snapshot().unwrap().chats[0].id.clone();
        bob.delete_here(chat).unwrap();
        let root = tempfile::tempdir().unwrap();
        file_with_keys(&root, &mut bob);
        drop(bob);
        let (commands, events) = spawn().unwrap();
        commands.send(open(root.path().join("new"))).unwrap();
        until(&events, |e| matches!(e, Event::NeedsSetup));
        let file = root.path().join("file");
        let restore = Command::Restore { file, key: words(7) };
        commands.send(restore).unwrap();
        let seen = opened(&events);
        assert_eq!((seen.returning, seen.gateways.len()), (0, 1));
        commands.send(Command::Lock).unwrap();
        until(&events, |e| matches!(e, Event::Locked));
        commands.send(open(root.path().join("new"))).unwrap();
        assert_eq!(opened(&events).gateways.len(), 1);
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn a_restored_profile_that_does_not_open_says_it_is_there() {
        let root = tempfile::tempdir().unwrap();
        // no state: the open fails as with a damaged one
        let vault =
            Vault::create(&root.path().join("p"), PASSWORD).unwrap();
        let tor = Tor::new(no_tor());
        let to = connector(&Cancellation::default(), &tor);
        let (sender, events) = mpsc::sync_channel(8);
        let opened = open_restored(vault, to, &sender, &tor).unwrap();
        assert!(opened.is_none());
        let event = events.try_recv().unwrap();
        assert!(matches!(event, Event::Failed(true, RESTORED_LOCKED)));
        let mut state =
            crate::state::AppState::new(false, "/p".into(), false);
        state.apply(event);
        let shown = state.notice.unwrap().text;
        assert_eq!(
            shown,
            "The restore is done, but the profile did not open. Unlock \
             it to go on"
        );
    }

    #[test]
    fn a_stop_before_the_restored_client_opened_goes_on() {
        let (root, mut alice, _bob, _) = pair();
        file_with_keys(&root, &mut alice);
        drop(alice);
        let path = root.path().join("new");
        let mut vault = Vault::create(&path, PASSWORD).unwrap();
        let file = root.path().join("file");
        assert!(restore_file(&mut vault, &file, &words(7)).is_ok());
        drop(vault);
        let (commands, events) = spawn().unwrap();
        commands.send(open(path)).unwrap();
        let seen = opened(&events);
        assert_eq!((seen.returning, seen.guide), (1, Some(true)));
        until(&events, |e| matches!(e, Event::Connecting(true)));
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn a_restore_of_part_1_goes_to_the_setup() {
        let root = tempfile::tempdir().unwrap();
        let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = samples.join("../../samples/archive-1.tnombackup");
        let (commands, events) = spawn().unwrap();
        commands.send(open(root.path().join("new"))).unwrap();
        until(&events, |e| matches!(e, Event::NeedsSetup));
        let restore = Command::Restore { file, key: words(7) };
        commands.send(restore).unwrap();
        let seen = until(&events, |e| matches!(e, Event::Restored(_)));
        assert!(!seen.iter().any(|e| matches!(e, Event::Ready(_))));
        // the setup of a server still works on this profile
        commands.send(Command::Lock).unwrap();
        commands.send(open(root.path().join("new"))).unwrap();
        until(&events, |e| matches!(e, Event::NeedsSetup));
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn the_worker_takes_the_old_words() {
        let (root, mut alice, bob, _) = pair();
        alice.set_recovery_key(&words(7)).unwrap();
        drop((alice, bob));
        let (commands, events) = spawn().unwrap();
        for (name, byte, wanted) in [
            ("a", 7, Ok(Roots { chats: 1, kept: 0 })),
            ("a", 8, Err("These words are of another backup")),
            ("b", 7, Err(DeviceProblem::NoCopy.description())),
        ] {
            commands.send(open(root.path().join(name))).unwrap();
            opened(&events);
            let key = words(byte);
            commands.send(Command::TakeRoots { key }).unwrap();
            let seen =
                until(&events, |e| matches!(e, Event::RootsTaken(_)));
            let last = seen.into_iter().last();
            let Some(Event::RootsTaken(answer)) = last else {
                panic!("no answer")
            };
            assert_eq!(answer, wanted, "{name}");
            commands.send(Command::RecoveryKeyWithLoss(words(9))).unwrap();
            commands.send(Command::Lock).unwrap();
            until(&events, |e| matches!(e, Event::Locked));
            let vault =
                Vault::open(&root.path().join(name), PASSWORD).unwrap();
            let tor = Tor::new(no_tor());
            let away = connector(&Cancellation::default(), &tor);
            let new = Client::open(vault, away).unwrap();
            let keys = new.backup_keys().unwrap().unwrap();
            assert!(keys.id == words(9).keys().id);
        }
    }

    #[test]
    fn a_new_key_and_a_folder_give_an_archive() {
        let (root, alice, _bob, _) = pair();
        drop(alice);
        let folder = tempfile::tempdir().unwrap();
        let (commands, events) = spawn().unwrap();
        let next = |wanted: &dyn Fn(&BackupView) -> bool| loop {
            let event = events.recv_timeout(Duration::from_secs(15));
            if let Event::Backup(view) = event.unwrap() {
                if wanted(&view) {
                    break view;
                }
            }
        };
        commands
            .send(Command::Unlock {
                path: root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        next(&|view| view.offer && !view.key);
        let key = im_core::backup::RecoveryKey::generate().unwrap();
        commands.send(Command::RecoveryKey(key)).unwrap();
        next(&|view| view.key && !view.offer);
        let path = folder.path().to_owned();
        commands.send(Command::BackupFolder(path)).unwrap();
        next(&|view| view.last.is_some() && !view.due);
        let files = || std::fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(files(), 1);
        commands.send(Command::BackupNow).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while files() < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(files(), 2);
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn lock_releases_the_vault_and_keeps_the_last_draft() {
        let (root, alice, _bob, _) = pair();
        let id = alice.snapshot().unwrap().chats[0].id.clone();
        drop(alice);
        let (commands, events) = spawn().unwrap();
        let open = || Command::Unlock {
            path: root.path().join("a"),
            password: String::from_utf8(PASSWORD.to_vec()).unwrap().into(),
            setup: None,
        };
        commands.send(open()).unwrap();
        let deadline = Duration::from_secs(15);
        assert!(matches!(
            events.recv_timeout(deadline).unwrap(),
            Event::Appearance(_)
        ));
        assert!(matches!(
            events.recv_timeout(deadline).unwrap(),
            Event::Ready(_)
        ));
        commands
            .send(Command::Draft(
                id.clone(),
                "mobile draft שלום".to_owned().into(),
            ))
            .unwrap();
        commands.send(Command::Lock).unwrap();
        loop {
            if matches!(
                events.recv_timeout(deadline).unwrap(),
                Event::Locked
            ) {
                break;
            }
        }
        // The acknowledgement follows dropping the profile lock.
        let vault = Vault::open(&root.path().join("a"), PASSWORD).unwrap();
        drop(vault);
        commands.send(open()).unwrap();
        assert!(matches!(
            events.recv_timeout(deadline).unwrap(),
            Event::Appearance(_)
        ));
        let Event::Ready(snapshot) =
            events.recv_timeout(deadline).unwrap()
        else {
            panic!("worker did not reopen the profile")
        };
        let chat = snapshot.chats.iter().find(|c| c.id == id).unwrap();
        assert_eq!(chat.draft, "mobile draft שלום");
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn phone_preview_is_saved_before_network_work() {
        struct Offline(Arc<Mutex<usize>>);
        impl Mailbox for Offline {
            fn request(&mut self, _: Operation) -> Result<Reply> {
                *self.0.lock().unwrap() += 1;
                Err(ServiceError(Code::Unavailable).into())
            }
        }

        let (root, alice, _bob, _) = pair();
        let chat = alice.snapshot().unwrap().chats[0].id.clone();
        drop(alice);
        let calls = Arc::new(Mutex::new(0));
        let mut alice = Client::open(
            Vault::open(&root.path().join("a"), PASSWORD).unwrap(),
            single(Box::new(Offline(calls.clone()))),
        )
        .unwrap();
        *calls.lock().unwrap() = 0;
        for (id, text) in [("first", "one"), ("second", "two")] {
            let event = apply(
                &mut alice,
                Command::PreviewSend(
                    chat.clone(),
                    id.into(),
                    text.to_owned().into(),
                ),
            )
            .unwrap();
            assert!(matches!(
                event,
                Some(Event::PreviewSent(_, preview, _)) if preview == id
            ));
        }
        assert_eq!(*calls.lock().unwrap(), 0);
        drop(alice);
        let alice = Client::open(
            Vault::open(&root.path().join("a"), PASSWORD).unwrap(),
            single(Box::new(Offline(calls))),
        )
        .unwrap();
        let snapshot = alice.snapshot().unwrap();
        let saved = snapshot.chats.iter().find(|c| c.id == chat).unwrap();
        let texts: Vec<_> = saved
            .messages
            .iter()
            .map(|message| message.text.as_str())
            .collect();
        assert_eq!(texts, ["one", "two"]);
    }

    // An in-process tnomd (tokio, TLS) on the service of a pair, so a
    // worker reaches it through the network as a client does.
    struct Served {
        root: tempfile::TempDir,
        chat: ChatId,
        service: Arc<Mutex<QueueService>>,
        config: Arc<rustls::ServerConfig>,
        address: std::net::SocketAddr,
        pin: im_wire::Hash,
        counters: Arc<im_server::net::NetCounters>,
        stop: Option<tokio::sync::oneshot::Sender<()>>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl Served {
        fn new() -> Self {
            Self::at(None)
        }

        /// A server whose profiles know it by `ONION`; it listens on a
        /// local address that only the Tor of the tests knows.
        fn onion() -> Self {
            Self::at(Some(ONION))
        }

        fn at(endpoint: Option<&str>) -> Self {
            use sha2::{Digest, Sha256};
            let made = rcgen::generate_simple_self_signed(vec![
                "localhost".into(),
            ])
            .unwrap();
            let certificate = made.cert.der().to_vec();
            let key = made.signing_key.serialize_der();
            let pin = Fixed(Sha256::digest(&certificate).into());
            let config =
                im_net::server_config(certificate.clone(), key.clone())
                    .unwrap();
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            drop(listener);
            let endpoint = endpoint
                .map_or_else(|| address.to_string(), str::to_owned);
            let (root, alice, bob, chat, service) =
                pair_with(&endpoint, pin.clone());
            service
                .lock()
                .unwrap()
                .set_identity(certificate, key.into())
                .unwrap();
            drop((alice, bob));
            let mut served = Self {
                root,
                chat,
                service,
                config,
                address,
                pin,
                counters: Arc::default(),
                stop: None,
                thread: None,
            };
            served.start();
            served
        }

        fn start(&mut self) {
            let (stop, stopped) = tokio::sync::oneshot::channel();
            let (service, config, address, counters) = (
                self.service.clone(),
                self.config.clone(),
                self.address,
                self.counters.clone(),
            );
            let (ready, bound) = mpsc::channel();
            self.thread = Some(thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async move {
                    let socket = tokio::net::TcpSocket::new_v4().unwrap();
                    socket.set_reuseaddr(true).unwrap();
                    socket.bind(address).unwrap();
                    let listener = socket.listen(64).unwrap();
                    ready.send(()).unwrap();
                    let _ = im_server::net::serve(
                        listener,
                        config,
                        service,
                        im_server::net::NetSettings::default(),
                        counters,
                        async {
                            let _ = stopped.await;
                        },
                    )
                    .await;
                });
                // the runtime drops here: each connection closes
            }));
            bound.recv().unwrap();
            self.stop = Some(stop);
        }

        fn halt(&mut self) {
            if let Some(stop) = self.stop.take() {
                let _ = stop.send(());
            }
            if let Some(thread) = self.thread.take() {
                thread.join().unwrap();
            }
        }

        fn pin(&self) -> im_wire::Hash {
            self.pin.clone()
        }

        fn requests(&self) -> u64 {
            self.counters
                .requests
                .load(std::sync::atomic::Ordering::Relaxed)
        }

        // A worker of alice, unlocked, after its first update.
        fn alice(&self) -> (SyncSender<Command>, Receiver<Event>) {
            self.alice_started(no_tor(), false)
        }

        fn alice_with(
            &self,
            factory: TorFactory,
        ) -> (SyncSender<Command>, Receiver<Event>) {
            self.alice_started(factory, true)
        }

        fn alice_started(
            &self,
            factory: TorFactory,
            connected: bool,
        ) -> (SyncSender<Command>, Receiver<Event>) {
            let (commands, events) =
                spawn_with(Cancellation::default(), factory).unwrap();
            commands
                .send(Command::Unlock {
                    path: self.root.path().join("a"),
                    password: String::from_utf8(PASSWORD.to_vec())
                        .unwrap()
                        .into(),
                    setup: None,
                })
                .unwrap();
            let until = Instant::now() + Duration::from_secs(4);
            loop {
                if let Event::Update(snapshot, _) = events
                    .recv_timeout(
                        until.saturating_duration_since(Instant::now()),
                    )
                    .unwrap()
                {
                    if !connected
                        || snapshot
                            .gateways
                            .iter()
                            .all(|g| g.confirmed && g.problem.is_none())
                    {
                        break;
                    }
                }
            }
            (commands, events)
        }

        // Bob through the network and the Tor of the tests.
        fn bob_via_tor(&self) -> Client {
            let made = Arc::new(Made::default());
            let tor = Tor::new(made.factory(self.address, true));
            let path = self.root.path().join("b");
            tor.open(im_net::tor_dirs(&path), Bridges::Off);
            let vault = Vault::open(&path, PASSWORD).unwrap();
            Client::open(vault, connector(&Cancellation::default(), &tor))
                .unwrap()
        }

        // Bob through the network, as another client.
        fn bob(&self) -> Client {
            let vault = Vault::open(&self.root.path().join("b"), PASSWORD)
                .unwrap();
            Client::open(
                vault,
                connector(&Cancellation::default(), &Tor::new(no_tor())),
            )
            .unwrap()
        }
    }

    impl Drop for Served {
        fn drop(&mut self) {
            self.halt();
        }
    }

    // Waits for an update in which alice has an unread text.
    fn wait_unread(
        events: &Receiver<Event>,
        within: Duration,
    ) -> Option<Duration> {
        let started = Instant::now();
        while started.elapsed() < within {
            let left = within.saturating_sub(started.elapsed());
            if let Ok(Event::Update(snapshot, _)) =
                events.recv_timeout(left)
            {
                let unread =
                    snapshot.chats.iter().any(|view| view.unread > 0);
                if unread {
                    return Some(started.elapsed());
                }
            }
        }
        None
    }

    // A server of before `watch`: its hello names no `watch-v1`.
    struct OldServer(Direct);

    impl Mailbox for OldServer {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            match self.0.request(operation)? {
                Reply::Hello { min, max, mut features } => {
                    features.retain(|name| name != "watch-v1");
                    Ok(Reply::Hello { min, max, features })
                }
                reply => Ok(reply),
            }
        }
    }

    #[test]
    fn an_old_server_is_polled() {
        let (root, alice, bob, _, service) =
            pair_with("127.0.0.1:1", Fixed([9; 32]));
        drop((alice, bob));
        let open = |mailbox: Box<dyn Mailbox>| {
            let vault =
                Vault::open(&root.path().join("a"), PASSWORD).unwrap();
            Client::open(vault, single(mailbox)).unwrap()
        };
        let mut new = open(Box::new(Direct(service.clone())));
        let plan = new.watch_plan().unwrap();
        assert_eq!(plan.targets.len(), 1);
        assert!(!plan.polled && !plan.down);
        drop(new);
        let mut old = open(Box::new(OldServer(Direct(service))));
        let plan = old.watch_plan().unwrap();
        assert!(plan.targets.is_empty());
        assert!(plan.polled && !plan.down);
    }

    // A server that does not answer.
    struct Down;

    impl Mailbox for Down {
        fn request(&mut self, _: Operation) -> Result<Reply> {
            Err(anyhow!("connection refused"))
        }
    }

    #[test]
    fn a_down_server_is_down_not_polled() {
        let (root, alice, bob, _, _) =
            pair_with("127.0.0.1:1", Fixed([9; 32]));
        drop((alice, bob));
        let vault = Vault::open(&root.path().join("a"), PASSWORD).unwrap();
        let mut client =
            Client::open(vault, single(Box::new(Down))).unwrap();
        let plan = client.watch_plan().unwrap();
        assert!(plan.targets.is_empty());
        assert!(plan.down && !plan.polled);
    }

    #[test]
    fn an_open_contact_code_is_watched() {
        let (_root, mut alice, _bob, _, _) =
            pair_with("127.0.0.1:1", Fixed([9; 32]));
        let before = alice.watch_plan().unwrap().targets[0].logs.len();
        alice
            .create_contact(&NewDirect {
                name: "Carol".into(),
                note: None,
            })
            .unwrap();
        let plan = alice.watch_plan().unwrap();
        assert_eq!(plan.targets[0].logs.len(), before + 1);
        assert!(!plan.polled);
    }

    #[test]
    fn lock_after_a_network_pause_restores_sync_on_password_unlock() {
        let served = Served::new();
        let (commands, events) = served.alice();
        commands.send(Command::NetworkActive(false, 0)).unwrap();
        commands.send(Command::Lock).unwrap();
        let limit = Duration::from_secs(4);
        while !matches!(events.recv_timeout(limit).unwrap(), Event::Locked)
        {
        }
        commands
            .send(Command::Unlock {
                path: served.root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let deadline = Instant::now() + limit;
        while !matches!(
            events
                .recv_timeout(
                    deadline.saturating_duration_since(Instant::now())
                )
                .unwrap(),
            Event::Update(..)
        ) {}
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn paused_worker_keeps_the_vault_and_fetches_after_resume() {
        let served = Served::new();
        let (commands, events) = served.alice();
        commands.send(Command::NetworkActive(false, 0)).unwrap();
        commands.send(Command::SetCodeWarning(false)).unwrap();
        let limit = Duration::from_secs(4);
        while !matches!(
            events.recv_timeout(limit).unwrap(),
            Event::Changed(..)
        ) {}
        assert!(Vault::open(&served.root.path().join("a"), PASSWORD)
            .err()
            .unwrap()
            .downcast_ref::<ProfileBusy>()
            .is_some());
        let mut bob = served.bob();
        let text = "background pause keeps this unread שלום";
        bob.send(served.chat.clone(), text).unwrap();
        bob.push().unwrap();
        let deadline = Instant::now() + Duration::from_millis(1200);
        loop {
            match events.recv_timeout(
                deadline.saturating_duration_since(Instant::now()),
            ) {
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Event::Synced(_) | Event::Update(..)) => {
                    panic!("paused worker ran a sync pass")
                }
                Ok(_) => {}
                Err(error) => panic!("worker stopped: {error}"),
            }
        }
        commands.send(Command::NetworkActive(true, 0)).unwrap();
        let deadline = Instant::now() + limit;
        loop {
            if let Event::Update(snapshot, _) = events
                .recv_timeout(
                    deadline.saturating_duration_since(Instant::now()),
                )
                .unwrap()
            {
                if snapshot.chats.iter().any(|chat| {
                    chat.unread > 0
                        && chat.messages.iter().any(|message| {
                            !message.outgoing
                                && message.text.as_bytes()
                                    == text.as_bytes()
                        })
                }) {
                    break;
                }
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn connection_attempt_events_cover_failure_and_recovery() {
        let mut served = Served::new();
        let (commands, events) = served.alice();
        commands.send(Command::NetworkActive(false, 0)).unwrap();
        commands.send(Command::SetCodeWarning(false)).unwrap();
        let limit = Duration::from_secs(10);
        while !matches!(
            events.recv_timeout(limit).unwrap(),
            Event::Changed(..)
        ) {}
        // The service cannot answer until the test releases its guard.
        let guard = served.service.lock().unwrap();
        commands.send(Command::NetworkActive(true, 0)).unwrap();
        assert!(matches!(
            events.recv_timeout(limit).unwrap(),
            Event::NetworkResumed(0)
        ));
        assert!(matches!(
            events.recv_timeout(limit).unwrap(),
            Event::Connecting(true)
        ));
        // A pass can end while the connection is still being made. No
        // pass says that the service answered.
        let answered = |snapshot: &Snapshot| {
            snapshot
                .gateways
                .iter()
                .all(|g| g.confirmed && g.problem.is_none())
        };
        let mut attempting = true;
        let mut follow = |event: Event| match event {
            Event::Connecting(now) => {
                assert_ne!(attempting, now);
                attempting = now;
                false
            }
            Event::Update(snapshot, online) => {
                assert!(!attempting);
                online && answered(&snapshot)
            }
            _ => false,
        };
        assert!(!events.try_iter().any(&mut follow));
        drop(guard);
        while !follow(events.recv_timeout(limit).unwrap()) {}
        commands.send(Command::NetworkActive(false, 0)).unwrap();
        commands.send(Command::SetCodeWarning(true)).unwrap();
        while !matches!(
            events.recv_timeout(limit).unwrap(),
            Event::Changed(..)
        ) {}
        served.halt();
        commands.send(Command::NetworkActive(true, 0)).unwrap();
        let mut attempting = false;
        loop {
            match events.recv_timeout(limit).unwrap() {
                Event::Connecting(true) => attempting = true,
                Event::Connecting(false) => {
                    assert!(attempting);
                    attempting = false;
                }
                Event::Update(_, false) => {
                    assert!(!attempting);
                    break;
                }
                _ => {}
            }
        }
        served.start();
        let mut retried = false;
        loop {
            match events.recv_timeout(limit).unwrap() {
                Event::Connecting(true) => retried = true,
                Event::Update(_, true) => {
                    assert!(retried);
                    break;
                }
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn an_idle_client_sends_no_fetch() {
        let served = Served::new();
        let (commands, _events) = served.alice();
        thread::sleep(Duration::from_millis(1500));
        let before = served.requests();
        // longer than the 10 s deadline of other requests: a watch waits
        thread::sleep(Duration::from_secs(12));
        let spent = served.requests() - before;
        commands.send(Command::Quit).unwrap();
        // a pass each second would run 12 passes of two fetches or more
        assert!(spent <= 1, "an idle client ran {spent} requests");
    }

    /// A well formed onion endpoint of the tests.
    const ONION: &str =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaam2dqd.onion:443";

    /// A Tor of the tests: each onion host is the local server.
    struct FakeTor {
        target: std::net::SocketAddr,
        ready: std::sync::atomic::AtomicBool,
        dials: Mutex<Vec<String>>,
        streams: Mutex<Vec<std::net::TcpStream>>,
        stopped: std::sync::atomic::AtomicBool,
        /// A dial waits until a stop or its deadline, as Arti that lost
        /// its circuits after a sleep of the computer.
        stuck: bool,
    }

    impl im_net::OnionDialer for FakeTor {
        fn dial(
            &self,
            host: &str,
            _port: u16,
            _deadline: Instant,
            _isolation: &str,
        ) -> Result<std::net::TcpStream> {
            while self.stuck
                && !self.stopped.load(SeqCst)
                && Instant::now() < _deadline
            {
                thread::sleep(Duration::from_millis(10));
            }
            if !self.ready.load(SeqCst)
                || self.stuck
                || self.stopped.load(SeqCst)
            {
                return Err(anyhow::Error::new(TorNotReady));
            }
            self.dials.lock().unwrap().push(host.to_owned());
            let stream = std::net::TcpStream::connect(self.target)?;
            self.streams.lock().unwrap().push(stream.try_clone()?);
            Ok(stream)
        }

        fn status(&self) -> im_net::TorStatus {
            if self.ready.load(SeqCst) {
                im_net::TorStatus::Ready
            } else {
                im_net::TorStatus::Connecting(10)
            }
        }

        fn stop(&self) {
            self.stopped.store(true, SeqCst);
            for stream in self.streams.lock().unwrap().drain(..) {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// The Tors that a worker made, with the bridges of each.
    #[derive(Default)]
    struct Made {
        tors: Mutex<Vec<(TorDirs, Bridges, Arc<FakeTor>)>>,
    }

    impl Made {
        fn factory(
            self: &Arc<Self>,
            target: std::net::SocketAddr,
            ready: bool,
        ) -> TorFactory {
            self.factory_stuck(target, ready, false)
        }

        /// The first Tor is stuck; each Tor after it works.
        fn factory_stuck(
            self: &Arc<Self>,
            target: std::net::SocketAddr,
            ready: bool,
            stuck_first: bool,
        ) -> TorFactory {
            let made = self.clone();
            Arc::new(move |dirs, bridges| {
                let tor = Arc::new(FakeTor {
                    target,
                    ready: std::sync::atomic::AtomicBool::new(ready),
                    dials: Mutex::default(),
                    streams: Mutex::default(),
                    stopped: Default::default(),
                    stuck: stuck_first && made.count() == 0,
                });
                made.tors.lock().unwrap().push((
                    dirs,
                    bridges,
                    tor.clone(),
                ));
                Ok(tor as Arc<dyn im_net::OnionDialer>)
            })
        }

        fn count(&self) -> usize {
            self.tors.lock().unwrap().len()
        }

        fn bridges(&self, index: usize) -> Bridges {
            self.tors.lock().unwrap()[index].1.clone()
        }

        fn tor(&self, index: usize) -> Arc<FakeTor> {
            self.tors.lock().unwrap()[index].2.clone()
        }
    }

    #[test]
    fn native_server_reconnect_completes_after_confirmed_pass() {
        use crate::native_settings::SettingsOperation;
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        let key = im_core::client::ServerKey(served.pin().0);
        let tors = made.count();
        commands
            .send(Command::NativeSettings {
                view: crate::view::ViewId(41),
                request: 42,
                operation: SettingsOperation::Reconnect(key),
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut started = false;
        loop {
            let event = events
                .recv_timeout(
                    deadline.saturating_duration_since(Instant::now()),
                )
                .expect("Reconnect did not schedule a sync pass");
            match event {
                Event::NativeSettings { view, request, result } => {
                    assert_eq!((view.0, request), (41, 42));
                    let shot = result.unwrap().snapshot;
                    assert_eq!(shot.gateways[0].key, key);
                    assert!(
                        started,
                        "completed before connection attempt"
                    );
                    assert!(shot.gateways[0].confirmed);
                    break;
                }
                Event::Connecting(true) => started = true,
                _ => {}
            }
        }
        assert_eq!(made.count(), tors);
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn native_reconnect_waits_through_tor_not_ready() {
        use crate::native_settings::SettingsOperation;
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        made.tor(0).ready.store(false, SeqCst);
        let key = im_core::client::ServerKey(served.pin().0);
        commands
            .send(Command::NativeSettings {
                view: crate::view::ViewId(41),
                request: 42,
                operation: SettingsOperation::Reconnect(key),
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut waited = false;
        loop {
            let event = events
                .recv_timeout(
                    deadline.saturating_duration_since(Instant::now()),
                )
                .expect("reconnect did not recover");
            match event {
                Event::Update(shot, _)
                    if shot.gateways.iter().any(|g| {
                        g.problem == Some(Problem::WaitingForTor)
                    }) =>
                {
                    waited = true;
                    made.tor(0).ready.store(true, SeqCst);
                }
                Event::NativeSettings { request: 42, result, .. } => {
                    assert!(waited, "completed before Tor was ready");
                    assert!(
                        result.unwrap().snapshot.gateways[0].confirmed
                    );
                    break;
                }
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn native_reconnect_reports_failure_after_tor_wait_budget() {
        let (_root, alice, _bob, _) = pair();
        let mut snapshot = alice.snapshot().unwrap();
        let key = snapshot.gateways[0].key;
        snapshot.gateways[0].confirmed = false;
        snapshot.gateways[0].problem = Some(Problem::WaitingForTor);
        let now = Instant::now();
        let pending = PendingReconnect {
            view: crate::view::ViewId(41),
            request: 42,
            key,
            deadline: now + im_net::BOOTSTRAP_WAIT,
        };
        assert!(pending.result(&snapshot, now).is_none());
        assert!(pending
            .result(&snapshot, pending.deadline)
            .unwrap()
            .is_err());
    }

    #[test]
    fn native_reconnect_pause_finishes_the_pending_request() {
        use crate::native_settings::SettingsOperation;
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        made.tor(0).ready.store(false, SeqCst);
        let key = im_core::client::ServerKey(served.pin().0);
        commands
            .send(Command::NativeSettings {
                view: crate::view::ViewId(41),
                request: 42,
                operation: SettingsOperation::Reconnect(key),
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match events
                .recv_timeout(
                    deadline.saturating_duration_since(Instant::now()),
                )
                .unwrap()
            {
                Event::Update(shot, _)
                    if shot.gateways.iter().any(|g| {
                        g.problem == Some(Problem::WaitingForTor)
                    }) =>
                {
                    commands
                        .send(Command::NetworkActive(false, 0))
                        .unwrap();
                }
                Event::NativeSettings { request: 42, result, .. } => {
                    assert_eq!(
                        result.err(),
                        Some("Reconnect paused in background")
                    );
                    break;
                }
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn native_bridge_failure_consumes_its_ahead_ticket() {
        use crate::native_settings::SettingsOperation;
        let tor = Tor::new(no_tor());
        tor.expect(Bridges::Snowflake);
        tor.expect(Bridges::Off);
        assert!(apply_settings_with_tor(
            None,
            SettingsOperation::Bridges(Bridges::Snowflake),
            &tor
        )
        .is_err());
        assert!(tor.applied_ahead(&Bridges::Off));
    }

    fn no_tor() -> TorFactory {
        Arc::new(|_, _| panic!("this profile must start no Tor"))
    }

    #[test]
    fn opening_a_profile_does_not_wait_for_the_poll_timer() {
        let served = Served::new();
        let signal = Cancellation::default();
        let (commands, events) =
            spawn_with(signal.clone(), no_tor()).unwrap();
        commands
            .send(Command::Unlock {
                path: served.root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let until = Instant::now() + Duration::from_secs(4);
        let mut ready = None;
        let mut delay = None;
        while Instant::now() < until {
            match events.recv_timeout(Duration::from_millis(100)) {
                Ok(Event::Ready(_)) => ready = Some(Instant::now()),
                Ok(Event::Connecting(true)) => {
                    delay = ready.map(|at| at.elapsed());
                    break;
                }
                _ => {}
            }
        }
        signal.cancel();
        let _ = commands.try_send(Command::Quit);
        drop(events);
        assert!(
            delay.is_some_and(|d| d < Duration::from_millis(500)),
            "first pass waited for the timer: {delay:?}"
        );
    }

    #[test]
    fn direct_connects_while_primary_tor_dial_is_stuck() {
        let onion = Served::onion();
        let direct = Served::new();
        let mut bob = direct.bob();
        let code = bob
            .create_contact(&NewDirect {
                name: "Direct peer".into(),
                note: None,
            })
            .unwrap();
        let ready = Arc::new(Made::default());
        let tor = Tor::new(ready.factory(onion.address, true));
        let path = onion.root.path().join("a");
        tor.open(im_net::tor_dirs(&path), Bridges::Off);
        let mut alice = Client::open(
            Vault::open(&path, PASSWORD).unwrap(),
            connector(&Cancellation::default(), &tor),
        )
        .unwrap();
        alice.join(&code).unwrap();
        drop((alice, bob));
        tor.close();

        let made = Arc::new(Made::default());
        let signal = Cancellation::default();
        let (commands, events) = spawn_with(
            signal.clone(),
            made.factory_stuck(onion.address, true, true),
        )
        .unwrap();
        commands
            .send(Command::Unlock {
                path,
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let limit = Instant::now() + Duration::from_secs(3);
        let mut connected = false;
        let mut state =
            crate::state::AppState::new(false, PathBuf::new(), false);
        let started = Instant::now();
        while Instant::now() < limit {
            if let Ok(Event::Update(snapshot, online)) =
                events.recv_timeout(Duration::from_millis(100))
            {
                connected = snapshot.gateways.iter().any(|g| {
                    g.key.0 == direct.pin.0
                        && g.confirmed
                        && g.problem.is_none()
                });
                if connected {
                    assert!(snapshot.gateways.iter().any(|g| {
                        g.key.0 == onion.pin.0
                            && !g.confirmed
                            && g.problem == Some(Problem::WaitingForTor)
                    }));
                    state.apply(Event::Update(snapshot, online));
                    let lines = crate::sync_status::server_lines(&state);
                    assert!(lines.iter().any(|(_, s)| s == "Connected"));
                    assert!(lines
                        .iter()
                        .any(|(_, s)| { s == "Waiting for Tor…" }));
                    eprintln!(
                        "direct confirmed after {:?}",
                        started.elapsed()
                    );
                    break;
                }
            }
        }
        signal.cancel();
        let _ = commands.try_send(Command::Quit);
        if made.count() > 0 {
            made.tor(0).stop();
        }
        drop(events);
        assert!(connected, "direct waited for the primary Tor dial");
    }

    fn gateway_problem(events: &Receiver<Event>) -> Option<Problem> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if let Ok(Event::Update(snapshot, _)) =
                events.recv_timeout(Duration::from_secs(1))
            {
                if let Some(problem) = snapshot.gateways[0].problem {
                    return Some(problem);
                }
            }
        }
        None
    }

    #[test]
    fn an_onion_server_is_reached_through_the_dialer() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        thread::sleep(Duration::from_millis(1500));
        let mut bob = served.bob_via_tor();
        bob.send(served.chat.clone(), "via tor").unwrap();
        bob.push().unwrap();
        let shown = wait_unread(&events, Duration::from_secs(5));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the text did not come through Tor");
        assert_eq!(made.count(), 1);
        let dials = made.tor(0).dials.lock().unwrap().clone();
        assert!(!dials.is_empty());
        assert!(dials.iter().all(|host| ONION.starts_with(host.as_str())));
        assert_eq!(
            made.tors.lock().unwrap()[0].0,
            im_net::tor_dirs(&served.root.path().join("a"))
        );
    }

    #[test]
    fn an_onion_server_with_tor_not_ready_waits_for_tor() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) = spawn_with(
            Cancellation::default(),
            made.factory(served.address, false),
        )
        .unwrap();
        commands
            .send(Command::Unlock {
                path: served.root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let problem = gateway_problem(&events);
        commands.send(Command::Quit).unwrap();
        assert_eq!(problem, Some(Problem::WaitingForTor));
        assert_eq!(problem.unwrap().description(), "Waiting for Tor");
        assert_eq!(served.requests(), 0, "a request went past Tor");
    }

    #[test]
    fn bridges_set_before_unlock_reach_the_first_connection() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) = spawn_with(
            Cancellation::default(),
            made.factory(served.address, true),
        )
        .unwrap();
        let path = served.root.path().join("new");
        commands.send(Command::SetBridges(Bridges::Snowflake)).unwrap();
        commands
            .send(Command::Unlock {
                path: path.clone(),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: Some(Start::Server(SetupInput {
                    connection: ConnectionInfo {
                        endpoint: ONION.into(),
                        pin: served.pin(),
                    },
                    enrollment: Fixed([7; 32]),
                })),
            })
            .unwrap();
        let started = Instant::now();
        let mut ready = false;
        while !ready && started.elapsed() < Duration::from_secs(10) {
            ready = matches!(
                events.recv_timeout(Duration::from_secs(1)),
                Ok(Event::Ready(_))
            );
        }
        commands.send(Command::Lock).unwrap();
        while !matches!(
            events.recv_timeout(Duration::from_secs(4)).unwrap(),
            Event::Locked
        ) {}
        commands.send(Command::Quit).unwrap();
        assert!(ready, "the profile did not open through Tor");
        assert_eq!(made.bridges(0), Bridges::Snowflake);
        assert!(!made.tor(0).dials.lock().unwrap().is_empty());
        let vault = Vault::open(&path, PASSWORD).unwrap();
        assert_eq!(
            im_core::client::vault_bridges(&vault).unwrap(),
            Bridges::Snowflake
        );
    }

    #[test]
    fn new_bridges_restart_tor_and_the_watch_comes_back() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        commands.send(Command::SetBridges(Bridges::Snowflake)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(4);
        while !made.tor(0).stopped.load(SeqCst)
            && Instant::now() < deadline
        {
            let _ = events.recv_timeout(Duration::from_millis(100));
        }
        assert!(made.tor(0).stopped.load(SeqCst), "the old Tor runs");
        let mut bob = served.bob_via_tor();
        bob.send(served.chat.clone(), "after the change").unwrap();
        bob.push().unwrap();
        let shown = wait_unread(&events, Duration::from_secs(10));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the watch did not come back");
        assert_eq!(made.count(), 2);
        assert_eq!(made.bridges(1), Bridges::Snowflake);
        assert!(!made.tor(1).dials.lock().unwrap().is_empty());
    }

    #[test]
    fn foreground_resume_restarts_stuck_tor_without_a_bridge_button() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let cancellation = Cancellation::default();
        let (commands, events, choice) = spawn_tor(
            cancellation.clone(),
            made.factory_stuck(served.address, true, true),
        )
        .unwrap();
        let path = served.root.path().join("a");
        commands
            .send(Command::Unlock {
                path: path.clone(),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let mut session = crate::session::Session::test_with_worker(
            path,
            commands,
            events,
            choice,
            cancellation,
        );
        let started = Instant::now();
        while made.count() == 0
            && started.elapsed() < Duration::from_secs(4)
        {
            session.tick();
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(made.count(), 1, "initial onion pass did not begin");
        session.tick();
        session.set_network_active(false);
        session.set_network_active(true);
        let mut bob = served.bob_via_tor();
        bob.send(
            served.chat.clone(),
            "after automatic foreground recovery",
        )
        .unwrap();
        bob.push().unwrap();
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut recovered = false;
        while Instant::now() < deadline {
            session.tick();
            recovered = session.state.snapshot.chats.iter().any(|chat| {
                chat.messages.iter().any(|message| {
                    message.text == "after automatic foreground recovery"
                })
            });
            recovered &= session.state.online == Some(true)
                && !session.state.connection_pending;
            if recovered {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if recovered {
            session.set_network_active(true);
            let until = Instant::now() + Duration::from_millis(1400);
            while Instant::now() < until {
                session.tick();
                thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(
                made.count(),
                2,
                "a repeated active notification restarted healthy Tor"
            );
        }
        made.tor(0).stop();
        drop(session);
        assert!(recovered, "foreground resume left the worker waiting for the stale Tor dial");
        assert_eq!(made.count(), 2, "resume must restart once");
        assert_eq!(
            made.bridges(1),
            Bridges::Off,
            "resume changed the user's bridge mode"
        );
    }

    #[test]
    fn a_network_pause_stops_tor_until_the_resume() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let cancellation = Cancellation::default();
        let (commands, events, choice) = spawn_tor(
            cancellation.clone(),
            made.factory(served.address, true),
        )
        .unwrap();
        let path = served.root.path().join("a");
        commands
            .send(Command::Unlock {
                path: path.clone(),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let mut session = crate::session::Session::test_with_worker(
            path,
            commands,
            events,
            choice,
            cancellation,
        );
        let run =
            |session: &mut crate::session::Session,
             most: u64,
             done: &dyn Fn(&crate::session::Session) -> bool| {
                let until = Instant::now() + Duration::from_millis(most);
                while Instant::now() < until && !done(session) {
                    session.tick();
                    thread::sleep(Duration::from_millis(20));
                }
                done(session)
            };
        assert!(run(&mut session, 6000, &|s| s.state.online == Some(true)));
        assert_eq!(made.count(), 1);
        session.set_network_active(false);
        let stopped = made.tor(0);
        assert!(
            run(&mut session, 3000, &|_| stopped.stopped.load(SeqCst)),
            "Tor runs in the background"
        );
        // nothing makes a new Tor while the network is paused
        run(&mut session, 2500, &|_| false);
        assert_eq!(made.count(), 1, "a pause started a new Tor");
        session.set_network_active(true);
        assert!(run(&mut session, 6000, &|_| made.count() == 2));
        // a lock right after a pause must not leave Tor paused
        session.set_network_active(false);
        session.lock();
        assert!(run(&mut session, 6000, &|s| !s.is_locking()));
        session.perform(crate::action::Action::Unlock {
            password: String::from_utf8(PASSWORD.to_vec()).unwrap().into(),
            setup: None,
        });
        assert!(
            run(&mut session, 8000, &|_| made.count() == 3),
            "Tor stayed paused after the unlock"
        );
    }

    #[test]
    fn a_tor_choice_restarts_a_stuck_tor_during_a_pass() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events, choice) = spawn_tor(
            Cancellation::default(),
            made.factory_stuck(served.address, true, true),
        )
        .unwrap();
        commands
            .send(Command::Unlock {
                path: served.root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        // the first pass waits in a dial of the stuck Tor
        let started = Instant::now();
        while made.count() == 0
            && started.elapsed() < Duration::from_secs(4)
        {
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(300));
        // as the session: the choice at once, then the command
        choice.choose(Bridges::Snowflake);
        commands.send(Command::SetBridges(Bridges::Snowflake)).unwrap();
        let mut bob = served.bob_via_tor();
        bob.send(served.chat.clone(), "after the restart").unwrap();
        bob.push().unwrap();
        let shown = wait_unread(&events, Duration::from_secs(10));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the pass waited for the stuck Tor");
        assert!(made.tor(0).stopped.load(SeqCst), "the stuck Tor runs");
        assert_eq!(made.count(), 2, "the worker restarted Tor again");
        assert_eq!(made.bridges(1), Bridges::Snowflake);
    }

    #[test]
    fn a_profile_with_no_onion_server_starts_no_tor() {
        let served = Served::new();
        let made = Arc::new(Made::default());
        let (commands, _events) =
            served.alice_with(made.factory(served.address, true));
        thread::sleep(Duration::from_millis(1500));
        commands.send(Command::Quit).unwrap();
        assert_eq!(made.count(), 0);
    }

    #[test]
    fn a_text_wakes_the_peer_at_once() {
        let served = Served::new();
        let (commands, events) = served.alice();
        thread::sleep(Duration::from_millis(1500));
        let mut bob = served.bob();
        bob.send(served.chat.clone(), "hello").unwrap();
        bob.push().unwrap();
        let shown = wait_unread(&events, Duration::from_secs(3));
        commands.send(Command::Quit).unwrap();
        let shown = shown.expect("the text did not reach alice");
        assert!(shown < Duration::from_secs(1), "it took {shown:?}");
    }

    #[test]
    fn a_dropped_watch_reconnects_and_gets_the_record() {
        let mut served = Served::new();
        let (commands, events) = served.alice();
        thread::sleep(Duration::from_millis(1500));
        served.halt();
        let mut bob = Client::open(
            Vault::open(&served.root.path().join("b"), PASSWORD).unwrap(),
            single(Box::new(Direct(served.service.clone()))),
        )
        .unwrap();
        bob.send(served.chat.clone(), "while down").unwrap();
        bob.push().unwrap();
        drop(bob);
        thread::sleep(Duration::from_millis(500));
        served.start();
        let shown = wait_unread(&events, Duration::from_secs(10));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the record did not arrive");
    }

    #[test]
    fn a_server_back_after_eight_seconds_delivers_within_seven() {
        // a client that knows the server: its watcher is lost, and
        // the passes poll each second until a new watcher works
        let mut served = Served::new();
        let (commands, events) = served.alice();
        thread::sleep(Duration::from_millis(1500));
        served.halt();
        let mut bob = Client::open(
            Vault::open(&served.root.path().join("b"), PASSWORD).unwrap(),
            single(Box::new(Direct(served.service.clone()))),
        )
        .unwrap();
        bob.send(served.chat.clone(), "while down").unwrap();
        bob.push().unwrap();
        drop(bob);
        thread::sleep(Duration::from_secs(8));
        served.start();
        let shown = wait_unread(&events, Duration::from_secs(7));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the record did not arrive in 7 s");
    }

    #[test]
    fn a_worker_that_starts_with_the_server_down_reaches_it_within_seven()
    {
        // a client that starts while its server is down does not know
        // the server yet: its passes wait 1, 2, 4 s and so on
        let mut served = Served::new();
        served.halt();
        let mut bob = Client::open(
            Vault::open(&served.root.path().join("b"), PASSWORD).unwrap(),
            single(Box::new(Direct(served.service.clone()))),
        )
        .unwrap();
        bob.send(served.chat.clone(), "while down").unwrap();
        bob.push().unwrap();
        drop(bob);
        let (commands, events) = served.alice();
        thread::sleep(Duration::from_secs(20));
        served.start();
        let shown = wait_unread(&events, Duration::from_secs(7));
        commands.send(Command::Quit).unwrap();
        assert!(shown.is_some(), "the record did not arrive in 7 s");
    }

    #[test]
    fn phone_send_starts_sync_without_waiting_for_the_poll_interval() {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap().to_string();
        let (root, alice, _bob, _) = pair_at(&endpoint);
        let chat = alice.snapshot().unwrap().chats[0].id.clone();
        drop(alice);
        let (dials, dialed) = mpsc::channel();
        let peer = thread::spawn(move || {
            for connection in listener.incoming() {
                let connection = connection.unwrap();
                if dials.send(Instant::now()).is_err() {
                    break;
                }
                drop(connection);
            }
        });

        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path: root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        while !matches!(
            events.recv_timeout(Duration::from_secs(4)).unwrap(),
            Event::Update(..)
        ) {}
        // the dial runs on a thread of its own, so the update can come
        // before the listener sees it
        dialed.recv_timeout(Duration::from_secs(4)).unwrap();
        dialed.try_iter().for_each(drop);
        let started = Instant::now();
        commands
            .send(Command::PreviewSend(
                chat,
                "preview".into(),
                "test".to_owned().into(),
            ))
            .unwrap();
        let delay =
            dialed.recv_timeout(Duration::from_secs(2)).unwrap() - started;
        commands.send(Command::Quit).unwrap();
        drop(dialed);
        // Wake the listener so its thread can exit.
        let _ = std::net::TcpStream::connect(endpoint);
        peer.join().unwrap();
        eprintln!("Send to next connection: {} ms", delay.as_millis());
        assert!(
            delay < Duration::from_millis(700),
            "Send waited for the timer: {delay:?}"
        );
    }

    #[test]
    fn locking_closes_the_vault_during_a_stalled_tls_handshake() {
        use crate::{action::Action, session::Session, state::Phase};
        use std::{io::Read, net::TcpListener};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = listener.local_addr().unwrap().to_string();
        let (root, alice, _bob, _) = pair_at(&endpoint);
        drop(alice);

        let (started, waiting) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let peer = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.read_exact(&mut [0]).unwrap();
            started.send(()).unwrap();
            let _ = blocked.recv_timeout(Duration::from_secs(8));
        });

        let path = root.path().join("a");
        let mut session = Session::new(path.clone(), false).unwrap();
        session.perform(Action::Unlock {
            password: String::from_utf8(PASSWORD.to_vec()).unwrap().into(),
            setup: None,
        });
        let limit = Instant::now() + Duration::from_secs(8);
        while !matches!(session.state.phase, Phase::Open) {
            assert!(Instant::now() < limit, "profile did not open");
            session.tick();
            thread::sleep(Duration::from_millis(10));
        }
        waiting.recv_timeout(Duration::from_secs(4)).unwrap();

        session.lock();
        let limit = Instant::now() + Duration::from_secs(2);
        while session.is_locking() && Instant::now() < limit {
            session.tick();
            thread::sleep(Duration::from_millis(10));
        }
        let locked = !session.is_locking();
        let reopened = Vault::open(&path, PASSWORD);
        let _ = release.send(());
        peer.join().unwrap();

        assert!(locked, "lock waited for the stalled TLS handshake");
        reopened.unwrap();
    }

    struct Direct(Arc<Mutex<QueueService>>);

    impl Mailbox for Direct {
        fn request(&mut self, operation: Operation) -> Result<Reply> {
            let response = self.0.lock().unwrap().handle(Request {
                version: im_wire::PROTOCOL_VERSION,
                request_id: 1,
                operation,
            });
            match response.outcome {
                Outcome::Ok(reply) => Ok(reply),
                Outcome::Error(code) => Err(ServiceError(code).into()),
            }
        }
    }

    pub(crate) fn pair() -> (tempfile::TempDir, Client, Client, ChatId) {
        pair_at("127.0.0.1:1")
    }

    fn pair_at(
        endpoint: &str,
    ) -> (tempfile::TempDir, Client, Client, ChatId) {
        let (root, alice, bob, chat, _) =
            pair_with(endpoint, Fixed([9; 32]));
        (root, alice, bob, chat)
    }

    type Pair = (
        tempfile::TempDir,
        Client,
        Client,
        ChatId,
        Arc<Mutex<QueueService>>,
    );

    fn pair_with(endpoint: &str, pin: im_wire::Hash) -> Pair {
        let root = tempfile::tempdir().unwrap();
        let enrollment: Token = Fixed([7; 32]);
        let vault =
            Vault::create(&root.path().join("s"), PASSWORD).unwrap();
        let service = Arc::new(Mutex::new(
            QueueService::new(vault, Some(enrollment.clone())).unwrap(),
        ));
        let client = |name: &str| {
            Client::initialize(
                Vault::create(&root.path().join(name), PASSWORD).unwrap(),
                single(Box::new(Direct(service.clone()))),
                ConnectionInfo {
                    endpoint: endpoint.into(),
                    pin: pin.clone(),
                },
                enrollment.clone(),
            )
            .unwrap()
        };
        let mut alice = client("a");
        let mut bob = client("b");
        let code = alice
            .create_contact(&NewDirect { name: "Bob".into(), note: None })
            .unwrap();
        let chat = bob.join(&code).unwrap();
        for _ in 0..6 {
            alice.sync().unwrap();
            bob.sync().unwrap();
        }
        (root, alice, bob, chat, service)
    }

    #[test]
    fn appearance_reopens_and_chat_defaults_inherit_the_app() {
        use AppearanceField::{Background, Circle};

        let (root, alice, mut bob, chat) = pair();
        let green = Some(0x0f766e);
        let violet = Some(0x6d28d9);
        let blue = Some(0x1d4ed8);
        bob.set_appearance(None, Background, green).unwrap();
        bob.set_appearance(None, Circle, violet).unwrap();
        bob.set_appearance(Some(chat.clone()), Background, blue).unwrap();
        assert_eq!(alice.appearance().unwrap(), Appearance::default());
        drop(bob);

        let connection = ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: Fixed([9; 32]),
        };
        let vault = Vault::open(&root.path().join("b"), PASSWORD).unwrap();
        let mut bob = Client::open(
            vault,
            single(Box::new(LazyMailbox::new(
                connection,
                Cancellation::default(),
                Tor::new(no_tor()),
            ))),
        )
        .unwrap();
        let appearance = bob.appearance().unwrap();
        assert_eq!(appearance.effective(Some(&chat), Background), blue);
        assert_eq!(appearance.effective(Some(&chat), Circle), violet);
        let reset = bob
            .set_appearance(Some(chat.clone()), Background, None)
            .unwrap();
        assert_eq!(reset.effective(Some(&chat), Background), green);
        assert_eq!(reset.chosen(Some(&chat)).get(Background), None);
    }

    #[test]
    fn a_final_append_refusal_keeps_a_failed_message_in_the_profile() {
        use im_core::client::Delivery;

        struct RefuseAppend;
        impl Mailbox for RefuseAppend {
            fn request(&mut self, operation: Operation) -> Result<Reply> {
                let refusal = match operation {
                    Operation::Append { .. } => Code::Invalid,
                    _ => Code::Unavailable,
                };
                Err(ServiceError(refusal).into())
            }
        }

        let (root, mut alice, _bob, _) = pair();
        let id = alice.snapshot().unwrap().chats[0].id.clone();
        let message = alice.send(id, "a refused message").unwrap();
        drop(alice);
        let reopen = || {
            Client::open(
                Vault::open(&root.path().join("a"), PASSWORD).unwrap(),
                single(Box::new(RefuseAppend)),
            )
            .unwrap()
        };
        let mut alice = reopen();
        let _ = alice.sync();
        drop(alice);
        let alice = reopen();
        let snapshot = alice.snapshot().unwrap();
        let saved = snapshot.chats[0]
            .messages
            .iter()
            .find(|entry| entry.id == message)
            .unwrap();
        assert_eq!(saved.text, "a refused message");
        assert_eq!(saved.delivery, Delivery::Failed);
    }

    #[test]
    fn unlock_delivers_appearance_before_the_first_chat_screen() {
        use AppearanceField::{Background, Circle};

        // The worker will reopen this profile with its real network
        // connector. The fixture endpoint has no listening server.
        let (root, _alice, mut bob, chat) = pair();
        let app_bg = Some(0x0f766e);
        let chat_bg = Some(0x1d4ed8);
        let circle = Some(0x6d28d9);
        bob.set_appearance(None, Background, app_bg).unwrap();
        bob.set_appearance(Some(chat.clone()), Background, chat_bg)
            .unwrap();
        bob.set_appearance(Some(chat.clone()), Circle, circle).unwrap();
        drop(bob);

        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path: root.path().join("b"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let deadline = Duration::from_secs(15);
        let Event::Appearance(appearance) =
            events.recv_timeout(deadline).unwrap()
        else {
            panic!(
                "colors must reach the app before the profile is ready"
            );
        };
        assert_eq!(appearance.chosen(None).background, app_bg);
        assert_eq!(appearance.chosen(Some(&chat)).background, chat_bg);
        assert_eq!(appearance.chosen(Some(&chat)).circle, circle);
        assert!(appearance.chat_circle(&chat).is_some());
        assert!(matches!(
            events.recv_timeout(deadline).unwrap(),
            Event::Ready(_)
        ));
        commands.send(Command::Quit).unwrap();
    }

    /// A connection that fails each request after `good` of them.
    struct Flaky {
        good: usize,
        calls: Arc<Mutex<usize>>,
        batches: Arc<Mutex<usize>>,
    }

    impl Mailbox for Flaky {
        fn request_many(
            &mut self,
            operations: Vec<Operation>,
        ) -> Vec<Result<Reply>> {
            *self.batches.lock().unwrap() += 1;
            operations.into_iter().map(|op| self.request(op)).collect()
        }

        fn request(&mut self, _operation: Operation) -> Result<Reply> {
            *self.calls.lock().unwrap() += 1;
            if self.good == 0 {
                return Err(anyhow!("connection reset"));
            }
            self.good -= 1;
            Ok(Reply::Done)
        }
    }

    fn lazy(goods: Vec<usize>) -> (LazyMailbox, Arc<Mutex<usize>>) {
        let (mailbox, calls, _) = lazy_batches(goods);
        (mailbox, calls)
    }

    fn lazy_batches(
        goods: Vec<usize>,
    ) -> (LazyMailbox, Arc<Mutex<usize>>, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        let batches = Arc::new(Mutex::new(0));
        let connects = calls.clone();
        let counted = batches.clone();
        let mut goods = goods.into_iter();
        let connection = ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: Fixed([9; 32]),
        };
        let mailbox = LazyMailbox::with_connector(
            connection,
            Box::new(move |_, _| {
                let good =
                    goods.next().ok_or_else(|| anyhow!("refused"))?;
                Ok(Box::new(Flaky {
                    good,
                    calls: connects.clone(),
                    batches: counted.clone(),
                }) as Box<dyn Mailbox>)
            }),
        );
        (mailbox, calls, batches)
    }

    #[test]
    fn a_failed_snapshot_after_a_send_is_not_a_failed_send() {
        let text = || Zeroizing::new("hello".to_owned());
        let event = sent("a".into(), text(), Err(anyhow!("no snapshot")));
        assert!(matches!(event, Event::SendStored(chat, kept)
            if chat == "a" && kept.as_str() == "hello"));
        let event = preview_sent(
            "a".into(),
            "id".into(),
            Err(anyhow!("no snapshot")),
        );
        assert!(matches!(event, Event::PreviewStored(chat, id)
            if chat == "a" && id == "id"));
    }

    #[test]
    fn a_sent_text_goes_to_the_server_before_the_next_sync() {
        let (_root, mut alice, mut bob, chat) = pair();
        let event = apply(
            &mut bob,
            Command::Send(chat, Zeroizing::new("now".to_owned())),
        );
        assert!(matches!(event, Ok(Some(Event::Sent(..)))));
        // Bob runs no sync; the text is on the server already.
        alice.sync().unwrap();
        let texts: Vec<String> = alice.snapshot().unwrap().chats[0]
            .messages
            .iter()
            .filter(|m| !m.outgoing && m.event.is_none())
            .map(|m| m.text.clone())
            .collect();
        assert_eq!(texts, ["now"]);
    }

    #[test]
    fn a_batch_goes_to_the_connection_as_one_batch() {
        let (mut mailbox, calls, batches) = lazy_batches(vec![5]);
        let replies =
            mailbox.request_many(vec![check(), check(), check()]);
        assert!(replies.iter().all(Result::is_ok));
        assert_eq!(*batches.lock().unwrap(), 1);
        assert_eq!(*calls.lock().unwrap(), 3);
    }

    #[test]
    fn a_batch_on_a_closed_idle_connection_is_sent_again_once() {
        // The first connection was closed by the server at once.
        let (mut mailbox, _, batches) = lazy_batches(vec![1, 5]);
        assert!(mailbox.request(check()).is_ok());
        let replies = mailbox.request_many(vec![check(), check()]);
        assert!(replies.iter().all(Result::is_ok));
        assert_eq!(*batches.lock().unwrap(), 2);
    }

    fn check() -> Operation {
        Operation::CheckEnrollment { enrollment: Fixed([1; 32]) }
    }

    #[test]
    fn a_closed_idle_connection_is_opened_again_once() {
        // The first connection answers once, then the server closed it.
        let (mut mailbox, calls) = lazy(vec![1, 5]);
        assert!(mailbox.request(check()).is_ok());
        assert!(mailbox.request(check()).is_ok());
        assert_eq!(*calls.lock().unwrap(), 3);
    }

    #[test]
    fn a_new_connection_that_fails_is_not_tried_again() {
        let (mut mailbox, calls) = lazy(vec![0, 5]);
        assert!(mailbox.request(check()).is_err());
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(mailbox.request(check()).is_ok());
    }

    #[test]
    fn a_closed_access_request_does_not_blame_the_connection() {
        let (_root, mut alice, _bob, _) = pair();
        let chat = alice.snapshot().unwrap().chats[0].id.clone();
        let error = apply(
            &mut alice,
            Command::AnswerAsk(chat, Fixed([99; 32]), true),
        )
        .err()
        .expect("a missing request must fail");
        assert_eq!(
            action_failure_message(&error),
            "This access request is no longer open; ask for a new request"
        );
    }

    #[test]
    fn access_context_keeps_known_problems_and_hides_private_errors() {
        use im_core::client::{AccessFailure, AccessProblem};
        for problem in [
            AccessProblem::NoBudget,
            AccessProblem::NoRegistration,
            AccessProblem::Refused,
        ] {
            let error = anyhow::Error::from(problem)
                .context(AccessFailure::CreateAccess);
            assert_eq!(
                action_failure_message(&error),
                problem.description()
            );
        }
        let error = anyhow!("private endpoint and credentials")
            .context(AccessFailure::CreateAccess);
        assert_eq!(
            action_failure_message(&error),
            "Access is pending; the app will retry automatically"
        );
        let error =
            anyhow::Error::from(ServiceError(im_wire::Code::Quota))
                .context(AccessFailure::CreateAccess);
        assert_eq!(
            action_failure_message(&error),
            "Service quota reached"
        );
    }

    #[test]
    fn a_used_code_shows_its_reason() {
        let error = anyhow::Error::from(JoinProblem::Used);
        assert_eq!(
            action_failure_message(&error),
            "This invitation was already used"
        );
    }

    #[test]
    fn an_access_failure_returns_its_originating_chat() {
        let (root, alice, _bob, _) = pair();
        let chat = alice.snapshot().unwrap().chats[0].id.clone();
        drop(alice);
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path: root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let timeout = Duration::from_secs(15);
        while !matches!(
            events.recv_timeout(timeout).unwrap(),
            Event::Ready(_)
        ) {}
        commands
            .send(Command::AnswerAsk(chat.clone(), Fixed([99; 32]), true))
            .unwrap();
        loop {
            match events.recv_timeout(timeout).unwrap() {
                Event::AccessAnswerFailed(origin, _) => {
                    assert_eq!(origin, chat);
                    break;
                }
                Event::Failed(_, text) => panic!("unscoped: {text}"),
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn personal_invitation_uses_the_selected_pinned_server() {
        let one = Served::new();
        let two = Served::new();
        two.service.lock().unwrap().set_access_settings(
            im_server::access::AccessSettings {
                invite_delay: 0,
                ..Default::default()
            },
        );
        let right = two.service.lock().unwrap().add_voucher().unwrap();
        let voucher = im_wire::voucher::VoucherCode {
            endpoint: two.address.to_string(),
            pin: two.pin(),
            right,
        }
        .encode();
        let mut other = two.bob();
        other.redeem(&voucher).unwrap();
        let access = other
            .create_invitation(&NewDirect {
                name: "Alice".into(),
                note: None,
            })
            .unwrap();
        let mut alice = Client::open(
            Vault::open(&one.root.path().join("a"), PASSWORD).unwrap(),
            connector(&Cancellation::default(), &Tor::new(no_tor())),
        )
        .unwrap();
        alice.join(&access).unwrap();
        for _ in 0..6 {
            alice.sync().unwrap();
            other.sync().unwrap();
        }
        let selected = alice
            .snapshot()
            .unwrap()
            .gateways
            .iter()
            .find(|g| g.key.0 == two.pin().0)
            .unwrap()
            .id;
        alice.refresh_balance(selected).unwrap();
        for with_access in [false, true] {
            let event = apply(
                &mut alice,
                Command::CreatePersonalInvitation {
                    view: crate::view::ViewId(42),
                    request: 9,
                    server: im_core::client::ServerKey(two.pin().0),
                    new: NewDirect { name: "Friend".into(), note: None },
                    with_access,
                },
            )
            .unwrap()
            .unwrap();
            let Event::PersonalInvitationReady(view, request, text, _) =
                event
            else {
                panic!("wrong result");
            };
            assert_eq!(view, crate::view::ViewId(42));
            assert_eq!(request, 9);
            let code =
                im_core::group::contact::ContactCode::read(&text).unwrap();
            assert_eq!(code.endpoint, two.address.to_string());
            assert_eq!(code.pin, two.pin());
            assert!(matches!(
                im_core::client::preview_code(&text).unwrap(),
                im_core::client::CodePreview::Direct { access, .. }
                if access == with_access
            ));
        }
    }

    #[test]
    fn personal_invitation_rechecks_removed_server_and_budget() {
        let served = Served::new();
        let (commands, events) = served.alice();
        commands
            .send(Command::CreatePersonalInvitation {
                view: crate::view::ViewId(42),
                request: 17,
                server: im_core::client::ServerKey([77; 32]),
                new: NewDirect { name: "Friend".into(), note: None },
                with_access: true,
            })
            .unwrap();
        loop {
            match events.recv_timeout(Duration::from_secs(5)).unwrap() {
                Event::PersonalInvitationFailed(view, request, _) => {
                    assert_eq!(view, crate::view::ViewId(42));
                    assert_eq!(request, 17);
                    break;
                }
                Event::Failed(..) => panic!("unscoped failure"),
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
        served.service.lock().unwrap().set_access_settings(
            im_server::access::AccessSettings {
                invite_start: 0,
                invite_max: 0,
                invite_delay: 0,
                ..Default::default()
            },
        );
        let right = served.service.lock().unwrap().add_voucher().unwrap();
        let voucher = im_wire::voucher::VoucherCode {
            endpoint: served.address.to_string(),
            pin: served.pin(),
            right,
        }
        .encode();
        let mut bob = served.bob();
        bob.redeem(&voucher).unwrap();
        bob.refresh_balance(0).unwrap();
        let before = bob.snapshot().unwrap().chats.len();
        let event = apply(
            &mut bob,
            Command::CreatePersonalInvitation {
                view: crate::view::ViewId(42),
                request: 18,
                server: im_core::client::ServerKey(served.pin().0),
                new: NewDirect { name: "Friend".into(), note: None },
                with_access: true,
            },
        )
        .unwrap()
        .unwrap();
        assert!(matches!(event,
            Event::PersonalInvitationFailed(view, 18, _)
            if view == crate::view::ViewId(42)));
        assert_eq!(bob.snapshot().unwrap().chats.len(), before);
    }

    #[test]
    fn wrong_link_password_returns_to_its_requesting_view() {
        let (root, alice, _bob, _) = pair();
        drop(alice);
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path: root.path().join("a"),
                password: String::from_utf8(PASSWORD.to_vec())
                    .unwrap()
                    .into(),
                setup: None,
            })
            .unwrap();
        let timeout = Duration::from_secs(15);
        while !matches!(
            events.recv_timeout(timeout).unwrap(),
            Event::Ready(_)
        ) {}
        commands
            .send(Command::LinkDevice(
                crate::view::ViewId(42),
                Zeroizing::new("wrong".into()),
            ))
            .unwrap();
        loop {
            match events.recv_timeout(timeout).unwrap() {
                Event::LinkFailed(view, message) => {
                    assert_eq!(view, crate::view::ViewId(42));
                    assert_eq!(message, "Wrong password");
                    break;
                }
                Event::Failed(_, message) => panic!("unscoped: {message}"),
                _ => {}
            }
        }
        commands.send(Command::Quit).unwrap();
    }

    #[test]
    fn a_wrong_link_password_shows_its_reason() {
        let error = anyhow::Error::from(DeviceProblem::WrongPassword);
        assert_eq!(device_failure_message(&error), Some("Wrong password"));
        assert_eq!(action_failure_message(&error), "Wrong password");
        let limit = anyhow::Error::from(DeviceProblem::Limit);
        assert_eq!(action_failure_message(&limit), "You have 5 devices");
    }

    #[test]
    fn a_refused_redeem_reports_its_own_text_at_the_first_start() {
        use im_core::client::RedeemProblem;
        for problem in [
            RedeemProblem::Used,
            RedeemProblem::Full,
            RedeemProblem::Ended,
            RedeemProblem::Split,
            RedeemProblem::Lost,
        ] {
            let error = anyhow::Error::from(problem);
            assert_eq!(
                failure_of(&error),
                UnlockFailure::Code(problem.description())
            );
        }
        let other = anyhow::anyhow!("other");
        assert_eq!(failure_of(&other), UnlockFailure::Other);
    }

    #[test]
    fn rename_command_returns_the_new_label() {
        let (_root, _alice, mut bob, chat) = pair();
        let event = apply(&mut bob, Command::Rename(chat, "Ann".into()));
        let Ok(Some(Event::Renamed(snapshot))) = event else {
            panic!("expected a rename event");
        };
        assert_eq!(snapshot.chats[0].label, "Ann");
    }

    #[test]
    fn an_empty_rename_resets_the_label() {
        let (_root, _alice, mut bob, chat) = pair();
        let before = bob.snapshot().unwrap().chats[0].label.clone();
        apply(&mut bob, Command::Rename(chat.clone(), "Ann".into()))
            .unwrap();
        let event = apply(&mut bob, Command::Rename(chat, String::new()));
        let Ok(Some(Event::Renamed(snapshot))) = event else {
            panic!("expected a rename event");
        };
        assert_eq!(snapshot.chats[0].label, before);
    }

    #[test]
    fn mark_read_command_clears_unread() {
        let (_root, mut alice, mut bob, chat) = pair();
        let peer = alice.snapshot().unwrap().chats[0].id.clone();
        alice.send(peer, "hello").unwrap();
        for _ in 0..6 {
            alice.sync().unwrap();
            bob.sync().unwrap();
        }
        assert_eq!(bob.snapshot().unwrap().chats[0].unread, 1);
        let event = apply(&mut bob, Command::MarkRead(chat));
        let Ok(Some(Event::Read(snapshot))) = event else {
            panic!("expected a read event");
        };
        assert_eq!(snapshot.chats[0].unread, 0);
    }

    #[test]
    fn permanent_service_failure_is_not_an_offline_connection() {
        let failure = Err(ServiceError(Code::Expired).into());
        assert!(sync_online(&failure, false));
    }

    #[test]
    fn a_dropped_balance_is_read_again() {
        use im_core::client::GatewayView;
        let gateway = |registered, balance| GatewayView {
            confirmed: true,
            key: im_core::client::ServerKey([0; 32]),
            alias: None,
            remove_problem: None,
            id: 1,
            name: "gw".into(),
            endpoint: String::new(),
            registered,
            can_create: registered,
            chat_tokens: 0,
            problem: None,
            halted: None,
            halted_chat: None,
            invite_balance: balance,
            invite_delayed: false,
            self_group: true,
        };
        assert!(balance_dropped(&[gateway(true, None)]));
        assert!(!balance_dropped(&[gateway(true, Some((2, 0)))]));
        // a gateway with no registration has no balance to read
        assert!(!balance_dropped(&[gateway(false, None)]));
    }

    #[test]
    fn a_down_server_does_not_make_a_pass_each_second() {
        let down = WatchPlan { down: true, ..WatchPlan::default() };
        assert!(!retry_soon(true, &down));
        assert!(retry_soon(true, &WatchPlan::default()));
        assert!(!retry_soon(false, &WatchPlan::default()));
    }

    #[test]
    fn one_gateway_down_is_still_online() {
        let failure = Err(anyhow!("connection refused"));
        assert!(sync_online(&failure, true), "another one answered");
    }

    #[test]
    fn the_only_gateway_down_is_offline() {
        let failure = Err(anyhow!("connection refused"));
        assert!(!sync_online(&failure, false));
    }

    #[test]
    fn quota_action_reports_quota_instead_of_reconnection_advice() {
        let failure = ServiceError(Code::Quota).into();
        assert_eq!(
            action_failure_message(&failure),
            Problem::Quota.description()
        );
    }

    #[test]
    fn a_quota_on_a_new_code_names_the_open_invitations() {
        let failure = ServiceError(Code::Quota).into();
        assert_eq!(
            invite_failure_message(&failure),
            "Too many open invitations in this group; revoke one"
        );
        let other = anyhow::Error::from(JoinProblem::Used);
        assert_eq!(
            invite_failure_message(&other),
            action_failure_message(&other)
        );
    }

    #[test]
    fn unlock_of_a_busy_profile_reports_busy() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        let _held = Vault::create(&path, PASSWORD).unwrap();
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path,
                password: Zeroizing::new(
                    "synthetic worker password".into(),
                ),
                setup: None,
            })
            .unwrap();
        let event = events.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(event, Event::UnlockFailed(UnlockFailure::Busy)));
    }

    #[test]
    fn unlock_of_a_newer_profile_reports_newer() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        let mut vault = Vault::create(&path, PASSWORD).unwrap();
        vault
            .transaction(|conn| {
                im_core::vault::record_put(
                    conn,
                    "schema",
                    &(im_core::vault::PROFILE_SCHEMA + 1),
                )
            })
            .unwrap();
        drop(vault);
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path,
                password: Zeroizing::new(
                    "synthetic worker password".into(),
                ),
                setup: None,
            })
            .unwrap();
        let event = events.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(
            event,
            Event::UnlockFailed(UnlockFailure::Newer)
        ));
    }

    #[test]
    fn unlock_makes_a_profile_in_an_empty_directory() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        std::fs::create_dir(&path).unwrap();
        let tor = Tor::new(Arc::new(|_, _| Err(anyhow!("no Tor"))));
        let open = |path: PathBuf| {
            let password = String::from_utf8(PASSWORD.to_vec()).unwrap();
            let cancellation = Cancellation::default();
            unlock(path, password.into(), None, &cancellation, &tor)
        };
        let opened = open(path.clone()).unwrap();
        assert!(matches!(opened, Unlocked::NeedsSetup(_)));
        let other = root.path().join("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("notes.txt"), "mine").unwrap();
        let error = open(other).err().unwrap();
        assert_eq!(failure_of(&error), UnlockFailure::OtherFiles);
    }

    /// The most passes that begin in one second, over the next four.
    fn most_passes(events: &Receiver<Event>) -> usize {
        while events.try_recv().is_ok() {}
        let until = Instant::now() + Duration::from_secs(4);
        let mut passes = Vec::new();
        while Instant::now() < until {
            if let Ok(Event::Connecting(true)) =
                events.recv_timeout(Duration::from_millis(50))
            {
                passes.push(Instant::now());
            }
        }
        assert!(!passes.is_empty(), "the worker did not try again");
        passes
            .iter()
            .map(|start| {
                let second = *start..*start + Duration::from_secs(1);
                passes.iter().filter(|at| second.contains(*at)).count()
            })
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn a_tor_that_fails_at_once_makes_no_burst_of_passes() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let (commands, events) =
            served.alice_with(made.factory(served.address, true));
        thread::sleep(Duration::from_millis(1500));
        let tor = made.tor(0);
        tor.ready.store(false, SeqCst);
        for stream in tor.streams.lock().unwrap().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        let most = most_passes(&events);
        commands.send(Command::Quit).unwrap();
        assert!(most <= 3, "{most} passes in one second");
    }

    #[test]
    fn a_switch_to_a_tor_that_fails_at_once_makes_no_burst() {
        let served = Served::onion();
        let made = Arc::new(Made::default());
        let works = made.factory(served.address, true);
        let fails = made.factory(served.address, false);
        let (commands, events) =
            served.alice_with(Arc::new(move |dirs, bridges| {
                if bridges == Bridges::Off {
                    works(dirs, bridges)
                } else {
                    fails(dirs, bridges)
                }
            }));
        thread::sleep(Duration::from_millis(1500));
        commands.send(Command::SetBridges(Bridges::Snowflake)).unwrap();
        let most = most_passes(&events);
        commands.send(Command::Quit).unwrap();
        assert_eq!(made.count(), 2, "Tor did not restart");
        assert!(most <= 3, "{most} passes in one second");
    }

    #[test]
    fn unlock_with_a_wrong_password_reports_password() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        drop(Vault::create(&path, PASSWORD).unwrap());
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path,
                password: Zeroizing::new("another long password".into()),
                setup: None,
            })
            .unwrap();
        let event = events.recv_timeout(Duration::from_secs(30)).unwrap();
        assert!(matches!(
            event,
            Event::UnlockFailed(UnlockFailure::Password)
        ));
    }

    // A magic of 8 bytes and 20 zero bytes, in the envelope.
    fn sealed(magic: &[u8; 8]) -> Zeroizing<String> {
        let mut body = magic.to_vec();
        body.extend_from_slice(&[0; 20]);
        im_wire::envelope::seal(&body).unwrap()
    }

    fn start_with(code: Zeroizing<String>) -> Event {
        let root = tempfile::tempdir().unwrap();
        let (commands, events) = spawn().unwrap();
        commands
            .send(Command::Unlock {
                path: root.path().join("p"),
                password: Zeroizing::new(
                    "synthetic worker password".into(),
                ),
                setup: Some(Start::Code(CodeInput { code })),
            })
            .unwrap();
        events.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    #[test]
    fn a_refused_chat_code_reports_its_reason() {
        let older = start_with(sealed(b"IMINV004"));
        assert!(matches!(
            older,
            Event::UnlockFailed(UnlockFailure::Code(
                "This code is from an older version; ask for a new code"
            ))
        ));
        let newer = start_with(sealed(b"IMINV099"));
        assert!(matches!(
            newer,
            Event::UnlockFailed(UnlockFailure::Code(
                "This code is from a newer version; update the app"
            ))
        ));
    }

    #[test]
    fn runtime_mailbox_errors_keep_the_underlying_context() {
        let mut mailbox = LazyMailbox::with_connector(
            ConnectionInfo {
                endpoint: "example.invalid:7443".into(),
                pin: Fixed([1; 32]),
            },
            Box::new(|_, _| Err(anyhow!("synthetic dial failure"))),
        );
        let error = mailbox.request(Operation::Hello {}).unwrap_err();
        assert_eq!(error.to_string(), "synthetic dial failure");
    }

    /// A mailbox of the tests that keeps the deadline of its request.
    struct Recorder(Arc<Mutex<Option<Instant>>>);

    impl Mailbox for Recorder {
        fn request(&mut self, _: Operation) -> Result<Reply> {
            Err(anyhow!("recorded"))
        }

        fn set_deadline(&mut self, deadline: Option<Instant>) {
            *self.0.lock().unwrap() = deadline;
        }
    }

    #[test]
    fn a_slow_connect_leaves_the_request_its_time() {
        let seen = Arc::new(Mutex::new(None));
        let shared = seen.clone();
        let mut mailbox = LazyMailbox::with_connector(
            ConnectionInfo {
                endpoint: "gw.test:7443".into(),
                pin: Fixed([1; 32]),
            },
            Box::new(move |_, _| {
                // Tor builds its circuit: longer than the request may take
                std::thread::sleep(Duration::from_millis(300));
                Ok(Box::new(Recorder(shared.clone())) as Box<dyn Mailbox>)
            }),
        );
        let budget = Duration::from_millis(200);
        let _ = mailbox.send(Operation::Hello {}, Instant::now() + budget);
        let deadline = seen.lock().unwrap().expect("a deadline");
        assert!(
            deadline > Instant::now() + budget / 2,
            "the request lost its time to the connect"
        );
    }

    #[test]
    fn a_connection_failure_names_its_cause() {
        use std::io::{Error as Io, ErrorKind};
        let failure = |make: fn() -> anyhow::Error| {
            let mut mailbox = LazyMailbox::with_connector(
                ConnectionInfo {
                    endpoint: "gw.test:7443".into(),
                    pin: Fixed([1; 32]),
                },
                Box::new(move |_, _| Err(make())),
            );
            let error = mailbox.request(Operation::Hello {}).unwrap_err();
            failure_of(&error)
        };
        assert_eq!(
            failure(|| anyhow::Error::new(im_net::InvalidEndpoint)),
            UnlockFailure::Endpoint
        );
        assert_eq!(
            failure(|| anyhow::Error::new(TorNotReady).context("no net")),
            UnlockFailure::Tor
        );
        assert_eq!(
            failure(|| anyhow!(
                "TLS handshake failed: {}",
                im_net::PIN_MISMATCH
            )),
            UnlockFailure::ServerKey
        );
        assert_eq!(
            failure(|| Io::from(ErrorKind::ConnectionRefused).into()),
            UnlockFailure::Refused
        );
        assert_eq!(
            failure(|| Io::from(ErrorKind::TimedOut).into()),
            UnlockFailure::NoAnswer
        );
        assert_eq!(
            failure(|| anyhow!("other")),
            UnlockFailure::Connection
        );
        for each in [
            UnlockFailure::Endpoint,
            UnlockFailure::Tor,
            UnlockFailure::ServerKey,
            UnlockFailure::Refused,
            UnlockFailure::NoAnswer,
        ] {
            let text = each.setup_description().unwrap();
            assert_ne!(
                text,
                UnlockFailure::Connection.setup_description().unwrap()
            );
        }
    }

    #[test]
    fn startup_connection_errors_keep_a_safe_reason() {
        let mut mailbox = LazyMailbox::with_connector(
            ConnectionInfo {
                endpoint: "example.invalid:7443".into(),
                pin: Fixed([1; 32]),
            },
            Box::new(|_, _| Err(anyhow!("private diagnostic details"))),
        );
        let error = mailbox
            .request(Operation::CheckEnrollment {
                enrollment: Fixed([2; 32]),
            })
            .unwrap_err();
        let failure = failure_of(&error);
        assert_eq!(failure, UnlockFailure::Connection);
        assert!(!failure
            .setup_description()
            .unwrap()
            .contains("private diagnostic details"));
    }

    #[test]
    fn startup_link_errors_keep_the_device_reason() {
        let error = anyhow::Error::new(DeviceProblem::Expired);
        assert_eq!(
            failure_of(&error),
            UnlockFailure::Device(DeviceProblem::Expired),
        );
    }
}
