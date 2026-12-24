//! Independent transport setup; RPCs stay with the profile owner.
use crate::{tor::Tor, worker::LazyMailbox};
use anyhow::{anyhow, Result};
use im_core::{
    client::{ConnectionInfo, Connector},
    mailbox::{
        is_onion_endpoint, ConnectionPending, Mailbox, TorNotReady,
    },
};
use im_net::{Cancellation, OnionDialer, RemoteMailbox};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

// Private streams use a separate slot and are consumed once only.
type Key = (String, [u8; 32], bool);
type Connected = Result<Box<dyn Mailbox>>;

struct Attempt {
    output: Receiver<Connected>,
    signal: Cancellation,
    taken: bool,
    retry_requested: bool,
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.taken {
            self.signal.cancel();
        }
    }
}

struct Pool {
    pending: Mutex<BTreeMap<Key, Attempt>>,
    retry: Mutex<BTreeMap<Key, (u32, Instant, bool)>>,
    background: AtomicBool,
    changed: Arc<AtomicBool>,
    signal: Cancellation,
    tor: Arc<Tor>,
}

impl Pool {
    fn start(&self, connection: &ConnectionInfo, private: bool) {
        if self.signal.is_cancelled() {
            return;
        }
        let key = (connection.endpoint.clone(), connection.pin.0, private);
        if self
            .retry
            .lock()
            .unwrap()
            .get(&key)
            .is_some_and(|(_, at, _)| Instant::now() < *at)
        {
            return;
        }
        let mut pending = self.pending.lock().unwrap();
        if pending.contains_key(&key) {
            return;
        }
        let (sender, output) = mpsc::channel();
        let signal = self.signal.child();
        let cancel = signal.clone();
        let connection = connection.clone();
        let tor = self.tor.clone();
        let changed = self.changed.clone();
        let started = thread::Builder::new()
            .name("server-dial".into())
            .spawn(move || {
                let result = RemoteMailbox::connect_cancellable(
                    &connection.endpoint,
                    connection.pin,
                    Instant::now() + Duration::from_secs(10),
                    cancel.clone(),
                    Some(tor as Arc<dyn OnionDialer>),
                )
                .map(|mailbox| Box::new(mailbox) as Box<dyn Mailbox>);
                if !cancel.is_cancelled() {
                    let _ = sender.send(result);
                    changed.store(true, Ordering::Release);
                }
            });
        // No network or profile work runs under the map lock.
        if started.is_ok() {
            pending.insert(
                key,
                Attempt {
                    output,
                    signal,
                    taken: false,
                    retry_requested: false,
                },
            );
        }
    }

    fn acquire(
        &self,
        connection: &ConnectionInfo,
        private: bool,
        deadline: Instant,
    ) -> Connected {
        if self.signal.is_cancelled() {
            return Err(anyhow!("network operation cancelled"));
        }
        let key = (connection.endpoint.clone(), connection.pin.0, private);
        if !self.background.load(Ordering::Acquire) {
            // Explicit actions retain their existing synchronous budget.
            self.pending.lock().unwrap().remove(&key);
            return RemoteMailbox::connect_cancellable(
                &connection.endpoint,
                connection.pin.clone(),
                deadline,
                self.signal.clone(),
                Some(self.tor.clone() as Arc<dyn OnionDialer>),
            )
            .map(|remote| Box::new(remote) as Box<dyn Mailbox>);
        }
        self.start(connection, private);
        let mut pending = self.pending.lock().unwrap();
        let Some(attempt) = pending.get_mut(&key) else {
            drop(pending);
            if self
                .retry
                .lock()
                .unwrap()
                .get(&key)
                .is_some_and(|(_, _, tor)| *tor)
            {
                return Err(TorNotReady.into());
            }
            return Err(anyhow!("server connection retry is paused"));
        };
        match attempt.output.try_recv() {
            Ok(result) => {
                let retry_requested = attempt.retry_requested;
                attempt.taken = true;
                pending.remove(&key);
                drop(pending);
                if result.is_err() && retry_requested {
                    // Send arrived before the old dial's failure was
                    // collected. Give that Send one immediate retry.
                    self.start(connection, private);
                    return Err(
                        if is_onion_endpoint(&connection.endpoint) {
                            TorNotReady.into()
                        } else {
                            ConnectionPending.into()
                        },
                    );
                }
                let mut retry = self.retry.lock().unwrap();
                if result.is_ok() {
                    retry.remove(&key);
                } else {
                    let count = retry
                        .get(&key)
                        .map_or(0, |(count, _, _)| *count)
                        .min(5);
                    let wait = Duration::from_secs((1 << count).min(30));
                    let tor = result.as_ref().is_err_and(|error| {
                        im_core::mailbox::is_tor_wait(error)
                    });
                    retry.insert(
                        key,
                        (count + 1, Instant::now() + wait, tor),
                    );
                }
                result
            }
            Err(TryRecvError::Disconnected) => {
                pending.remove(&key);
                Err(anyhow!("server connection cancelled"))
            }
            Err(TryRecvError::Empty) => {
                if is_onion_endpoint(&connection.endpoint) {
                    Err(TorNotReady.into())
                } else {
                    Err(ConnectionPending.into())
                }
            }
        }
    }
}

