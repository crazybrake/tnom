//! The Tor of the worker: made at the first dial to an onion server,
//! with the folders and the bridges of the open profile.
use anyhow::Result;
use im_core::{client::Bridges, mailbox::TorNotReady};
use im_net::{OnionDialer, TorStatus};
use im_tor::TorDirs;
use std::{
    net::TcpStream,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

/// Makes a Tor for the folders and the bridges of a profile.
pub(crate) type TorFactory = Arc<
    dyn Fn(TorDirs, Bridges) -> Result<Arc<dyn OnionDialer>> + Send + Sync,
>;

pub(crate) struct Tor {
    factory: TorFactory,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The Tor folders of the open profile; none while no profile is
    /// open.
    dirs: Option<TorDirs>,
    bridges: Bridges,
    /// Bridges that the person chose and the profile does not hold yet.
    unsaved: Option<Bridges>,
    dialer: Option<Arc<dyn OnionDialer>>,
    /// Why the last Tor could not be made.
    failure: Option<String>,
}

impl State {
    fn stop(&mut self) {
        if let Some(dialer) = self.dialer.take() {
            dialer.stop();
        }
        self.failure = None;
    }
}

impl Tor {
    pub(crate) fn new(factory: TorFactory) -> Arc<Self> {
        Arc::new(Self { factory, state: Mutex::default() })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    /// The person chose bridges: a running Tor stops, and the next dial
    /// makes one with these bridges.
    pub(crate) fn choose(&self, bridges: Bridges) {
        let mut state = self.state();
        state.stop();
        state.bridges = bridges.clone();
        state.unsaved = Some(bridges);
    }

    /// A profile opened: its folders, and the bridges that it holds,
    /// unless the person chose others before.
    pub(crate) fn open(&self, dirs: TorDirs, stored: Bridges) {
        let mut state = self.state();
        state.stop();
        state.dirs = Some(dirs);
        if state.unsaved.is_none() {
            state.bridges = stored;
        }
    }

    /// The bridges that the profile must keep now.
    pub(crate) fn take_unsaved(&self) -> Option<Bridges> {
        self.state().unsaved.take()
    }

    /// The profile closed: Tor stops and forgets it.
    pub(crate) fn close(&self) {
        let mut state = self.state();
        state.stop();
        *state = State::default();
    }

    fn dialer(&self) -> Result<Arc<dyn OnionDialer>> {
        let mut state = self.state();
        if let Some(dialer) = &state.dialer {
            return Ok(dialer.clone());
        }
        let dirs = state
            .dirs
            .clone()
            .ok_or_else(|| anyhow::Error::new(TorNotReady))?;
        match (self.factory)(dirs, state.bridges.clone()) {
            Ok(dialer) => {
                state.dialer = Some(dialer.clone());
                Ok(dialer)
            }
            Err(error) => {
                let reason = format!("{error:#}");
                state.failure = Some(reason.clone());
                Err(anyhow::Error::new(TorNotReady).context(reason))
            }
        }
    }
}

impl OnionDialer for Tor {
    fn dial(
        &self,
        host: &str,
        port: u16,
        deadline: Instant,
        isolation: &str,
    ) -> Result<TcpStream> {
        // the lock is not held for the dial: it may take a minute
        self.dialer()?.dial(host, port, deadline, isolation)
    }

    fn status(&self) -> TorStatus {
        let state = self.state();
        match (&state.dialer, &state.failure) {
            (Some(dialer), _) => dialer.status(),
            (None, Some(reason)) => TorStatus::Failed(reason.clone()),
            (None, None) => TorStatus::Off,
        }
    }

    fn stop(&self) {
        self.state().stop();
    }
}
