use crate::action::Action;
use crate::state::{AppState, Phase};
use crate::worker::{self, Command, Event};
use anyhow::Result;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};

/// Connects state to the worker, with ordered commands that wait while
/// the worker channel is full. A later GUI uses this type too.
pub struct Session {
    pub state: AppState,
    commands: SyncSender<Command>,
    events: Receiver<Event>,
    outbox: VecDeque<Command>,
}

impl Session {
    pub fn new(path: PathBuf, debug: bool) -> Result<Self> {
        let first = !path.try_exists()?;
        let (commands, events) = worker::spawn()?;
        Ok(Self {
            state: AppState::new(first, path, debug),
            commands,
            events,
            outbox: VecDeque::new(),
        })
    }

    pub fn perform(&mut self, action: Action) {
        self.outbox.extend(self.state.dispatch(action));
        self.flush();
    }

    /// Applies new events and sends waiting commands. Returns true when
    /// an event changed the state, so that a view can redraw only then.
    pub fn tick(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            self.state.apply(event);
            changed = true;
        }
        while let Some(command) = self.state.take_draft_command() {
            self.outbox.push_back(command);
        }
        self.flush();
        let waiting = self.outbox.len();
        if let Some(debug) = self.state.debug.as_mut() {
            debug.queue = waiting;
        }
        changed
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
                    self.state.phase = Phase::Stopped;
                    return;
                }
            }
        }
    }
}
