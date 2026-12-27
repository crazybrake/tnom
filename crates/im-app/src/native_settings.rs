//! Session presentation for native Settings, independent of a UI toolkit.
pub mod codec;

use crate::{
    action::Action,
    onboard,
    session::Session,
    state::{Panel, Phase},
    sync_status,
    text::clean_text,
    view::ViewId,
};
use im_core::{
    client::{Appearance, Bridges, DeviceView, ServerKey, Snapshot},
    group::MemberId,
};
use std::sync::atomic::{AtomicU64, Ordering};
use zeroize::Zeroizing;

static NEXT: AtomicU64 = AtomicU64::new(1);
fn token() -> u64 {
    let mut current = NEXT.load(Ordering::Relaxed);
    loop {
        let next = current
            .checked_add(1)
            .expect("native request identifiers exhausted");
        match NEXT.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return current,
            Err(found) => current = found,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct LinkConfirmation {
    pub name: String,
    pub sas: String,
    pub expires_at: u64,
}

/// Explicit worker operations, never arbitrary UI actions.
pub enum SettingsOperation {
    Reconnect(ServerKey),
    ServerAlias(ServerKey, Option<String>),
    CodeWarning(bool),
    Bridges(Bridges),
    Background(Option<u32>),
    AskHistory,
    Link(Zeroizing<String>),
    Remove(MemberId, Zeroizing<String>),
    Join { code: Zeroizing<String>, name: String },
    Confirm { expected: LinkConfirmation, accept: bool },
}

/// Results of one operation; secrets never enter ordinary presentation.
pub struct SettingsApplied {
    pub snapshot: Snapshot,
    pub appearance: Option<Appearance>,
    pub bridges: Option<Bridges>,
    pub code: Option<Zeroizing<String>>,
}

pub(crate) struct SettingsCompletion {
    pub request: u64,
    pub result: Result<(), &'static str>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum AuthorizationKind {
    Link,
    Remove(MemberId),
}

pub enum SettingsRequest {
    Reconnect(ServerKey),
    ServerAlias(ServerKey, Option<String>),
    CodeWarning(bool),
    Bridges(Bridges),
    AddBridge(String),
    Background(Option<u32>),
    AskHistory,
    BeginLink,
    BeginRemove(MemberId),
    CancelAuthorization,
    Password { request: u64, password: Zeroizing<String> },
    Join { code: Zeroizing<String>, name: String },
    ConfirmLink { expected: LinkConfirmation, accept: bool },
}

pub enum SettingsReply {
    Accepted(u64),
    Authorization { request: u64, kind: AuthorizationKind },
    Rejected(&'static str),
}

pub struct SettingsServer {
    pub key: ServerKey,
    pub label: String,
    pub status: String,
    pub endpoint: String,
    pub via_tor: bool,
    pub alias: Option<String>,
    pub registered: bool,
    pub chat_tokens: usize,
    pub connected: bool,
    pub connecting: bool,
}

pub struct SettingsTransfer {
    pub device: MemberId,
    pub device_name: String,
    pub chat: String,
    pub label: String,
    pub status: String,
}

pub struct SettingsSnapshot {
    pub connection: String,
    pub servers: Vec<SettingsServer>,
    pub tor: Vec<String>,
    pub bridges: Bridges,
    pub devices: Vec<DeviceView>,
    pub transfers: Vec<SettingsTransfer>,
    pub history: Option<String>,
    pub history_details: Vec<String>,
    pub retry_history: bool,
    pub code_warning: bool,
    pub background: Option<u32>,
    pub link_problem: Option<String>,
    pub can_join: bool,
    pub busy: bool,
    pub request: u64,
    pub error: Option<&'static str>,
    pub confirmation: Option<LinkConfirmation>,
    pub sas: Option<String>,
    pub expires_at: Option<u64>,
    pub has_code: bool,
}

pub struct SettingsFlow {
    token: u64,
    view: ViewId,
    generation: u64,
    authorization: Option<(u64, AuthorizationKind)>,
    visible_result: Option<u64>,
    link_owner: Option<u64>,
    /// The words of the new recovery key do not show again.
    words_written: bool,
}

/// The steps of the page "Backup".
pub enum BackupStep {
    Start,
    Written,
    Check(Zeroizing<String>),
    /// The form for the words of a lost primary, and its answers.
    OldWords,
    TakeRoots(Zeroizing<String>),
    Lost,
    AcceptLoss,
    Cancel,
    Share(std::path::PathBuf),
    Sent(bool),
}

fn link_problem(session: &Session) -> Option<String> {
    let state = &session.state;
    let snapshot = &state.snapshot;
    if state.settings_pending.is_some()
        || state.action_pending()
        || snapshot.link.is_some()
        || snapshot.link_sas.is_some()
        || state.view().link_pending
    {
        return Some("A device operation is in progress".into());
    }
    if !snapshot.has_self
        && !(snapshot.chats.is_empty() && snapshot.devices.is_empty())
    {
        return Some(onboard::NO_SELF_DEVICES.into());
    }
    if snapshot.devices.len() >= im_core::group::device::MAX_DEVICES {
        return Some("You have the maximum number of devices".into());
    }
    // it cannot add a device to the old chats before that
    if state.backup.words_needed {
        return Some(crate::recovery::WORDS_NEEDED.into());
    }
    onboard::link_elsewhere(&snapshot.devices)
}

impl SettingsFlow {
    pub fn open(session: &mut Session) -> Option<Self> {
        if session.is_locking()
            || !matches!(session.state.phase, Phase::Open)
        {
            return None;
        }
        Some(Self {
            token: token(),
            view: session.state.add_view(false),
            generation: session.state.profile_generation,
            authorization: None,
            visible_result: None,
            link_owner: None,
            words_written: false,
        })
    }
    pub fn token(&self) -> u64 {
        self.token
    }
    fn live(&self, session: &Session) -> bool {
        !session.is_locking()
            && matches!(session.state.phase, Phase::Open)
            && self.generation == session.state.profile_generation
            && session.state.view_of(self.view).is_some()
    }
    pub fn has_server(&self, session: &Session, key: ServerKey) -> bool {
        self.live(session)
            && session.state.snapshot.gateways.iter().any(|g| g.key == key)
    }
    pub fn snapshot(
        &self,
        session: &Session,
        now: u64,
    ) -> Option<SettingsSnapshot> {
        if !self.live(session) {
            return None;
        }
        let state = &session.state;
        let snapshot = &state.snapshot;
        let result = state.view_of(self.view)?.settings_result.as_ref();
        let link = snapshot.link.as_ref().filter(|l| l.expires_at > now);
        Some(SettingsSnapshot {
            connection: sync_status::summary(state),
            servers: snapshot
                .gateways
                .iter()
                .zip(sync_status::server_lines(state))
                .map(|(g, (_, status))| SettingsServer {
                    key: g.key,
                    label: crate::text::clean_text(g.display_name()),
                    status,
                    endpoint: crate::text::clean_text(&g.endpoint),
                    via_tor: g.via_tor(),
                    alias: g.alias.clone(),
                    registered: g.registered,
                    chat_tokens: g.chat_tokens,
                    connected: state.online.is_some()
                        && !state.connection_pending
                        && g.confirmed
                        && g.problem.is_none()
                        && g.halted.is_none(),
                    connecting: g.halted.is_none()
                        && (state.connection_pending
                            || state.online.is_none()
                            || matches!(g.problem, Some(
                                im_core::client::Problem::Connecting
                                | im_core::client::Problem::WaitingForTor))
                            || (g.problem.is_some() && state.connecting)),
                })
                .collect(),
            tor: crate::commands::tor_lines(&state.tor, &state.bridges),
            bridges: state.bridges.clone(),
            devices: snapshot.devices.clone(),
            transfers: snapshot
                .transfers
                .iter()
                .map(|t| SettingsTransfer {
                    device: t.device.clone(),
                    device_name: snapshot
                        .devices
                        .iter()
                        .find(|d| d.leaf == t.device)
                        .map_or_else(
                            || "Unknown device".to_owned(),
                            |d| clean_text(&d.name),
                        ),
                    chat: t.chat.clone(),
                    label: clean_text(
                        snapshot
                            .chats
                            .iter()
                            .find(|c| c.id == t.chat)
                            .map_or(t.chat.as_str(), |c| c.label.as_str()),
                    ),
                    status: match &t.state {
                        im_core::client::TransferState::Soon => {
                            use im_core::client::TransferProgress::*;
                            match t.progress {
                                Offered => {
                                    "Waiting for the device to join".into()
                                }
                                Linked => "Waiting to add the chat".into(),
                                Committing => "Adding the chat".into(),
                                Waiting => {
                                    "Waiting for chat access".into()
                                }
                            }
                        }
                        im_core::client::TransferState::ReadOnly => {
                            "Read only on this device".into()
                        }
                        im_core::client::TransferState::Unproved => {
                            "Waits until another member writes".into()
                        }
                        im_core::client::TransferState::OldPeer(name) => {
                            format!(
                                "Waiting for an updated client from {}",
                                clean_text(name)
                            )
                        }
                    },
                })
                .collect(),
            history: sync_status::history_line(state),
            history_details: sync_status::history_details(state),
            retry_history: snapshot
                .history
                .as_ref()
                .is_some_and(|h| h.failed),
            code_warning: snapshot.code_warning,
            background: state.appearance.chosen(None).background,
            link_problem: link_problem(session),
            can_join: snapshot.chats.is_empty()
                && snapshot.devices.is_empty()
                && snapshot.link.is_none()
                && snapshot.link_sas.is_none(),
            busy: state.settings_pending.is_some(),
            request: result.map_or(0, |r| r.request),
            error: result
                .filter(|r| self.visible_result == Some(r.request))
                .and_then(|r| r.result.as_ref().err().copied())
                .or(state.view_of(self.view)?.settings_bridge_error),
            confirmation: link.and_then(|l| {
                l.request.as_ref().map(|(name, sas)| LinkConfirmation {
                    name: name.clone(),
                    sas: sas.clone(),
                    expires_at: l.expires_at,
                })
            }),
            sas: snapshot.link_sas.clone(),
            expires_at: link.map(|l| l.expires_at),
            has_code: self.link_code(session, now).is_some(),
        })
    }
    pub fn link_code(
        &self,
        session: &Session,
        now: u64,
    ) -> Option<Zeroizing<String>> {
        if !self.live(session) {
            return None;
        }
        let state = &session.state;
        let (owner, code) =
            state.view_of(self.view)?.settings_code.as_ref()?;
        if self.link_owner != Some(*owner) {
            return None;
        }
        let link = state.snapshot.link.as_ref()?;
        if link.expires_at <= now
            || link.request.is_some()
            || link.code.as_ref() != Some(code)
        {
            return None;
        }
        Some(code.clone())
    }
    /// The words of a new recovery key, until the person wrote them.
    pub fn recovery_words(
        &self,
        session: &Session,
    ) -> Option<Zeroizing<String>> {
        if !self.live(session) || self.words_written {
            return None;
        }
        self.key_form(session).map(crate::recovery::KeyForm::words)
    }
    /// The form of the open page, not of another view.
    fn key_form<'a>(
        &self,
        session: &'a Session,
    ) -> Option<&'a crate::recovery::KeyForm> {
        let view = session.state.view_of(self.view)?;
        session
            .state
            .key_form
            .as_ref()
            .filter(|_| matches!(view.panel, Panel::RecoveryKey))
    }
    /// The panel of the open page, not of another view.
    pub(crate) fn panel<'a>(
        &self,
        session: &'a Session,
    ) -> Option<&'a Panel> {
        Some(&session.state.view_of(self.view)?.panel)
    }
    /// The places of the asked words, while they are asked.
    pub fn recovery_asked(&self, session: &Session) -> Option<[usize; 3]> {
        self.key_form(session).map(crate::recovery::KeyForm::asked)
    }
    pub fn backup(&mut self, session: &mut Session, step: BackupStep) {
        let action = match step {
            BackupStep::Start => {
                self.words_written = false;
                Action::StartRecoveryKey
            }
            BackupStep::Written => {
                self.words_written = true;
                return;
            }
            BackupStep::Check(words) => Action::RecoveryWords(words),
            BackupStep::OldWords => Action::StartTakeRoots,
            BackupStep::TakeRoots(words) => Action::TakeRoots(words),
            BackupStep::Lost => Action::LostWords,
            BackupStep::AcceptLoss => {
                self.words_written = false;
                Action::AcceptLoss
            }
            BackupStep::Cancel => Action::ClosePanel,
            BackupStep::Share(directory) => Action::ShareBackup(directory),
            BackupStep::Sent(sent) => Action::BackupSent(sent),
        };
        if self.live(session) {
            session.perform_in(self.view, action);
        }
    }
    pub fn dispatch(
        &mut self,
        session: &mut Session,
        request: SettingsRequest,
    ) -> SettingsReply {
        if !self.live(session) {
            return SettingsReply::Rejected("Settings is closed");
        }
        if matches!(request, SettingsRequest::CancelAuthorization) {
            self.visible_result = None;
            let completed = session
                .state
                .view_of(self.view)
                .and_then(|v| v.settings_code.as_ref())
                .is_some_and(|(request, _)| {
                    self.link_owner == Some(*request)
                });
            if !completed {
                self.link_owner = None;
            }
            self.authorization = None;
            return SettingsReply::Accepted(0);
        }
        if session.state.settings_pending.is_some()
            && !matches!(
                &request,
                SettingsRequest::Bridges(_)
                    | SettingsRequest::AddBridge(_)
            )
        {
            return SettingsReply::Rejected(
                "A settings operation is in progress",
            );
        }
        let operation = match request {
            SettingsRequest::Reconnect(key) => {
                if !self.has_server(session, key) {
                    return SettingsReply::Rejected("Server is missing");
                }
                SettingsOperation::Reconnect(key)
            }
            SettingsRequest::ServerAlias(key, alias) => {
                if !self.has_server(session, key) {
                    return SettingsReply::Rejected("Server is missing");
                }
                let alias = alias
                    .map(|name| name.trim().to_owned())
                    .filter(|name| !name.is_empty());
                if alias
                    .as_deref()
                    .is_some_and(|name| !im_core::group::valid_title(name))
                {
                    return SettingsReply::Rejected("Invalid server name");
                }
                SettingsOperation::ServerAlias(key, alias)
            }
            SettingsRequest::BeginLink => {
                if link_problem(session).is_some() {
                    return SettingsReply::Rejected(
                        "A new device cannot be linked now; check Devices",
                    );
                }
                let request = token();
                self.visible_result = None;
                self.authorization =
                    Some((request, AuthorizationKind::Link));
                return SettingsReply::Authorization {
                    request,
                    kind: AuthorizationKind::Link,
                };
            }
            SettingsRequest::BeginRemove(leaf) => {
                if !session
                    .state
                    .snapshot
                    .devices
                    .iter()
                    .any(|d| d.leaf == leaf && !d.this)
                {
                    return SettingsReply::Rejected(
                        "This device cannot be removed here",
                    );
                }
                let request = token();
                self.visible_result = None;
                self.authorization = Some((
                    request,
                    AuthorizationKind::Remove(leaf.clone()),
                ));
                return SettingsReply::Authorization {
                    request,
                    kind: AuthorizationKind::Remove(leaf),
                };
            }
            SettingsRequest::Password { request, password } => {
                let Some((expected, kind)) = self.authorization.as_ref()
                else {
                    return SettingsReply::Rejected(
                        "Authorization is closed",
                    );
                };
                if *expected != request || password.is_empty() {
                    return SettingsReply::Rejected(
                        "Check the authorization and password",
                    );
                }
                match kind {
                    AuthorizationKind::Link => {
                        if link_problem(session).is_some() {
                            return SettingsReply::Rejected(
                                "Linking is unavailable; check Devices",
                            );
                        }
                        SettingsOperation::Link(password)
                    }
                    AuthorizationKind::Remove(leaf) => {
                        if !session
                            .state
                            .snapshot
                            .devices
                            .iter()
                            .any(|d| &d.leaf == leaf && !d.this)
                        {
                            return SettingsReply::Rejected(
                                "The selected device is unavailable",
                            );
                        }
                        SettingsOperation::Remove(leaf.clone(), password)
                    }
                }
            }
            SettingsRequest::CodeWarning(on) => {
                SettingsOperation::CodeWarning(on)
            }
            SettingsRequest::Bridges(bridges) => {
                if im_core::client::check_bridges(&bridges).is_err() {
                    return SettingsReply::Rejected(
                        "Check the bridge lines",
                    );
                }
                SettingsOperation::Bridges(bridges)
            }
            SettingsRequest::AddBridge(line) => {
                let mut lines = match &session.state.bridges {
                    Bridges::Lines(lines) => lines.clone(),
                    _ => Vec::new(),
                };
                lines.push(line.trim().into());
                let bridges = Bridges::Lines(lines);
                if im_core::client::check_bridges(&bridges).is_err() {
                    return SettingsReply::Rejected(
                        "Check the bridge line",
                    );
                }
                SettingsOperation::Bridges(bridges)
            }
            SettingsRequest::Background(color) => {
                if color.is_some_and(|c| c > 0xffffff) {
                    return SettingsReply::Rejected(
                        "Invalid background color",
                    );
                }
                SettingsOperation::Background(color)
            }
            SettingsRequest::AskHistory => SettingsOperation::AskHistory,
            SettingsRequest::Join { code, name } => {
                if !session.state.snapshot.chats.is_empty()
                    || !session.state.snapshot.devices.is_empty()
                {
                    return SettingsReply::Rejected(
                        "Only a new profile can join as a device",
                    );
                }
                if let Err(error) = onboard::check_link_code(&code)
                    .and_then(|_| onboard::check_device_name(&name))
                {
                    return SettingsReply::Rejected(error);
                }
                SettingsOperation::Join { code, name: name.trim().into() }
            }
            SettingsRequest::ConfirmLink { expected, accept } => {
                let current = session.state.snapshot.link.as_ref();
                if !current.is_some_and(|l| {
                    l.expires_at == expected.expires_at
                        && l.request.as_ref()
                            == Some(&(
                                expected.name.clone(),
                                expected.sas.clone(),
                            ))
                }) {
                    return SettingsReply::Rejected(
                        "The request changed; compare the codes again",
                    );
                }
                SettingsOperation::Confirm { expected, accept }
            }
            SettingsRequest::CancelAuthorization => unreachable!(),
        };
        let link = matches!(&operation, SettingsOperation::Link(_));
        let primary = !matches!(&operation, SettingsOperation::Bridges(_));
        let request = token();
        if !session.submit_settings(self.view, request, operation) {
            return SettingsReply::Rejected("Settings is busy");
        }
        if primary {
            self.visible_result = Some(request);
        }
        if link {
            self.link_owner = Some(request);
        }
        SettingsReply::Accepted(request)
    }
    pub fn close(self, session: &mut Session) {
        if self.generation == session.state.profile_generation {
            session.state.remove_view(self.view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        session::Session,
        state::Phase,
        worker::{Command, Event, TorChoice},
    };
    use std::{
        path::PathBuf,
        sync::mpsc::{self, Receiver, Sender},
    };

    pub(super) fn session() -> (Session, Receiver<Command>, Sender<Event>)
    {
        let (commands, incoming) = mpsc::sync_channel(32);
        let (events, outgoing) = mpsc::channel();
        let mut session = Session::test_with_worker(
            PathBuf::from("/unused"),
            commands,
            outgoing,
            TorChoice::none(),
            im_net::Cancellation::default(),
        );
        session.state.phase = Phase::Open;
        session.state.snapshot.has_self = true;
        (session, incoming, events)
    }

    #[test]
    fn the_backup_page_has_no_words_after_the_check() {
        let (mut session, commands, _) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        assert!(flow.recovery_words(&session).is_none());
        flow.backup(&mut session, BackupStep::Start);
        let words = flow.recovery_words(&session).unwrap();
        let asked = flow.recovery_asked(&session).unwrap();
        flow.backup(&mut session, BackupStep::Written);
        assert!(flow.recovery_words(&session).is_none());
        let wrong = Zeroizing::new("a b c".to_owned());
        flow.backup(&mut session, BackupStep::Check(wrong));
        assert!(flow.recovery_asked(&session).is_some());
        assert!(flow.recovery_words(&session).is_none());
        let all: Vec<&str> = words.split(' ').collect();
        let right = asked.map(|place| all[place - 1]).join(" ");
        let step = BackupStep::Check(Zeroizing::new(right));
        flow.backup(&mut session, step);
        assert!(flow.recovery_asked(&session).is_none());
        assert!(session.state.key_form.is_none());
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::RecoveryKey(_))
        ));
        // the page goes away with the words on it
        flow.backup(&mut session, BackupStep::Start);
        flow.close(&mut session);
        assert!(session.state.key_form.is_none());
    }

    #[test]
    fn settings_authorization_retries_after_wrong_password() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("auth")
        };
        flow.dispatch(
            &mut session,
            SettingsRequest::Password {
                request,
                password: "wrong".to_owned().into(),
            },
        );
        let Command::NativeSettings { view, request: job, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        events
            .send(Event::NativeSettings {
                view,
                request: job,
                result: Err("Wrong password"),
            })
            .unwrap();
        session.tick();
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::Password {
                    request,
                    password: "correct".to_owned().into()
                }
            ),
            SettingsReply::Accepted(_)
        ));
    }

    #[test]
    fn settings_authorization_cancel_hides_a_late_code() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("auth")
        };
        flow.dispatch(
            &mut session,
            SettingsRequest::Password {
                request,
                password: "pw".to_owned().into(),
            },
        );
        let Command::NativeSettings { view, request: job, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        flow.dispatch(&mut session, SettingsRequest::CancelAuthorization);
        let mut snapshot = session.state.snapshot.clone();
        snapshot.link = Some(im_core::client::LinkView {
            code: Some("late code".to_owned().into()),
            request: None,
            expires_at: u64::MAX,
        });
        events
            .send(Event::NativeSettings {
                view,
                request: job,
                result: Ok(SettingsApplied {
                    snapshot,
                    appearance: None,
                    bridges: None,
                    code: Some("late code".to_owned().into()),
                }),
            })
            .unwrap();
        session.tick();
        assert!(flow.link_code(&session, 0).is_none());
        assert!(!flow.snapshot(&session, 0).unwrap().has_code);
    }

    #[test]
    fn settings_authorization_cancel_hides_a_late_error() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("auth")
        };
        flow.dispatch(
            &mut session,
            SettingsRequest::Password {
                request,
                password: "pw".to_owned().into(),
            },
        );
        let Command::NativeSettings { view, request: job, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        flow.dispatch(&mut session, SettingsRequest::CancelAuthorization);
        events
            .send(Event::NativeSettings {
                view,
                request: job,
                result: Err("Wrong password"),
            })
            .unwrap();
        session.tick();
        assert!(flow.snapshot(&session, 0).unwrap().error.is_none());
    }

    #[test]
    fn settings_join_cancel_hides_a_late_error() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let code = im_core::group::link_code::LinkCode {
            endpoint: "127.0.0.1:7443".into(),
            pin: im_wire::Fixed([1; 32]),
            join_box: im_wire::Fixed([2; 32]),
            write: im_wire::Fixed([3; 32]),
            secret: zeroize::Zeroizing::new([4; 32]),
            expires_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + 300,
            primary: im_core::group::MemberId(im_wire::Fixed([5; 32])),
        }
        .encode()
        .unwrap();
        flow.dispatch(
            &mut session,
            SettingsRequest::Join { code, name: "Phone".into() },
        );
        let Command::NativeSettings { view, request, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        flow.dispatch(&mut session, SettingsRequest::CancelAuthorization);
        events
            .send(Event::NativeSettings {
                view,
                request,
                result: Err("Late join failure"),
            })
            .unwrap();
        session.tick();
        assert!(flow.snapshot(&session, 0).unwrap().error.is_none());
    }

    #[test]
    fn settings_same_name_removal_keeps_the_exact_leaf() {
        let (mut session, commands, _events) = session();
        let leaf = |id| im_core::group::MemberId(im_wire::Fixed([id; 32]));
        session.state.snapshot.devices = (1..=3)
            .map(|id| im_core::client::DeviceView {
                name: "Phone".into(),
                this: id == 1,
                primary: id == 1,
                leaf: leaf(id),
                added_at: id as u64,
            })
            .collect();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::BeginRemove(leaf(1))
            ),
            SettingsReply::Rejected(_)
        ));
        let SettingsReply::Authorization { request, .. } = flow
            .dispatch(&mut session, SettingsRequest::BeginRemove(leaf(3)))
        else {
            panic!("auth")
        };
        session.state.snapshot.devices.swap(1, 2);
        flow.dispatch(
            &mut session,
            SettingsRequest::Password {
                request,
                password: "pw".to_owned().into(),
            },
        );
        let Command::NativeSettings {
            operation: SettingsOperation::Remove(target, _),
            ..
        } = commands.try_recv().unwrap()
        else {
            panic!("remove")
        };
        assert_eq!(target, leaf(3));
    }

    #[test]
    fn settings_authorization_rechecks_a_lost_primary_role() {
        let (mut session, commands, _events) = session();
        session.state.snapshot.devices =
            vec![im_core::client::DeviceView {
                name: "This".into(),
                this: true,
                primary: true,
                leaf: im_core::group::MemberId(im_wire::Fixed([1; 32])),
                added_at: 0,
            }];
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("auth")
        };
        session.state.snapshot.devices[0].primary = false;
        session.state.snapshot.devices.push(im_core::client::DeviceView {
            name: "Other".into(),
            this: false,
            primary: true,
            leaf: im_core::group::MemberId(im_wire::Fixed([2; 32])),
            added_at: 0,
        });
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::Password {
                    request,
                    password: "pw".to_owned().into()
                }
            ),
            SettingsReply::Rejected(_)
        ));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn settings_requires_an_open_session() {
        let (mut session, _, _) = session();
        session.state.phase = Phase::Locked { first: false };
        assert!(SettingsFlow::open(&mut session).is_none());
        session.state.phase = Phase::Open;
        let flow = SettingsFlow::open(&mut session).unwrap();
        assert!(flow.snapshot(&session, 0).is_some());
        session.lock();
        assert!(flow.snapshot(&session, 0).is_none());
    }

    #[test]
    fn settings_connection_does_not_confirm_old_health_after_resume() {
        let (mut session, _commands, events) = session();
        let gateway = |id, problem| im_core::client::GatewayView {
            confirmed: true,
            key: im_core::client::ServerKey([id as u8; 32]),
            remove_problem: None,
            alias: None,
            id,
            name: format!("Server {id}"),
            endpoint: String::new(),
            registered: true,
            can_create: true,
            chat_tokens: 0,
            problem,
            halted: None,
            halted_chat: None,
            invite_balance: None,
            invite_delayed: false,
            self_group: false,
        };
        session.state.snapshot.gateways = vec![
            gateway(1, None),
            gateway(2, Some(im_core::client::Problem::Unavailable)),
        ];
        session.state.online = Some(true);
        let flow = SettingsFlow::open(&mut session).unwrap();
        let shot = flow.snapshot(&session, 0).unwrap();
        assert_eq!(shot.servers[0].status, "Connected");
        assert_eq!(
            shot.servers[1].status,
            "Unavailable · Retrying automatically"
        );
        session.set_network_active(false);
        session.set_network_active(true);
        events
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.tick();
        assert!(flow
            .snapshot(&session, 0)
            .unwrap()
            .servers
            .iter()
            .all(|g| g.status == "Checking connection…"));
    }

    #[test]
    fn settings_bridge_completion_does_not_finish_another_request() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        flow.dispatch(&mut session, SettingsRequest::CodeWarning(false));
        let Command::NativeSettings { view, request: owned, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        flow.dispatch(
            &mut session,
            SettingsRequest::Bridges(Bridges::Snowflake),
        );
        let Command::NativeSettings { request: bridge, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        events
            .send(Event::NativeSettings {
                view,
                request: bridge,
                result: Err("Bridge preference was not saved"),
            })
            .unwrap();
        session.tick();
        assert!(flow.snapshot(&session, 0).unwrap().busy);
        events
            .send(Event::NativeSettings {
                view,
                request: owned,
                result: Ok(SettingsApplied {
                    snapshot: session.state.snapshot.clone(),
                    appearance: None,
                    bridges: None,
                    code: None,
                }),
            })
            .unwrap();
        session.tick();
        let shot = flow.snapshot(&session, 0).unwrap();
        assert!(!shot.busy);
        assert_eq!(shot.error, Some("Bridge preference was not saved"));
    }

    #[test]
    fn settings_survives_sync_updates() {
        let (mut session, _commands, events) = session();
        let flow = SettingsFlow::open(&mut session).unwrap();
        events
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.tick();
        assert!(flow.snapshot(&session, 0).is_some());
    }

    #[test]
    fn settings_old_generation_cannot_touch_a_new_profile() {
        let (mut session, _commands, _events) = session();
        let mut old = SettingsFlow::open(&mut session).unwrap();
        session.state.apply(Event::Locked);
        session.state.phase = Phase::Open;
        let new = SettingsFlow::open(&mut session).unwrap();
        assert!(old.snapshot(&session, 0).is_none());
        assert!(matches!(
            old.dispatch(
                &mut session,
                SettingsRequest::CodeWarning(false)
            ),
            SettingsReply::Rejected(_)
        ));
        old.close(&mut session);
        assert!(new.snapshot(&session, 0).is_some());
    }

    #[test]
    fn settings_unrelated_failure_does_not_release_request_ownership() {
        let (mut session, _commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        flow.dispatch(&mut session, SettingsRequest::CodeWarning(false));
        events.send(Event::Failed(false, "unrelated")).unwrap();
        session.tick();
        assert!(flow.snapshot(&session, 0).unwrap().busy);
        assert!(flow.snapshot(&session, 0).unwrap().error.is_none());
        assert!(matches!(
            flow.dispatch(&mut session, SettingsRequest::BeginLink),
            SettingsReply::Rejected(_)
        ));
    }

    #[test]
    fn settings_background_previews_and_rolls_back_a_failed_save() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        flow.dispatch(
            &mut session,
            SettingsRequest::Background(Some(0x1d4ed8)),
        );
        assert_eq!(
            flow.snapshot(&session, 0).unwrap().background,
            Some(0x1d4ed8)
        );
        let Command::NativeSettings { view, request, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        events
            .send(Event::NativeSettings {
                view,
                request,
                result: Err("Could not save the color"),
            })
            .unwrap();
        session.tick();
        assert_eq!(flow.snapshot(&session, 0).unwrap().background, None);
        assert_eq!(
            flow.snapshot(&session, 0).unwrap().error,
            Some("Could not save the color")
        );
    }

    #[test]
    fn settings_bridge_choice_stays_actionable_during_an_owned_operation()
    {
        let (mut session, commands, _events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        flow.dispatch(&mut session, SettingsRequest::CodeWarning(false));
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::Bridges(Bridges::Snowflake)
            ),
            SettingsReply::Accepted(_)
        ));
        assert_eq!(session.state.bridges, Bridges::Snowflake);
        assert!(matches!(
            commands.try_recv().unwrap(),
            Command::NativeSettings {
                operation: SettingsOperation::CodeWarning(false),
                ..
            }
        ));
        assert!(matches!(
            commands.try_recv().unwrap(),
            Command::NativeSettings {
                operation: SettingsOperation::Bridges(Bridges::Snowflake),
                ..
            }
        ));
    }

    #[test]
    fn settings_actions_keep_the_selected_chat() {
        let (mut session, commands, _events) = session();
        session.state.view_mut().active = Some("selected".into());
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::CodeWarning(false)
            ),
            SettingsReply::Accepted(_)
        ));
        assert!(matches!(
            commands.try_recv().unwrap(),
            Command::NativeSettings {
                operation: SettingsOperation::CodeWarning(false),
                ..
            }
        ));
        flow.close(&mut session);
        assert_eq!(
            session.state.view().active.as_deref(),
            Some("selected")
        );
    }

    #[test]
    fn settings_rejects_a_removed_leaf_and_reused_server_slot() {
        let (mut session, commands, _events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let leaf = im_core::group::MemberId(im_wire::Fixed([7; 32]));
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::BeginRemove(leaf)
            ),
            SettingsReply::Rejected(_)
        ));
        let old_key = im_core::client::ServerKey([7; 32]);
        let new_key = im_core::client::ServerKey([8; 32]);
        session.state.snapshot.gateways.push(
            im_core::client::GatewayView {
                confirmed: true,
                key: old_key,
                remove_problem: None,
                alias: None,
                id: 7,
                name: "Server".into(),
                endpoint: "localhost:1".into(),
                registered: true,
                can_create: true,
                chat_tokens: 0,
                problem: None,
                halted: None,
                halted_chat: None,
                invite_balance: None,
                invite_delayed: false,
                self_group: false,
            },
        );
        assert!(flow.has_server(&session, old_key));
        session.state.snapshot.gateways[0].key = new_key;
        assert!(!flow.has_server(&session, old_key));
        assert!(flow.has_server(&session, new_key));
        assert!(commands.try_recv().is_err());
    }

    #[test]
    fn settings_link_result_cannot_reopen_a_closed_flow() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("authorization")
        };
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::Password {
                    request,
                    password: "pw".to_owned().into()
                }
            ),
            SettingsReply::Accepted(_)
        ));
        let Command::NativeSettings { view, request, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        flow.close(&mut session);
        let mut newer = SettingsFlow::open(&mut session).unwrap();
        assert!(matches!(
            newer.dispatch(&mut session, SettingsRequest::BeginLink),
            SettingsReply::Rejected(_)
        ));
        events
            .send(Event::NativeSettings {
                view,
                request,
                result: Err("Wrong password"),
            })
            .unwrap();
        session.tick();
        assert!(newer.snapshot(&session, 0).unwrap().error.is_none());
        assert!(newer.link_code(&session, 0).is_none());
        assert!(matches!(
            newer.dispatch(&mut session, SettingsRequest::BeginLink),
            SettingsReply::Authorization { .. }
        ));
    }

    #[test]
    fn settings_code_survives_an_unrelated_preference_result() {
        let (mut session, commands, events) = session();
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let SettingsReply::Authorization { request, .. } =
            flow.dispatch(&mut session, SettingsRequest::BeginLink)
        else {
            panic!("authorization")
        };
        flow.dispatch(
            &mut session,
            SettingsRequest::Password {
                request,
                password: "pw".to_owned().into(),
            },
        );
        let Command::NativeSettings { view, request, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        let mut snapshot = session.state.snapshot.clone();
        snapshot.link = Some(im_core::client::LinkView {
            code: Some("secret".to_owned().into()),
            request: None,
            expires_at: 1000,
        });
        events
            .send(Event::NativeSettings {
                view,
                request,
                result: Ok(SettingsApplied {
                    snapshot: snapshot.clone(),
                    code: Some("secret".to_owned().into()),
                    bridges: None,
                    appearance: None,
                }),
            })
            .unwrap();
        session.tick();
        assert_eq!(
            flow.link_code(&session, 1).as_deref().map(String::as_str),
            Some("secret")
        );
        flow.dispatch(&mut session, SettingsRequest::CodeWarning(false));
        let Command::NativeSettings { view, request, .. } =
            commands.try_recv().unwrap()
        else {
            panic!("command")
        };
        events
            .send(Event::NativeSettings {
                view,
                request,
                result: Ok(SettingsApplied {
                    snapshot,
                    code: None,
                    bridges: None,
                    appearance: None,
                }),
            })
            .unwrap();
        session.tick();
        assert_eq!(
            flow.link_code(&session, 1).as_deref().map(String::as_str),
            Some("secret")
        );
        assert!(flow.link_code(&session, 1000).is_none());
    }

    #[test]
    fn settings_confirmation_rejects_a_replaced_request() {
        let (mut session, commands, _events) = session();
        session.state.snapshot.link = Some(im_core::client::LinkView {
            code: None,
            request: Some(("old".into(), "one two".into())),
            expires_at: u64::MAX,
        });
        let mut flow = SettingsFlow::open(&mut session).unwrap();
        let expected =
            flow.snapshot(&session, 0).unwrap().confirmation.unwrap();
        session.state.snapshot.link.as_mut().unwrap().request =
            Some(("new".into(), "three four".into()));
        assert!(matches!(
            flow.dispatch(
                &mut session,
                SettingsRequest::ConfirmLink { expected, accept: true }
            ),
            SettingsReply::Rejected(_)
        ));
        assert!(commands.try_recv().is_err());
    }
}
