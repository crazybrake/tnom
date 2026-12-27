//! One mailbox for each gateway of a profile, opened at first use.

use super::{gateway::GatewayId, state::State, ConnectionInfo, Problem};
use crate::mailbox::{
    is_connection_pending, is_tor_wait, Mailbox, ServiceError,
};
use anyhow::{anyhow, Result};
use im_wire::{Code, LogId, Operation, Reply};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

/// The most fetches in one batch: the requests are small and the
/// server reads them while it writes its replies, so a batch of this
/// size never fills the buffers of a connection.
const MAX_BATCH: usize = 64;

/// Opens a mailbox for the server of a gateway.
pub trait Connector: Send {
    fn connect(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>>;

    /// Background passes may defer dials; explicit RPCs keep waiting.
    fn background(&mut self, _enabled: bool) {}

    /// Start independent transport dials without sending profile data.
    fn prepare(&mut self, _connections: &[ConnectionInfo]) {}

    /// A dial completed since the last check.
    fn changed(&mut self) -> bool {
        false
    }

    /// Cancel pending dials on pause; old attempts cannot resume later.
    fn pause(&mut self) {}

    fn forget(&mut self, _connection: &ConnectionInfo) {}

    fn retry(&mut self, _connection: &ConnectionInfo) {}

    /// A private operation must get a new, unshared connection.
    fn apart(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>> {
        self.connect(connection)
    }
}

impl<F> Connector for F
where
    F: FnMut(&ConnectionInfo) -> Result<Box<dyn Mailbox>> + Send,
{
    fn connect(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>> {
        self(connection)
    }
}

/// A connector for a caller with one mailbox. The first connect gets
/// the mailbox; each later connect fails.
pub fn single(mailbox: Box<dyn Mailbox>) -> Box<dyn Connector> {
    let mut mailbox = Some(mailbox);
    Box::new(move |_: &ConnectionInfo| {
        mailbox.take().ok_or_else(|| anyhow!("gateway unavailable"))
    })
}

/// A network error or `Unavailable` shows that a gateway is down.
pub(super) fn is_down(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<ServiceError>() {
        Some(ServiceError(code)) => *code == Code::Unavailable,
        None => true,
    }
}

/// A mailbox that keeps the last sign that its gateway is down.
struct Watched {
    mailbox: Box<dyn Mailbox>,
    /// Where the mailbox is connected to.
    connection: ConnectionInfo,
    down: bool,
    /// The gateway was down because Tor is not ready.
    tor_wait: bool,
    pending: bool,
    /// A request got a reply since the start of the pass.
    answered: bool,
    /// The features that the server named in its `hello`, asked at
    /// the first need and kept until the connection drops.
    features: Option<BTreeSet<String>>,
    /// The replies of the fetches that a pass sent together, by log and
    /// cursor. A write to a log drops its replies: they no longer show
    /// the whole log.
    fetched: BTreeMap<([u8; 32], u64), Reply>,
    /// The writes to each log in this pass.
    writes: BTreeMap<[u8; 32], u32>,
}

impl Watched {
    fn forget_log(&mut self, operation: &Operation) {
        let log = match operation {
            Operation::Append { log, .. }
            | Operation::DeleteRecord { log, .. } => log.0,
            _ => return,
        };
        self.fetched.retain(|(kept, _), _| *kept != log);
        *self.writes.entry(log).or_default() += 1;
    }
}

impl Mailbox for Watched {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        self.forget_log(&operation);
        let reply = self.mailbox.request(operation);
        match &reply {
            Err(error) if is_down(error) => {
                self.down = true;
                self.tor_wait |= is_tor_wait(error);
                self.pending |= is_connection_pending(error);
            }
            Err(_) => {}
            Ok(_) => self.answered = true,
        }
        reply
    }

    fn request_many(
        &mut self,
        operations: Vec<Operation>,
    ) -> Vec<Result<Reply>> {
        operations.iter().for_each(|op| self.forget_log(op));
        let replies = self.mailbox.request_many(operations);
        for reply in &replies {
            match reply {
                Err(error) if is_down(error) => {
                    self.down = true;
                    self.tor_wait |= is_tor_wait(error);
                    self.pending |= is_connection_pending(error);
                }
                Err(_) => {}
                Ok(_) => self.answered = true,
            }
        }
        replies
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.mailbox.set_deadline(deadline);
    }
}

/// The open mailboxes of a client, by gateway.
pub(super) struct Mailboxes {
    connector: Box<dyn Connector>,
    open: BTreeMap<GatewayId, Watched>,
    deadline: Option<Instant>,
    /// The gateways whose connect failed.
    refused: BTreeSet<GatewayId>,
    /// The gateways whose connect failed because Tor is not ready.
    tor_waits: BTreeSet<GatewayId>,
    pending: BTreeSet<GatewayId>,
    /// In a pass, a gateway that is down gets no more requests.
    pass: bool,
    /// At least one gateway gave a reply in the last pass.
    last_answered: bool,
    confirmed: BTreeMap<GatewayId, ConnectionInfo>,
}

impl Mailboxes {
    pub fn retry(&mut self, connection: &ConnectionInfo) {
        self.connector.retry(connection);
    }
    pub fn background(&mut self, enabled: bool) {
        self.connector.background(enabled);
    }

    pub fn prepare(&mut self, state: &State) {
        let connections: Vec<_> = state
            .gateways
            .iter()
            .filter(|g| !self.open.contains_key(&g.id))
            .map(|g| g.connection.clone())
            .collect();
        self.connector.prepare(&connections);
    }

    pub fn changed(&mut self) -> bool {
        self.connector.changed()
    }

    pub fn pause(&mut self) {
        self.connector.pause();
        self.open.clear();
        self.confirmed.clear();
    }
    pub fn new(connector: Box<dyn Connector>) -> Self {
        Self {
            connector,
            open: BTreeMap::new(),
            deadline: None,
            refused: BTreeSet::new(),
            tor_waits: BTreeSet::new(),
            pending: BTreeSet::new(),
            pass: false,
            last_answered: false,
            confirmed: BTreeMap::new(),
        }
    }

    /// Sends the fetches of `logs` (log, read token, cursor) to the
    /// gateway together and keeps each reply for [`Self::take_fetched`].
    /// A failed fetch keeps nothing: the chat asks again on its own.
    pub fn fetch_together(
        &mut self,
        state: &State,
        gateway: GatewayId,
        logs: &[(LogId, im_wire::Token, u64)],
    ) {
        for part in logs.chunks(MAX_BATCH) {
            let operations = part
                .iter()
                .map(|(log, read, after)| Operation::Fetch {
                    log: log.clone(),
                    read: read.clone(),
                    after: *after,
                    limit: im_wire::MAX_FETCH,
                })
                .collect();
            if self.get(state, gateway).is_err() {
                return;
            }
            let Some(mailbox) = self.open.get_mut(&gateway) else {
                return;
            };
            // A failed batch marks no gateway down: the requests of the
            // chats ask again, and their failure marks it.
            let replies = mailbox.mailbox.request_many(operations);
            for ((log, _, after), reply) in part.iter().zip(replies) {
                if let Ok(reply) = reply {
                    mailbox.answered = true;
                    mailbox.fetched.insert((log.0, *after), reply);
                }
            }
        }
    }

    /// The writes to a log in this pass, so that a chat can tell whether
    /// it changed its own log.
    pub fn writes(&self, gateway: GatewayId, log: &LogId) -> u32 {
        self.open
            .get(&gateway)
            .and_then(|mailbox| mailbox.writes.get(&log.0))
            .copied()
            .unwrap_or(0)
    }

    /// The kept reply of a fetch of this log from this cursor, once.
    pub fn take_fetched(
        &mut self,
        gateway: GatewayId,
        log: &LogId,
        after: u64,
    ) -> Option<Reply> {
        self.open.get_mut(&gateway)?.fetched.remove(&(log.0, after))
    }

    /// The mailbox of a gateway. The first use connects to it. In a
    /// pass, a gateway that is down gives an error and no request.
    pub fn get(
        &mut self,
        state: &State,
        id: GatewayId,
    ) -> Result<&mut dyn Mailbox> {
        if self.pass && self.down(id) {
            return Err(anyhow!("gateway unavailable"));
        }
        let connection = &state.gateway(id)?.connection;
        // A mailbox for another endpoint or pin is not used: it would
        // give the secrets of one gateway to another server.
        if self.open.get(&id).is_some_and(|open| {
            open.connection.endpoint != connection.endpoint
                || open.connection.pin != connection.pin
        }) {
            if let Some(open) = self.open.get(&id) {
                self.connector.forget(&open.connection);
            }
            self.open.remove(&id);
        }
        if !self.open.contains_key(&id) {
            let mut mailbox = match self.connector.connect(connection) {
                Ok(mailbox) => mailbox,
                Err(error) => {
                    self.refused.insert(id);
                    if is_tor_wait(&error) {
                        self.tor_waits.insert(id);
                    }
                    if is_connection_pending(&error) {
                        self.pending.insert(id);
                    }
                    return Err(error);
                }
            };
            if self.deadline.is_some() {
                mailbox.set_deadline(self.deadline);
            }
            self.open.insert(
                id,
                Watched {
                    mailbox,
                    connection: connection.clone(),
                    down: false,
                    tor_wait: false,
                    pending: false,
                    answered: false,
                    features: None,
                    fetched: BTreeMap::new(),
                    writes: BTreeMap::new(),
                },
            );
        }
        self.open
            .get_mut(&id)
            .map(|mailbox| mailbox as &mut dyn Mailbox)
            .ok_or_else(|| anyhow!("gateway unavailable"))
    }

    /// The features of the server of a gateway. One `hello` for each
    /// new connection; the set stays with the connection. A side uses
    /// a feature only when the peer named it.
    pub fn features(
        &mut self,
        state: &State,
        id: GatewayId,
    ) -> Result<&BTreeSet<String>> {
        self.get(state, id)?;
        let watched = self
            .open
            .get_mut(&id)
            .ok_or_else(|| anyhow!("gateway unavailable"))?;
        if watched.features.is_none() {
            let reply = watched.request(Operation::Hello {})?;
            let Reply::Hello { features, .. } = reply else {
                return Err(anyhow!("invalid service response"));
            };
            watched.features = Some(features.into_iter().collect());
        }
        watched
            .features
            .as_ref()
            .ok_or_else(|| anyhow!("gateway unavailable"))
    }

    /// A new connection to a gateway, for one request that must not
    /// share a connection with another one: the server cannot link
    /// the two by their connection. The caller drops it after use.
    pub fn apart(
        &mut self,
        state: &State,
        id: GatewayId,
    ) -> Result<Box<dyn Mailbox>> {
        let connection = &state.gateway(id)?.connection;
        let mut mailbox = match self.connector.apart(connection) {
            Ok(mailbox) => mailbox,
            Err(error) => {
                self.refused.insert(id);
                if is_tor_wait(&error) {
                    self.tor_waits.insert(id);
                }
                if is_connection_pending(&error) {
                    self.pending.insert(id);
                }
                return Err(error);
            }
        };
        if self.deadline.is_some() {
            mailbox.set_deadline(self.deadline);
        }
        Ok(mailbox)
    }

    /// Drops a removed or unsaved gateway and its transient failures.
    pub fn forget(&mut self, id: GatewayId) {
        if let Some(mailbox) = self.open.get(&id) {
            self.connector.forget(&mailbox.connection);
        } else if let Some(connection) = self.confirmed.get(&id) {
            self.connector.forget(connection);
        }
        self.open.remove(&id);
        self.confirmed.remove(&id);
        self.refused.remove(&id);
        self.tor_waits.remove(&id);
        self.pending.remove(&id);
    }

    /// A connect or a request to this gateway failed with a network
    /// error or `Unavailable` since the start of the pass.
    pub fn down(&self, id: GatewayId) -> bool {
        self.refused.contains(&id)
            || self.open.get(&id).is_some_and(|mailbox| mailbox.down)
    }

    /// At least one gateway gave a reply in the last pass. A gateway
    /// that got no request in it counts as no answer.
    pub fn last_answered(&self) -> bool {
        self.last_answered
    }

    pub fn confirmed(
        &self,
        gateway: GatewayId,
        connection: &ConnectionInfo,
    ) -> bool {
        self.confirmed.get(&gateway).is_some_and(|known| {
            known.pin == connection.pin
                && known.endpoint == connection.endpoint
        })
    }

    /// Starts a pass with each gateway up.
    pub fn start_pass(&mut self) {
        self.clear();
        self.pass = true;
    }

    /// Ends a pass. Gives the problem of each gateway that was down.
    pub fn end_pass(&mut self) -> BTreeMap<GatewayId, Problem> {
        let tor_waits: BTreeSet<GatewayId> = self
            .tor_waits
            .iter()
            .copied()
            .chain(
                self.open
                    .iter()
                    .filter(|(_, mailbox)| mailbox.tor_wait)
                    .map(|(id, _)| *id),
            )
            .collect();
        let ids = self.refused.iter().chain(
            self.open
                .iter()
                .filter(|(_, mailbox)| mailbox.down)
                .map(|(id, _)| id),
        );
        let down = ids
            .map(|id| {
                let pending = self.pending.contains(id)
                    || self.open.get(id).is_some_and(|m| m.pending);
                let problem = if tor_waits.contains(id) {
                    Problem::WaitingForTor
                } else if pending {
                    Problem::Connecting
                } else {
                    Problem::Unavailable
                };
                (*id, problem)
            })
            .collect();
        self.last_answered =
            self.open.values().any(|mailbox| mailbox.answered);
        self.confirmed.extend(
            self.open
                .iter()
                .filter(|(_, mailbox)| mailbox.answered)
                .map(|(id, mailbox)| (*id, mailbox.connection.clone())),
        );
        self.clear();
        self.pass = false;
        down
    }

    fn clear(&mut self) {
        self.refused.clear();
        self.tor_waits.clear();
        self.pending.clear();
        for mailbox in self.open.values_mut() {
            mailbox.fetched.clear();
            mailbox.writes.clear();
            mailbox.down = false;
            mailbox.tor_wait = false;
            mailbox.pending = false;
            mailbox.answered = false;
        }
    }

    /// Sets the deadline on each open mailbox and on each later one.
    // No client call sets a deadline yet; the worker sets it on its
    // own mailboxes.
    #[allow(dead_code)]
    pub fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
        for mailbox in self.open.values_mut() {
            mailbox.set_deadline(deadline);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{gateway::Gateway, state::State};
    use im_wire::{Fixed, Operation, Reply};
    use std::{
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    /// A mailbox that keeps its label in each log of requests and
    /// the last deadline.
    struct Probe {
        label: u8,
        seen: Arc<Mutex<Vec<u8>>>,
        deadline: Arc<Mutex<Option<Instant>>>,
    }

    impl Mailbox for Probe {
        fn request(&mut self, _operation: Operation) -> Result<Reply> {
            self.seen.lock().unwrap().push(self.label);
            Ok(Reply::Done)
        }

        fn set_deadline(&mut self, deadline: Option<Instant>) {
            *self.deadline.lock().unwrap() = deadline;
        }
    }

    fn connection(pin: u8) -> ConnectionInfo {
        ConnectionInfo {
            endpoint: format!("gw{pin}.test:7443"),
            pin: Fixed([pin; 32]),
        }
    }

    fn state(count: u8) -> State {
        State {
            gateways: (0..count)
                .map(|id| Gateway::new(id.into(), connection(id + 1)))
                .collect(),
            chats: Vec::new(),
            outbox: Vec::new(),
            last_chat: None,
            code_warning: true,
            returning: Vec::new(),
            replaced_at: None,
            kept: Vec::new(),
            own: None,
        }
    }

    type Deadlines = Arc<Mutex<Vec<Arc<Mutex<Option<Instant>>>>>>;

    /// A connector that counts its runs, keeps each endpoint, and
    /// gives a probe with the pin byte as its label.
    struct Probes {
        endpoints: Arc<Mutex<Vec<String>>>,
        seen: Arc<Mutex<Vec<u8>>>,
        deadlines: Deadlines,
    }

    impl Probes {
        fn new() -> Self {
            Self {
                endpoints: Arc::default(),
                seen: Arc::default(),
                deadlines: Arc::default(),
            }
        }

        fn connector(&self) -> Box<dyn Connector> {
            let endpoints = self.endpoints.clone();
            let seen = self.seen.clone();
            let deadlines = self.deadlines.clone();
            Box::new(move |connection: &ConnectionInfo| {
                endpoints
                    .lock()
                    .unwrap()
                    .push(connection.endpoint.clone());
                let deadline = Arc::new(Mutex::new(None));
                deadlines.lock().unwrap().push(deadline.clone());
                Ok(Box::new(Probe {
                    label: connection.pin.0[0],
                    seen: seen.clone(),
                    deadline,
                }) as Box<dyn Mailbox>)
            })
        }
    }

    #[test]
    fn pause_requires_a_new_reply_and_a_new_mailbox() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        let state = state(1);
        mailboxes.start_pass();
        mailboxes
            .get(&state, 0)
            .unwrap()
            .request(Operation::Hello {})
            .unwrap();
        mailboxes.end_pass();
        assert!(mailboxes.confirmed(0, &connection(1)));
        mailboxes.pause();
        assert!(!mailboxes.confirmed(0, &connection(1)));
        mailboxes.start_pass();
        mailboxes.get(&state, 0).unwrap();
        mailboxes.end_pass();
        assert!(!mailboxes.confirmed(0, &connection(1)));
        assert_eq!(probes.endpoints.lock().unwrap().len(), 2);
    }

    #[test]
    fn pending_private_dial_is_not_a_confirmed_or_failed_reply() {
        struct Pending;
        impl Connector for Pending {
            fn connect(
                &mut self,
                _: &ConnectionInfo,
            ) -> Result<Box<dyn Mailbox>> {
                Err(crate::mailbox::ConnectionPending.into())
            }
        }
        let mut mailboxes = Mailboxes::new(Box::new(Pending));
        mailboxes.start_pass();
        assert!(mailboxes.apart(&state(1), 0).is_err());
        let problems = mailboxes.end_pass();
        assert_eq!(problems.get(&0), Some(&Problem::Connecting));
        assert!(!mailboxes.last_answered());
        assert!(!mailboxes.confirmed(0, &connection(1)));
    }

    #[test]
    fn confirmation_is_per_gateway_and_survives_a_quiet_pass() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        let mut state = state(2);
        assert!(!mailboxes.confirmed(0, &state.gateways[0].connection,));
        assert!(!mailboxes.confirmed(1, &state.gateways[1].connection,));
        mailboxes.start_pass();
        mailboxes
            .get(&state, 0)
            .unwrap()
            .request(Operation::Fetch {
                log: Fixed([0; 32]),
                read: Fixed([0; 32]),
                after: 0,
                limit: 1,
            })
            .unwrap();
        mailboxes.end_pass();
        assert!(mailboxes.confirmed(0, &state.gateways[0].connection,));
        assert!(!mailboxes.confirmed(1, &state.gateways[1].connection,));
        mailboxes.start_pass();
        mailboxes.end_pass();
        assert!(mailboxes.confirmed(0, &state.gateways[0].connection,));
        assert!(!mailboxes.confirmed(1, &state.gateways[1].connection,));
        state.gateways[0].connection.pin = Fixed([99; 32]);
        assert!(!mailboxes.confirmed(0, &state.gateways[0].connection,));
        state.gateways[0].connection.pin = Fixed([1; 32]);
        state.gateways[0].connection.endpoint = "other.test:7443".into();
        assert!(!mailboxes.confirmed(0, &state.gateways[0].connection));
        state.gateways[0].connection.endpoint = "gw1.test:7443".into();
        assert!(mailboxes.confirmed(0, &state.gateways[0].connection));
        mailboxes.forget(0);
        assert!(!mailboxes.confirmed(0, &state.gateways[0].connection));
    }

    #[test]
    fn a_gateway_connects_once_and_keeps_its_mailbox() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        let state = state(1);
        mailboxes.get(&state, 0).unwrap();
        mailboxes
            .get(&state, 0)
            .unwrap()
            .request(Operation::Fetch {
                log: Fixed([0; 32]),
                read: Fixed([0; 32]),
                after: 0,
                limit: 1,
            })
            .unwrap();
        assert_eq!(*probes.endpoints.lock().unwrap(), ["gw1.test:7443"]);
        assert_eq!(*probes.seen.lock().unwrap(), [1]);
    }

    #[test]
    fn each_gateway_gets_its_own_mailbox() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        let state = state(2);
        mailboxes.get(&state, 0).unwrap();
        mailboxes
            .get(&state, 1)
            .unwrap()
            .request(Operation::Fetch {
                log: Fixed([0; 32]),
                read: Fixed([0; 32]),
                after: 0,
                limit: 1,
            })
            .unwrap();
        assert_eq!(
            *probes.endpoints.lock().unwrap(),
            ["gw1.test:7443", "gw2.test:7443"]
        );
        assert_eq!(*probes.seen.lock().unwrap(), [2]);
        assert!(mailboxes.get(&state, 7).is_err());
    }

