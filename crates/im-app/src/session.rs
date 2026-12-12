use crate::action::Action;
use crate::state::{AppState, Phase};
use crate::view::ViewId;
use crate::worker::{self, Command, Event, TorChoice};
use anyhow::Result;
use im_core::client::check_bridges;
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
}

impl Session {
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        let first = !path.try_exists()?;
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
        })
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
                    self.state.apply(event);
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
        if active {
            self.cancellation.reset();
        } else {
            self.cancellation.cancel();
        }
        self.collect_writes();
        self.outbox.push_back(Command::NetworkActive(active));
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
        if matches!(self.state.phase, Phase::Stopped) {
            return false;
        }
        self.state.phase = Phase::Stopped;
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
            Command::NetworkActive(false)
        ));
        session.set_network_active(true);
        assert!(matches!(
            incoming.try_recv().unwrap(),
            Command::NetworkActive(true)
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
