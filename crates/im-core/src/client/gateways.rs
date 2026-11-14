//! One mailbox for each gateway of a profile, opened at first use.

use super::{gateway::GatewayId, state::State, ConnectionInfo};
use crate::mailbox::Mailbox;
use anyhow::{anyhow, Result};
use std::{collections::BTreeMap, time::Instant};

/// Opens a mailbox for the server of a gateway.
pub trait Connector: Send {
    fn connect(
        &mut self,
        connection: &ConnectionInfo,
    ) -> Result<Box<dyn Mailbox>>;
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

/// The open mailboxes of a client, by gateway.
pub(super) struct Mailboxes {
    connector: Box<dyn Connector>,
    open: BTreeMap<GatewayId, Box<dyn Mailbox>>,
    deadline: Option<Instant>,
}

impl Mailboxes {
    pub fn new(connector: Box<dyn Connector>) -> Self {
        Self { connector, open: BTreeMap::new(), deadline: None }
    }

    /// The mailbox of a gateway. The first use connects to it.
    pub fn get(
        &mut self,
        state: &State,
        id: GatewayId,
    ) -> Result<&mut dyn Mailbox> {
        if !self.open.contains_key(&id) {
            let connection = &state.gateway(id)?.connection;
            let mut mailbox = self.connector.connect(connection)?;
            if self.deadline.is_some() {
                mailbox.set_deadline(self.deadline);
            }
            self.open.insert(id, mailbox);
        }
        self.open
            .get_mut(&id)
            .map(|mailbox| mailbox.as_mut() as &mut dyn Mailbox)
            .ok_or_else(|| anyhow!("gateway unavailable"))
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
