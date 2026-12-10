//! The watchers of a profile: one thread for each server that names
//! `watch-v1`. Each holds one `watch` on a connection of its own and
//! wakes the worker when a watched log has news, so the worker runs a
//! sync pass then and not each second.

use anyhow::Result;
use im_core::client::{GatewayId, WatchTarget};
use im_core::mailbox::Mailbox;
use im_wire::{Operation, Reply, WatchLog, MAX_WATCH_WAIT};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// The first pause after a lost watcher or an answer with no progress.
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
/// The longest pause: a server back after a restart hears from each
/// client within a few seconds.
const MAX_BACKOFF: Duration = Duration::from_secs(5);
/// An answer faster than this, with no move of the cursors, is no
/// progress: the log has news that a pass cannot take yet.
const QUICK: Duration = Duration::from_secs(1);

/// What a watcher tells the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    /// A watched log of this server has news: run a pass.
    News(GatewayId),
    /// The watch of this server failed (network, refused): run a pass,
    /// which refreshes the tokens, and connect again after a pause. The
    /// number names the watcher, so a late loss drops no newer one.
    Lost(GatewayId, u64),
}

/// A pause that doubles at each failure, from `FIRST_BACKOFF` up to
/// `MAX_BACKOFF`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Backoff(Duration);

impl Backoff {
    /// The next pause after one more failure.
    pub fn fail(&mut self) -> Duration {
        self.0 = next(self.0);
        jitter(self.0)
    }

    pub fn reset(&mut self) {
        self.0 = Duration::ZERO;
    }
}

struct Handle {
    id: u64,
    lists: Sender<Vec<WatchLog>>,
    stop: Arc<AtomicBool>,
}

/// The watchers of one profile.
pub struct Watchers {
    threads: HashMap<GatewayId, Handle>,
    retry: HashMap<GatewayId, (Instant, Duration)>,
    wakes: Sender<Wake>,
    woken: Receiver<Wake>,
    wait: u32,
    next: u64,
}

impl Watchers {
    /// Watchers whose `watch` waits `wait` seconds (at most 60).
    pub fn new(wait: u32) -> Self {
        let (wakes, woken) = mpsc::channel();
        Self {
            threads: HashMap::new(),
            retry: HashMap::new(),
            wakes,
            woken,
            wait: wait.min(MAX_WATCH_WAIT),
            next: 0,
        }
    }

    /// The wakes of the watchers.
    pub fn wakes(&self) -> &Receiver<Wake> {
        &self.woken
    }

    /// Gives each watcher its new list, starts a watcher for a new
    /// server (after its pause), and stops the ones of servers that are
    /// gone from the list.
    pub fn update(
        &mut self,
        targets: Vec<WatchTarget>,
        mut open: impl FnMut(GatewayId) -> Result<Box<dyn Mailbox>>,
    ) {
        let now = Instant::now();
        let wanted: Vec<GatewayId> =
            targets.iter().map(|target| target.gateway).collect();
        // a server gone from the list (down, or no logs) waits for no
        // watcher; the worker has its own pause for a down server
        self.retry.retain(|gateway, _| wanted.contains(gateway));
        self.threads.retain(|gateway, handle| {
            let keep = wanted.contains(gateway);
            if !keep {
                handle.stop.store(true, Ordering::Release);
            }
            keep
        });
        for target in targets {
            if let Some(handle) = self.threads.get(&target.gateway) {
                if handle.lists.send(target.logs.clone()).is_ok() {
                    continue;
                }
                self.threads.remove(&target.gateway);
            }
            let waiting = self
                .retry
                .get(&target.gateway)
                .is_some_and(|(at, _)| now < *at);
            if waiting {
                continue;
            }
            let Ok(mailbox) = open(target.gateway) else {
                self.lost(target.gateway);
                continue;
            };
            let (lists, list) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let _ = lists.send(target.logs);
            self.next += 1;
            let id = self.next;
            let (wakes, gateway, wait) =
                (self.wakes.clone(), target.gateway, self.wait);
            let flag = stop.clone();
            let spawned = thread::Builder::new()
                .name("watch".into())
                .spawn(move || {
                    let ids = (gateway, id);
                    watch(mailbox, ids, list, flag, wakes, wait)
                });
            if spawned.is_ok() {
                self.threads.insert(gateway, Handle { id, lists, stop });
            }
        }
    }