    #[test]
    fn a_mailbox_of_another_pin_is_not_used_for_the_same_id() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        mailboxes.get(&state(1), 0).unwrap();
        // The same ID now names another gateway.
        let mut other = state(1);
        other.gateways[0].connection = connection(9);
        mailboxes
            .get(&other, 0)
            .unwrap()
            .request(Operation::TokenKeys {})
            .unwrap();
        assert_eq!(
            *probes.endpoints.lock().unwrap(),
            ["gw1.test:7443", "gw9.test:7443"]
        );
        assert_eq!(*probes.seen.lock().unwrap(), [9]);
    }

    #[test]
    fn a_deadline_reaches_open_and_later_mailboxes() {
        let probes = Probes::new();
        let mut mailboxes = Mailboxes::new(probes.connector());
        let state = state(2);
        mailboxes.get(&state, 0).unwrap();
        let first = Instant::now() + Duration::from_secs(5);
        mailboxes.set_deadline(Some(first));
        mailboxes.get(&state, 1).unwrap();
        {
            let deadlines = probes.deadlines.lock().unwrap();
            assert_eq!(*deadlines[0].lock().unwrap(), Some(first));
            assert_eq!(*deadlines[1].lock().unwrap(), Some(first));
        }
        mailboxes.set_deadline(None);
        let deadlines = probes.deadlines.lock().unwrap();
        assert_eq!(*deadlines[0].lock().unwrap(), None);
        assert_eq!(*deadlines[1].lock().unwrap(), None);
    }

    #[test]
    fn single_gives_its_mailbox_once() {
        let probes = Probes::new();
        let mailbox = probes.connector().connect(&connection(3)).unwrap();
        let mut connector = single(mailbox);
        let mut first = connector.connect(&connection(1)).unwrap();
        first
            .request(Operation::Fetch {
                log: Fixed([0; 32]),
                read: Fixed([0; 32]),
                after: 0,
                limit: 1,
            })
            .unwrap();
        assert_eq!(*probes.seen.lock().unwrap(), [3]);
        let Err(error) = connector.connect(&connection(2)) else {
            panic!("a second connect got a mailbox");
        };
        assert_eq!(error.to_string(), "gateway unavailable");
    }
}