pub(crate) struct Connections(Arc<Pool>);

impl Connections {
    pub(crate) fn new(signal: Cancellation, tor: Arc<Tor>) -> Self {
        Self(Arc::new(Pool {
            pending: Mutex::default(),
            retry: Mutex::default(),
            background: AtomicBool::new(false),
            changed: Arc::new(AtomicBool::new(false)),
            signal,
            tor,
        }))
    }

    fn mailbox(
        &self,
        connection: &ConnectionInfo,
        private: bool,
    ) -> Box<dyn Mailbox> {
        let pool = self.0.clone();
        Box::new(LazyMailbox::with_dial(
            connection.clone(),
            pool.signal.clone(),
            Box::new(move |connection, deadline| {
                pool.acquire(connection, private, deadline)
            }),
        ))
    }
}

impl Drop for Connections {
    fn drop(&mut self) {
        self.pause();
    }
}

impl Connector for Connections {
    fn connect(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>> {
        Ok(self.mailbox(connection, false))
    }

    fn apart(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>> {
        if !self.0.background.load(Ordering::Acquire) {
            return Ok(self.mailbox(connection, true));
        }
        self.0.acquire(
            connection,
            true,
            Instant::now() + Duration::from_secs(10),
        )
    }

    fn background(&mut self, enabled: bool) {
        self.0.background.store(enabled, Ordering::Release);
    }

    fn prepare(&mut self, connections: &[ConnectionInfo]) {
        for connection in connections {
            self.0.start(connection, false);
        }
    }

    fn changed(&mut self) -> bool {
        self.0.changed.swap(false, Ordering::AcqRel)
    }

    fn pause(&mut self) {
        self.0.pending.lock().unwrap().clear();
        self.0.retry.lock().unwrap().clear();
        self.0.changed.store(false, Ordering::Release);
    }

    fn forget(&mut self, connection: &ConnectionInfo) {
        self.0.pending.lock().unwrap().retain(|(endpoint, pin, _), _| {
            endpoint != &connection.endpoint || pin != &connection.pin.0
        });
        self.retry(connection);
    }

    fn retry(&mut self, connection: &ConnectionInfo) {
        self.0.retry.lock().unwrap().retain(|(endpoint, pin, _), _| {
            endpoint != &connection.endpoint || pin != &connection.pin.0
        });
        for ((endpoint, pin, _), attempt) in
            self.0.pending.lock().unwrap().iter_mut()
        {
            if endpoint == &connection.endpoint && pin == &connection.pin.0
            {
                attempt.retry_requested = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::Fixed;

    fn fixture() -> (Connections, ConnectionInfo) {
        let connections = Connections::new(
            Cancellation::default(),
            Tor::new(Arc::new(|_, _| panic!("no Tor dial expected"))),
        );
        (
            connections,
            ConnectionInfo {
                endpoint: "127.0.0.1:1".into(),
                pin: Fixed([7; 32]),
            },
        )
    }

    #[test]
    fn send_bypasses_failure_from_an_already_running_dial() {
        let (mut connections, mut connection) = fixture();
        connection.endpoint = "invalid".into();
        connections.background(true);
        let (sender, output) = mpsc::channel();
        sender.send(Err(anyhow!("earlier dial failed"))).unwrap();
        connections.0.pending.lock().unwrap().insert(
            (connection.endpoint.clone(), connection.pin.0, false),
            Attempt {
                output,
                signal: connections.0.signal.child(),
                taken: false,
                retry_requested: false,
            },
        );
        connections.retry(&connection);
        let error = connections
            .0
            .acquire(
                &connection,
                false,
                Instant::now() + Duration::from_secs(1),
            )
            .err()
            .unwrap();
        assert!(im_core::mailbox::is_connection_pending(&error));
        assert!(connections.0.retry.lock().unwrap().is_empty());
    }

    #[test]
    fn pause_cancels_old_attempt_after_parent_resume() {
        let (mut connections, connection) = fixture();
        let (_sender, output) = mpsc::channel();
        let child = connections.0.signal.child();
        connections.0.pending.lock().unwrap().insert(
            (connection.endpoint, connection.pin.0, false),
            Attempt {
                output,
                signal: child.clone(),
                taken: false,
                retry_requested: false,
            },
        );
        connections.0.signal.cancel();
        connections.pause();
        connections.0.signal.reset();
        assert!(child.is_cancelled());
        assert!(connections.0.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn tor_retry_backoff_keeps_the_wait_reason() {
        let (mut connections, mut connection) = fixture();
        connection.endpoint = "server.onion:443".into();
        connections.background(true);
        connections.0.retry.lock().unwrap().insert(
            (connection.endpoint.clone(), connection.pin.0, false),
            (1, Instant::now() + Duration::from_secs(5), true),
        );
        let error = connections
            .0
            .acquire(
                &connection,
                false,
                Instant::now() + Duration::from_secs(1),
            )
            .err()
            .unwrap();
        assert!(im_core::mailbox::is_tor_wait(&error));
        assert!(connections.0.pending.lock().unwrap().is_empty());
        connections.retry(&connection);
        assert!(connections.0.retry.lock().unwrap().is_empty());
    }
}