    /// Takes a wake of a watcher: news resets the pause of its server;
    /// a loss counts only for the watcher that runs now.
    pub fn handle(&mut self, wake: Wake) {
        match wake {
            Wake::News(gateway) => self.heard(gateway),
            Wake::Lost(gateway, id) => {
                let newer = self
                    .threads
                    .get(&gateway)
                    .is_some_and(|handle| handle.id != id);
                if !newer {
                    self.lost(gateway);
                }
            }
        }
    }

    /// A watcher of `gateway` ended: the next one waits a pause that
    /// doubles each time, up to `MAX_BACKOFF`.
    pub fn lost(&mut self, gateway: GatewayId) {
        if let Some(handle) = self.threads.remove(&gateway) {
            handle.stop.store(true, Ordering::Release);
        }
        let pause = self
            .retry
            .get(&gateway)
            .map_or(FIRST_BACKOFF, |(_, pause)| {
                (*pause * 2).min(MAX_BACKOFF)
            });
        self.retry
            .insert(gateway, (Instant::now() + jitter(pause), pause));
    }

    /// The watcher of `gateway` works: its next loss starts at the first
    /// pause again.
    pub fn heard(&mut self, gateway: GatewayId) {
        self.retry.remove(&gateway);
    }

    /// Stops each watcher; a stop waits at most one `watch`, in its own
    /// thread, not in the caller.
    pub fn stop(&mut self) {
        for (_, handle) in self.threads.drain() {
            handle.stop.store(true, Ordering::Release);
        }
    }

    /// A server lost its watcher and has no new one yet: the worker
    /// runs a pass each second meanwhile, and each pass gives `update`
    /// the chance to start the next watcher after its pause.
    pub fn retrying(&self) -> bool {
        self.retry
            .keys()
            .any(|gateway| !self.threads.contains_key(gateway))
    }

    /// The servers that have a watcher now.
    pub fn watched(&self) -> Vec<GatewayId> {
        self.threads.keys().copied().collect()
    }
}

