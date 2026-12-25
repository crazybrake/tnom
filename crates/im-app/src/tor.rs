//! The Tor of the worker: made at the first dial to an onion server,
//! with the folders and the bridges of the open profile.
use anyhow::Result;
use im_core::{client::Bridges, mailbox::TorNotReady};
use im_net::{OnionDialer, TorDirs, TorStatus};
use std::{
    collections::VecDeque,
    net::TcpStream,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime},
};

/// A Tor with no bridge that makes no progress for this long goes to
/// Snowflake: the network most likely blocks Tor.
pub(crate) const FALLBACK_AFTER: Duration = Duration::from_secs(20);

/// The wall clock goes on in a sleep of the computer and the monotonic
/// clock stops: a gap of this length between them is a sleep.
pub(crate) const SLEPT_AFTER: Duration = Duration::from_secs(30);

/// Finds a sleep of the computer by the gap between the wall clock and
/// the monotonic clock since the last look.
pub(crate) struct SleepWatch {
    monotonic: Instant,
    wall: SystemTime,
}

impl SleepWatch {
    pub(crate) fn new() -> Self {
        Self { monotonic: Instant::now(), wall: SystemTime::now() }
    }

    /// True if the computer slept since the last look.
    pub(crate) fn woke(
        &mut self,
        monotonic: Instant,
        wall: SystemTime,
    ) -> bool {
        let still = monotonic.saturating_duration_since(self.monotonic);
        let passed = wall.duration_since(self.wall).unwrap_or_default();
        self.monotonic = monotonic;
        self.wall = wall;
        passed.saturating_sub(still) >= SLEPT_AFTER
    }
}

/// Makes a Tor for the folders and the bridges of a profile.
pub(crate) type TorFactory = Arc<
    dyn Fn(TorDirs, Bridges) -> Result<Arc<dyn OnionDialer>> + Send + Sync,
>;

pub(crate) struct Tor {
    factory: TorFactory,
    state: Mutex<State>,
    /// Choices that the screens applied before the worker reads their
    /// command, in the order of the commands. A lock of its own: a stop
    /// of Tor holds `state` for seconds, and the screens must not wait.
    ahead: Mutex<VecDeque<Bridges>>,
    pub(crate) automatic_fallback: std::sync::atomic::AtomicBool,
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
    /// The network is paused: no dial makes a Tor.
    paused: bool,
    /// The best progress of the Tor with no bridge, and since when.
    progress: Option<(u8, Instant)>,
}

impl State {
    fn stop(&mut self) {
        if let Some(dialer) = self.dialer.take() {
            dialer.stop();
        }
        self.failure = None;
        self.progress = None;
    }
}

impl Tor {
    pub(crate) fn new(factory: TorFactory) -> Arc<Self> {
        Arc::new(Self {
            factory,
            state: Mutex::default(),
            ahead: Mutex::default(),
            automatic_fallback: std::sync::atomic::AtomicBool::new(true),
        })
    }

    fn ahead(&self) -> MutexGuard<'_, VecDeque<Bridges>> {
        self.ahead.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    /// The screens apply this choice now, before the worker reads its
    /// command: the worker must not restart Tor for it a second time.
    pub(crate) fn expect(&self, bridges: Bridges) {
        self.ahead().push_back(bridges);
    }

