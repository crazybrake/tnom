use crate::action::Action;
use crate::state::{AppState, Phase};
use crate::view::ViewId;
use crate::worker::{self, Command, Event, TorChoice};
use anyhow::Result;
use im_core::client::check_bridges;
use im_core::vault::{profile_exists, NotAProfile};
use im_net::Cancellation;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError};

/// Connects state to the worker, with ordered commands that wait while
/// the worker channel is full. A later GUI uses this type too.
pub struct Session {
    pub state: AppState,
    commands: SyncSender<Command>,
    cancellation: Cancellation,
    events: Receiver<Event>,
    outbox: VecDeque<Command>,
    tor: TorChoice,
    worker_lost: bool,
    locking: bool,
    interface_active: bool,
    network_active: bool,
    network_generation: u64,
    awaiting_resume: Option<u64>,
}

impl Session {
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        // the unlock names the reason when the folder is of another use
        let first = match profile_exists(&path) {
            Err(error) if error.is::<NotAProfile>() => false,
            exists => !exists?,
        };
        let cancellation = Cancellation::default();
        let (commands, events, tor) =
            worker::spawn_cancellable(cancellation.clone())?;
        Ok(Self {
            state: AppState::new(first, path, debug),
            commands,
            cancellation,
            events,
            outbox: VecDeque::new(),
            tor,
            worker_lost: false,
            locking: false,
            interface_active: true,
            network_active: true,
            network_generation: 0,
            awaiting_resume: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn test_with_worker(
        path: PathBuf,
        commands: SyncSender<Command>,
        events: Receiver<Event>,
        tor: TorChoice,
        cancellation: Cancellation,
    ) -> Self {
        Self {
            state: AppState::new(false, path, false),
            commands,
            cancellation,
            events,
            outbox: VecDeque::new(),
            tor,
            worker_lost: false,
            locking: false,
            interface_active: true,
            network_active: true,
            network_generation: 0,
            awaiting_resume: None,
        }
    }

    pub fn perform(&mut self, action: Action) {
        self.perform_in(ViewId::MAIN, action);
    }

    /// Performs an action in the view of one window.
    pub fn perform_in(&mut self, view: ViewId, action: Action) {
        if self.locking
            || (!self.interface_active
                && matches!(action, Action::MarkRead))
        {
            return;
        }
        for command in self.state.dispatch_in(view, action) {
            self.choose_tor_now(&command);
            self.outbox.push_back(command);
        }
        self.flush();
    }

    /// A choice of bridges restarts Tor at once: the worker reads the
    /// command only after its pass, and a pass that waits for a Tor that
    /// does not work takes minutes. The screens show the choice at once.
    /// The worker checks the choice again and saves it.
    fn choose_tor_now(&mut self, command: &Command) {
        let Command::SetBridges(bridges) = command else {
            return;
        };
        if check_bridges(bridges).is_err() {
            return;
        }
        self.tor.choose(bridges.clone());
        self.state.apply(Event::Bridges(bridges.clone()));
    }

    pub(crate) fn submit_settings(
        &mut self,
        view: ViewId,
        request: u64,
        operation: crate::native_settings::SettingsOperation,
    ) -> bool {
        let bridges = matches!(
            &operation,
            crate::native_settings::SettingsOperation::Bridges(_)
        );
        if self.locking
            || !matches!(self.state.phase, Phase::Open)
            || self.state.view_of(view).is_none()
            || (!bridges && self.state.settings_pending.is_some())
        {
            return false;
        }
        if let crate::native_settings::SettingsOperation::Bridges(
            bridges,
        ) = &operation
        {
            self.choose_tor_now(&Command::SetBridges(bridges.clone()));
            self.state.settings_bridges_pending = Some((view, request));
            if let Some(view) = self.state.view_mut_of(view) {
                view.settings_bridge_error = None;
            }
        } else {
            self.state.settings_pending = Some((view, request));
            if let crate::native_settings::SettingsOperation::Background(
                color,
            ) = &operation
            {
                self.state.preview_settings_background(*color);
            }
        }
        self.outbox.push_back(Command::NativeSettings {
            view,
            request,
            operation,
        });
        self.flush();
        true
    }

    /// Native iOS bridge switches stay off until explicitly enabled.
    /// Other clients keep automatic fallback unless they opt out.
    pub fn set_automatic_tor_bridges(&mut self, enabled: bool) {
        self.tor.automatic_bridges(enabled);
    }

    /// Save a phone navigation step before the profile can be closed.
    pub fn set_main_chat_visible(&mut self, visible: bool) {
        if self.locking {
            return;
        }
        self.state.set_main_chat_visible(visible);
        self.collect_writes();
        self.flush();
    }

    /// Applies new events and sends waiting commands. Returns true when
    /// an event changed the state, so that a view can redraw only then.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(event) => {
                    if self.locking {
                        if matches!(event, Event::Locked) {
                            self.locking = false;
                            changed = true;
                        }
                        continue;
                    }
                    if let Event::NetworkResumed(generation) = &event {
                        if self.awaiting_resume == Some(*generation) {
                            self.awaiting_resume = None;
                            changed = true;
                        }
                        continue;
                    }
                    if (!self.network_active
                        || self.awaiting_resume.is_some())
                        && matches!(event, Event::Connecting(true))
                    {
                        continue;
                    }
                    let stale_health = self.awaiting_resume.is_some()
                        && matches!(event, Event::Update(..));
                    let pending = self.state.connection_pending;
                    self.state.apply(event);
                    if stale_health {
                        self.state.connection_pending = pending;
                    }
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    changed |= self.lose_worker();
                    break;
                }
            }
        }
        self.collect_writes();
        self.flush();
        let waiting = self.outbox.len();
        if let Some(debug) = self.state.debug.as_mut() {
            debug.queue = waiting;
        }
        changed
    }

    fn collect_writes(&mut self) {
        while let Some(command) = self.state.take_draft_command() {
            self.outbox.push_back(command);
        }
        if let Some(command) = self.state.take_last_chat_command() {
            self.outbox.push_back(command);
        }
    }

    /// Hides data and cancels network work before queued writes finish.
    /// Poll until `is_locking` is false before accepting another unlock.
    pub fn lock(&mut self) {
        if self.locking || self.worker_lost {
            return;
        }
        self.collect_writes();
        self.outbox.push_back(Command::Lock);
        self.locking = true;
        self.awaiting_resume = None;
        // The next unlock starts with an active network, so a pause must
        // not outlive the lock.
        if !self.network_active {
            self.tor.resume();
        }
        self.network_active = true;
        self.cancellation.cancel();
        self.state.apply(Event::Locked);
        self.flush();
    }

    /// A hidden retained interface must not acknowledge incoming text.
    pub fn set_interface_active(&mut self, active: bool) {
        self.interface_active = active;
    }

    /// Pause network waits without erasing the open profile. Resets
    /// happen on this thread, so a newer pause wins over queued resumes.
    pub fn set_network_active(&mut self, active: bool) {
        if self.locking || self.worker_lost {
            return;
        }
        if active != self.network_active {
            self.network_generation =
                self.network_generation.wrapping_add(1);
            // Tor follows the network in each phase: a pause with no
            // resume after it would keep Tor off.
            if active {
                self.tor.resume();
            } else {
                self.tor.pause();
            }
            if active && matches!(self.state.phase, Phase::Open) {
                self.state.connection_pending = true;
                self.awaiting_resume = Some(self.network_generation);
            }
        }
        self.network_active = active;
        if active {
            self.cancellation.reset();
        } else {
            self.awaiting_resume = None;
            self.state.connecting = false;
            self.state.connection_pending = false;
            self.cancellation.cancel();
        }
        self.collect_writes();
        self.outbox.push_back(Command::NetworkActive(
            active,
            self.network_generation,
        ));
        self.flush();
    }

    pub fn is_locking(&self) -> bool {
        self.locking
    }

    /// True when the worker ended with no normal stop.
    pub fn worker_lost(&self) -> bool {
        self.worker_lost
    }

    fn lose_worker(&mut self) -> bool {
        self.locking = false;
        self.awaiting_resume = None;
        if matches!(self.state.phase, Phase::Stopped) {
            return false;
        }
        self.state.apply(Event::Stopped);
        self.worker_lost = true;
        true
    }

    fn flush(&mut self) {
        while let Some(command) = self.outbox.pop_front() {
            match self.commands.try_send(command) {
                Ok(()) => {}
                Err(TrySendError::Full(command)) => {
                    self.outbox.push_front(command);
                    return;
                }
                Err(TrySendError::Disconnected(_)) => {
                    self.lose_worker();
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_core::client::Bridges;
    use std::sync::mpsc;

    fn with_channels(
        events: Receiver<Event>,
    ) -> (Session, Receiver<Command>) {
        let (commands, incoming) = mpsc::sync_channel(4);
        let session = Session {
            state: AppState::new(false, PathBuf::from("/p"), false),
            commands,
            cancellation: Cancellation::default(),
            events,
            outbox: VecDeque::new(),
            tor: TorChoice::none(),
            worker_lost: false,
            locking: false,
            interface_active: true,
            network_active: true,
            network_generation: 0,
            awaiting_resume: None,
        };
        (session, incoming)
    }

    #[test]
    fn a_tor_choice_shows_before_the_worker_answers() {
        let (_sender, events) = mpsc::sync_channel(4);
        let (mut session, incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.perform(Action::SetBridges(Bridges::Snowflake));
        assert_eq!(session.state.bridges, Bridges::Snowflake);
        assert!(matches!(
            incoming.try_recv().unwrap(),
            Command::SetBridges(Bridges::Snowflake)
        ));
        // a choice that the worker refuses does not show
        session.perform(Action::SetBridges(Bridges::Lines(Vec::new())));
        assert_eq!(session.state.bridges, Bridges::Snowflake);
    }

    #[test]
    fn late_pre_pause_health_cannot_confirm_the_resumed_connection() {
        let (sender, events) = mpsc::sync_channel(4);
        let (mut session, _incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.state.online = Some(true);
        session.set_network_active(false);
        session.set_network_active(true);
        sender
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.tick();
        assert!(session.state.connection_pending);
        session.set_network_active(false);
        session.set_network_active(true);
        let generation = session.network_generation;
        sender.send(Event::NetworkResumed(generation - 2)).unwrap();
        sender
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.tick();
        assert!(session.state.connection_pending);
        sender.send(Event::NetworkResumed(generation)).unwrap();
        sender.send(Event::Connecting(true)).unwrap();
        session.tick();
        assert!(session.state.connecting);
        sender.send(Event::Connecting(false)).unwrap();
        sender
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.tick();
        assert!(!session.state.connection_pending);
    }

    #[test]
    fn resume_does_not_confirm_health_from_before_the_pause() {
        let (sender, events) = mpsc::sync_channel(4);
        let (mut session, _incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.set_network_active(false);
        sender
            .send(Event::Update(session.state.snapshot.clone(), true))
            .unwrap();
        session.set_network_active(true);
        session.tick();
        assert!(session.state.connection_pending);
    }

    #[test]
    fn resume_marks_old_online_state_unconfirmed_before_worker_reply() {
        let (sender, events) = mpsc::sync_channel(4);
        let (mut session, _incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.state.online = Some(true);
        session.set_network_active(false);
        session.set_network_active(true);
        assert!(session.state.connection_pending);
        assert!(!session.state.connecting);
        sender
            .send(Event::NetworkResumed(session.network_generation))
            .unwrap();
        sender.send(Event::Connecting(true)).unwrap();
        session.tick();
        assert!(session.state.connection_pending);
        assert!(session.state.connecting);
        let snapshot = session.state.snapshot.clone();
        sender.send(Event::Update(snapshot, true)).unwrap();
        session.tick();
        assert!(!session.state.connection_pending);
    }

    #[test]
    fn connection_attempts_clear_on_pause_lock_and_worker_loss() {
        let (sender, events) = mpsc::sync_channel(4);
        let (mut session, _incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.state.apply(Event::Connecting(true));
        assert!(session.state.connecting);
        session.set_network_active(false);
        assert!(!session.state.connecting);
        sender.send(Event::Connecting(true)).unwrap();
        session.tick();
        assert!(!session.state.connecting);
        session.set_network_active(true);
        sender
            .send(Event::NetworkResumed(session.network_generation))
            .unwrap();
        sender.send(Event::Connecting(true)).unwrap();
        session.tick();
        assert!(session.state.connecting);
        sender.send(Event::Connecting(false)).unwrap();
        session.tick();
        assert!(!session.state.connecting);
        session.state.apply(Event::Connecting(true));
        drop(sender);
        session.tick();
        assert!(!session.state.connecting);

        let (_sender, events) = mpsc::sync_channel(4);
        let (mut session, _incoming) = with_channels(events);
        session.state.apply(Event::Connecting(true));
        session.lock();
        assert!(!session.state.connecting);
    }

    #[test]
    fn network_pause_keeps_the_profile_open() {
        let (_sender, events) = mpsc::sync_channel(4);
        let (mut session, incoming) = with_channels(events);
        session.state.phase = Phase::Open;
        session.set_network_active(false);
        assert!(session.cancellation.is_cancelled());
        assert!(matches!(session.state.phase, Phase::Open));
        assert!(!session.is_locking());
        assert!(matches!(
            incoming.try_recv().unwrap(),
            Command::NetworkActive(false, 1)
        ));
        session.set_network_active(true);
        assert!(matches!(
            incoming.try_recv().unwrap(),
            Command::NetworkActive(true, 2)
        ));
        assert!(matches!(session.state.phase, Phase::Open));
    }

    #[test]
    fn a_lost_worker_stops_the_session_at_the_next_tick() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let (mut session, _incoming) = with_channels(receiver);
        drop(sender);
        assert!(session.tick());
        assert!(matches!(session.state.phase, Phase::Stopped));
        assert!(session.worker_lost());
    }

    #[test]
    fn a_normal_stop_is_not_a_lost_worker() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let (mut session, _incoming) = with_channels(receiver);
        sender.send(Event::Stopped).unwrap();
        drop(sender);
        session.tick();
        assert!(matches!(session.state.phase, Phase::Stopped));
        assert!(!session.worker_lost());
    }

    #[test]
    fn lock_hides_content_and_ignores_events_until_acknowledged() {
        let (sender, receiver) = mpsc::sync_channel(4);
        let (mut session, incoming) = with_channels(receiver);
        session.state.phase = Phase::Open;
        session.state.snapshot.own_label = "private".into();
        let old = session.state.snapshot.clone();
        session.lock();
        assert!(session.is_locking());
        assert!(matches!(incoming.recv().unwrap(), Command::Lock));
        assert!(session.state.snapshot.own_label.is_empty());
        sender.send(Event::Ready(old)).unwrap();
        session.tick();
        assert!(matches!(session.state.phase, Phase::Locked { .. }));
        assert!(session.state.snapshot.own_label.is_empty());
        sender.send(Event::Locked).unwrap();
        session.tick();
        assert!(!session.is_locking());
        session.perform(Action::Unlock {
            password: "test".to_owned().into(),
            setup: None,
        });
        assert!(matches!(
            incoming.recv().unwrap(),
            Command::Unlock { .. }
        ));
    }

    #[test]
    fn returning_to_the_phone_list_clears_the_saved_chat_before_lock() {
        let (_sender, receiver) = mpsc::sync_channel(4);
        let (mut session, incoming) = with_channels(receiver);
        session.state.phase = Phase::Open;
        session.state.view_mut().active = Some("chat".into());

        session.set_main_chat_visible(true);
        assert!(matches!(incoming.recv().unwrap(),
            Command::LastChat(Some(id)) if id == "chat"));
        session.set_main_chat_visible(false);
        assert!(matches!(
            incoming.recv().unwrap(),
            Command::LastChat(None)
        ));
        session.tick();
        assert!(incoming.try_recv().is_err());

        session.set_main_chat_visible(true);
        assert!(matches!(incoming.recv().unwrap(),
            Command::LastChat(Some(id)) if id == "chat"));
        session.set_main_chat_visible(false);
        session.lock();
        assert!(matches!(
            incoming.recv().unwrap(),
            Command::LastChat(None)
        ));
        assert!(matches!(incoming.recv().unwrap(), Command::Lock));
    }

    #[test]
    fn lock_flushes_pending_drafts_before_closing_the_vault() {
        let (_sender, receiver) = mpsc::sync_channel(4);
        let (mut session, incoming) = with_channels(receiver);
        session.state.phase = Phase::Open;
        session.state.view_mut().active = Some("chat".into());
        session.perform(Action::EditDraft("draft".to_owned().into()));
        session.lock();
        assert!(matches!(incoming.recv().unwrap(),
            Command::Draft(id, text)
                if id == "chat" && text.as_str() == "draft"));
        assert!(matches!(incoming.recv().unwrap(),
            Command::LastChat(Some(id)) if id == "chat"));
        assert!(matches!(incoming.recv().unwrap(), Command::Lock));
        session.lock();
        session.perform(Action::Contact(im_core::client::NewDirect {
            name: "Ann".into(),
            note: None,
        }));
        assert!(incoming.try_recv().is_err());
    }
}