impl Drop for Watchers {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The pause and a random part of up to a fifth of it, so that the
/// clients of a server that comes back do not all connect at once.
fn jitter(pause: Duration) -> Duration {
    let Ok(random) = im_core::vault::random_bytes::<4>() else {
        return pause;
    };
    let share =
        f64::from(u32::from_le_bytes(random)) / f64::from(u32::MAX);
    pause + pause.mul_f64(share / 5.0)
}

fn next(pause: Duration) -> Duration {
    if pause.is_zero() {
        FIRST_BACKOFF
    } else {
        (pause * 2).min(MAX_BACKOFF)
    }
}

// One watcher: a `watch`, a wake on news, then the next list of the
// worker. An answer at once with the same list is no progress, so the
// next `watch` waits a pause.
fn watch(
    mut mailbox: Box<dyn Mailbox>,
    (gateway, id): (GatewayId, u64),
    lists: Receiver<Vec<WatchLog>>,
    stop: Arc<AtomicBool>,
    wakes: Sender<Wake>,
    wait: u32,
) {
    let Ok(mut logs) = lists.recv() else { return };
    let mut pause = Duration::ZERO;
    let wait_for = Duration::from_secs(wait.into());
    loop {
        loop {
            match lists.try_recv() {
                Ok(newer) => logs = newer,
                Err(mpsc::TryRecvError::Empty) => break,
                // the worker dropped this watcher
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        if stop.load(Ordering::Acquire) {
            return;
        }
        let sent = Instant::now();
        mailbox
            .set_deadline(Some(sent + wait_for + Duration::from_secs(10)));
        let reply =
            mailbox.request(Operation::Watch { logs: logs.clone(), wait });
        match reply {
            Ok(Reply::Changed { logs: changed }) if changed.is_empty() => {
                pause = Duration::ZERO;
            }
            Ok(Reply::Changed { .. }) => {
                if wakes.send(Wake::News(gateway)).is_err() {
                    return;
                }
                match lists.recv_timeout(wait_for) {
                    Ok(newer) => {
                        let quick = sent.elapsed() < QUICK;
                        if quick && newer == logs {
                            pause = next(pause);
                            thread::sleep(pause);
                        } else {
                            pause = Duration::ZERO;
                        }
                        logs = newer;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            Ok(_) | Err(_) => {
                let _ = wakes.send(Wake::Lost(gateway, id));
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;
    use std::sync::Mutex;

    // A mailbox that gives its replies in order and counts the watches.
    struct Script {
        replies: Arc<Mutex<Vec<Result<Reply>>>>,
        count: Arc<Mutex<usize>>,
        pause: Duration,
    }

    impl Mailbox for Script {
        fn request(&mut self, _: Operation) -> Result<Reply> {
            *self.count.lock().unwrap() += 1;
            thread::sleep(self.pause);
            let mut replies = self.replies.lock().unwrap();
            if replies.is_empty() {
                thread::sleep(Duration::from_millis(50));
                return Ok(Reply::Changed { logs: Vec::new() });
            }
            replies.remove(0)
        }
    }

    fn target() -> WatchTarget {
        let entry = WatchLog {
            log: Fixed([1; 32]),
            read: Fixed([2; 32]),
            after: 3,
        };
        WatchTarget { gateway: 0, logs: vec![entry] }
    }

    fn changed() -> Result<Reply> {
        Ok(Reply::Changed { logs: vec![Fixed([1; 32])] })
    }

    #[test]
    fn news_wakes_the_worker() {
        let replies = Arc::new(Mutex::new(vec![changed()]));
        let count = Arc::new(Mutex::new(0));
        let mut watchers = Watchers::new(1);
        let script = Script { replies, count, pause: Duration::ZERO };
        let mut once = Some(Box::new(script) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        let wake = watchers.wakes().recv_timeout(Duration::from_secs(2));
        assert_eq!(wake, Ok(Wake::News(0)));
    }

    #[test]
    fn a_changed_log_that_does_not_move_backs_off() {
        let replies =
            Arc::new(Mutex::new(vec![changed(), changed(), changed()]));
        let count = Arc::new(Mutex::new(0));
        let mut watchers = Watchers::new(1);
        let script = Script {
            replies,
            count: count.clone(),
            pause: Duration::ZERO,
        };
        let mut once = Some(Box::new(script) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        // the worker gives the same list after each wake: no progress
        for _ in 0..2 {
            let wake =
                watchers.wakes().recv_timeout(Duration::from_secs(5));
            assert_eq!(wake, Ok(Wake::News(0)));
            watchers.update(vec![target()], |_| unreachable!());
        }
        let started = Instant::now();
        let wake = watchers.wakes().recv_timeout(Duration::from_secs(5));
        assert_eq!(wake, Ok(Wake::News(0)));
        // the third watch waited a pause of 2 s
        assert!(started.elapsed() >= Duration::from_millis(1500));
        assert_eq!(*count.lock().unwrap(), 3);
    }

    #[test]
    fn unauthorized_wakes_and_backs_off() {
        let refused = Err(anyhow::anyhow!("unauthorized"));
        let replies = Arc::new(Mutex::new(vec![refused]));
        let count = Arc::new(Mutex::new(0));
        let mut watchers = Watchers::new(1);
        let script = Script { replies, count, pause: Duration::ZERO };
        let mut once = Some(Box::new(script) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        let wake = watchers.wakes().recv_timeout(Duration::from_secs(2));
        assert!(matches!(wake, Ok(Wake::Lost(0, _))));
        watchers.lost(0);
        // no new watcher before the pause ends
        let mut opened = false;
        watchers.update(vec![target()], |_| {
            opened = true;
            Err(anyhow::anyhow!("no"))
        });
        assert!(!opened);
        assert!(watchers.watched().is_empty());
    }

    #[test]
    fn an_old_loss_does_not_drop_the_new_watcher() {
        let refused = Err(anyhow::anyhow!("connection reset"));
        let replies = Arc::new(Mutex::new(vec![refused]));
        let count = Arc::new(Mutex::new(0));
        let mut watchers = Watchers::new(1);
        let first = Script { replies, count, pause: Duration::ZERO };
        let mut once = Some(Box::new(first) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        let old = watchers.wakes().recv_timeout(Duration::from_secs(2));
        let old = old.unwrap();
        thread::sleep(Duration::from_millis(100));
        // a pass ended before the worker read the loss: a new watcher
        let replies = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(Mutex::new(0));
        let second = Script { replies, count, pause: Duration::ZERO };
        let mut once = Some(Box::new(second) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        watchers.handle(old);
        assert_eq!(watchers.watched(), vec![0]);
        assert!(!watchers.retrying());
    }

    #[test]
    fn a_server_gone_from_the_list_asks_for_no_pass() {
        let mut watchers = Watchers::new(1);
        watchers.lost(0);
        assert!(watchers.retrying());
        // the server is down: the worker lists no target for it
        watchers.update(Vec::new(), |_| unreachable!());
        assert!(!watchers.retrying());
    }

    #[test]
    fn a_backoff_doubles_up_to_five_seconds_and_resets() {
        let mut backoff = Backoff::default();
        let pauses: Vec<Duration> =
            (0..6).map(|_| backoff.fail()).collect();
        let bases = [1, 2, 4, 5, 5, 5].map(Duration::from_secs);
        for (pause, base) in pauses.iter().zip(bases) {
            assert!(
                (base..=base * 6 / 5).contains(pause),
                "{pause:?} is not in {base:?} and a fifth more"
            );
        }
        backoff.reset();
        let first = backoff.fail();
        assert!((FIRST_BACKOFF..=FIRST_BACKOFF * 6 / 5).contains(&first));
    }

    #[test]
    fn a_lost_watcher_waits_at_most_six_seconds() {
        let mut watchers = Watchers::new(1);
        let gateway: GatewayId = 1;
        for _ in 0..8 {
            watchers.lost(gateway);
        }
        let (at, pause) = watchers.retry[&gateway];
        assert!(pause <= Duration::from_secs(6), "{pause:?}");
        assert!(at <= Instant::now() + Duration::from_secs(6));
    }

    #[test]
    fn a_lost_watcher_asks_for_passes_until_it_runs_again() {
        let mut watchers = Watchers::new(1);
        assert!(!watchers.retrying());
        watchers.lost(0);
        assert!(watchers.retrying());
        // the first pause and a fifth of it at most
        thread::sleep(Duration::from_millis(1300));
        let replies = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(Mutex::new(0));
        let script = Script { replies, count, pause: Duration::ZERO };
        let mut once = Some(Box::new(script) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        assert!(!watchers.retrying());
    }

    #[test]
    fn the_watchers_stop_with_the_worker() {
        let replies = Arc::new(Mutex::new(Vec::new()));
        let count = Arc::new(Mutex::new(0));
        let mut watchers = Watchers::new(1);
        let script = Script {
            replies,
            count: count.clone(),
            pause: Duration::from_millis(100),
        };
        let mut once = Some(Box::new(script) as Box<dyn Mailbox>);
        watchers.update(vec![target()], |_| Ok(once.take().unwrap()));
        thread::sleep(Duration::from_millis(300));
        drop(watchers);
        thread::sleep(Duration::from_millis(400));
        let after_stop = *count.lock().unwrap();
        thread::sleep(Duration::from_millis(500));
        assert_eq!(*count.lock().unwrap(), after_stop);
    }
}