    /// The command of a choice that the screens applied before: true
    /// once for each `expect` of the same bridges.
    pub(crate) fn applied_ahead(&self, bridges: &Bridges) -> bool {
        let mut ahead = self.ahead();
        if ahead.front() == Some(bridges) {
            ahead.pop_front();
            return true;
        }
        false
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

    /// The computer woke: Arti keeps its channels and circuits from
    /// before the sleep, which the relays closed, and each stream on them
    /// waits until its timeout, for hours. A running Tor stops, and the
    /// next dial makes a new one with the same bridges. True if a Tor
    /// ran.
    pub(crate) fn restart(&self) -> bool {
        let mut state = self.state();
        if state.dialer.is_none() {
            return false;
        }
        state.stop();
        true
    }

    /// The app went to the background: a running Tor stops, and none
    /// starts before `resume`. A bootstrap goes on without a dial, so a
    /// canceled dial alone does not end it.
    pub(crate) fn pause(&self) {
        let mut state = self.state();
        state.paused = true;
        state.stop();
    }

    /// The app is back: a Tor from before stops, and the next dial makes
    /// a new one with the same bridges.
    pub(crate) fn resume(&self) {
        self.state().paused = false;
        self.restart();
    }

    /// The profile closed: Tor stops and forgets it.
    pub(crate) fn close(&self) {
        let mut state = self.state();
        state.stop();
        *state = State::default();
    }

    /// A Tor with no bridge that made no progress for `FALLBACK_AFTER`
    /// goes to Snowflake, and the profile keeps it. The new bridges are
    /// returned for the screens.
    pub(crate) fn fallback(&self, now: Instant) -> Option<Bridges> {
        if !self
            .automatic_fallback
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return None;
        }
        let mut state = self.state();
        let progress = match (&state.dialer, &state.bridges) {
            (Some(dialer), Bridges::Off) => dialer.status(),
            _ => return None,
        };
        let best = match progress {
            TorStatus::Ready | TorStatus::Off => {
                state.progress = None;
                return None;
            }
            TorStatus::Connecting(p) => Some(p),
            TorStatus::Failed(_) => None,
        };
        match (state.progress, best) {
            (None, p) => state.progress = Some((p.unwrap_or(0), now)),
            (Some((old, _)), Some(p)) if p > old => {
                state.progress = Some((p, now));
            }
            (Some((_, since)), _)
                if now.saturating_duration_since(since)
                    >= FALLBACK_AFTER =>
            {
                state.stop();
                state.bridges = Bridges::Snowflake;
                state.unsaved = Some(Bridges::Snowflake);
                return Some(Bridges::Snowflake);
            }
            _ => {}
        }
        None
    }

    /// The Tor of the dial is still the current one, or no other one may
    /// take its place now.
    fn current(&self, dialer: &Arc<dyn OnionDialer>) -> bool {
        let state = self.state();
        state.paused
            || state
                .dialer
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(now, dialer))
    }

    fn dialer(&self) -> Result<Arc<dyn OnionDialer>> {
        let mut state = self.state();
        if let Some(dialer) = &state.dialer {
            return Ok(dialer.clone());
        }
        if state.paused {
            return Err(anyhow::Error::new(TorNotReady));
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
        loop {
            let dialer = self.dialer()?;
            let result = dialer.dial(host, port, deadline, isolation);
            // a fallback to Snowflake stopped this Tor: the dial goes on
            // through the new one in the time left
            match result {
                Err(error)
                    if error.is::<TorNotReady>()
                        && !self.current(&dialer)
                        && Instant::now() < deadline => {}
                result => return result,
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::time::Duration;

    /// A Tor of the tests: its progress is set by the test, and a dial
    /// fails as not ready.
    struct Stalled(Arc<AtomicU8>);

    impl OnionDialer for Stalled {
        fn dial(
            &self,
            _: &str,
            _: u16,
            _: Instant,
            _: &str,
        ) -> Result<TcpStream> {
            Err(anyhow::Error::new(TorNotReady))
        }

        fn status(&self) -> TorStatus {
            match self.0.load(Ordering::SeqCst) {
                100 => TorStatus::Ready,
                p => TorStatus::Connecting(p),
            }
        }
    }

    fn tor(made: &Arc<Mutex<Vec<Bridges>>>) -> (Arc<Tor>, Arc<AtomicU8>) {
        let progress = Arc::new(AtomicU8::new(5));
        let shared = progress.clone();
        let made = made.clone();
        let tor = Tor::new(Arc::new(move |_, bridges| {
            made.lock().unwrap().push(bridges);
            Ok(Arc::new(Stalled(shared.clone())) as Arc<dyn OnionDialer>)
        }));
        let dirs = TorDirs { state: "s".into(), cache: "c".into() };
        tor.open(dirs, Bridges::Off);
        (tor, progress)
    }

    fn dial(tor: &Tor) {
        let soon = Instant::now() + Duration::from_millis(10);
        let _ = tor.dial("x.onion", 443, soon, "x");
    }

    #[test]
    fn a_stalled_direct_tor_falls_back_to_snowflake() {
        let made = Arc::default();
        let (tor, _) = tor(&made);
        assert_eq!(tor.fallback(Instant::now()), None, "no Tor yet");
        dial(&tor);
        let start = Instant::now();
        assert_eq!(tor.fallback(start), None);
        assert_eq!(tor.fallback(start + FALLBACK_AFTER / 2), None);
        assert_eq!(
            tor.fallback(start + FALLBACK_AFTER),
            Some(Bridges::Snowflake)
        );
        assert_eq!(tor.take_unsaved(), Some(Bridges::Snowflake));
        dial(&tor);
        assert_eq!(
            *made.lock().unwrap(),
            [Bridges::Off, Bridges::Snowflake]
        );
        let later = start + FALLBACK_AFTER * 3;
        assert_eq!(tor.fallback(later), None, "only from no bridge");
    }

    #[test]
    fn disabled_bridge_fallback_keeps_direct_tor_after_a_stall() {
        let made = Arc::default();
        let (tor, _) = tor(&made);
        tor.automatic_fallback
            .store(false, std::sync::atomic::Ordering::Relaxed);
        dial(&tor);
        let start = Instant::now();
        assert_eq!(tor.fallback(start), None);
        assert_eq!(tor.fallback(start + FALLBACK_AFTER * 3), None);
        assert_eq!(tor.take_unsaved(), None);
        dial(&tor);
        assert_eq!(*made.lock().unwrap(), [Bridges::Off]);
    }

    #[test]
    fn a_direct_tor_that_moves_or_is_ready_stays() {
        let made = Arc::default();
        let (tor, progress) = tor(&made);
        dial(&tor);
        let start = Instant::now();
        assert_eq!(tor.fallback(start), None);
        progress.store(40, Ordering::SeqCst);
        let moved = start + FALLBACK_AFTER - Duration::from_secs(1);
        assert_eq!(tor.fallback(moved), None);
        assert_eq!(tor.fallback(moved + FALLBACK_AFTER / 2), None);
        progress.store(100, Ordering::SeqCst);
        assert_eq!(tor.fallback(moved + FALLBACK_AFTER * 2), None);
        assert_eq!(*made.lock().unwrap(), [Bridges::Off]);
    }
    #[test]
    fn a_wake_restarts_a_running_tor_with_its_bridges() {
        let made = Arc::default();
        let (tor, _) = tor(&made);
        assert!(!tor.restart(), "no Tor runs yet");
        dial(&tor);
        assert!(tor.restart());
        assert_eq!(tor.status(), TorStatus::Off);
        assert_eq!(tor.take_unsaved(), None, "the choice did not change");
        dial(&tor);
        assert_eq!(*made.lock().unwrap(), [Bridges::Off, Bridges::Off]);
    }

    #[test]
    fn a_gap_of_the_wall_clock_is_a_sleep() {
        let mut watch = SleepWatch::new();
        let (start, wall) = (watch.monotonic, watch.wall);
        let tick = Duration::from_millis(250);
        assert!(!watch.woke(start + tick, wall + tick));
        // a long busy wait moves both clocks
        let busy = SLEPT_AFTER * 2;
        assert!(!watch.woke(start + tick + busy, wall + tick + busy));
        // a sleep moves only the wall clock
        let after = wall + tick + busy + SLEPT_AFTER + tick;
        assert!(watch.woke(start + tick * 2 + busy, after));
        // a wall clock set back is no sleep
        assert!(!watch.woke(start + tick * 3 + busy, wall));
    }
}
