#![allow(dead_code)]

use anyhow::{anyhow, Result};
use im_core::{
    client::{Client, ConnectionInfo, Connector, NewDirect},
    mailbox::{Mailbox, ServiceError},
    vault::{random_bytes, Vault},
};
use im_server::QueueService;
use im_wire::voucher::VoucherCode;
use im_wire::{
    Blob, Fixed, ListedKey, Operation, Outcome, Reply, Request,
    SignedKeyList, Token,
};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::{tempdir, TempDir};
use zeroize::Zeroizing;

pub const PASSWORD: &[u8] = b"synthetic integration password";

/// The input of a new direct chat with a name and no note.
pub fn named(name: &str) -> NewDirect {
    NewDirect { name: name.to_owned(), note: None }
}

// Each test runs in its own thread, so each test has its own clock.
thread_local! {
    static CLOCK: Cell<i64> = const { Cell::new(0) };
}

fn system_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn clock() -> u64 {
    system_now().saturating_add_signed(CLOCK.with(Cell::get))
}

/// The server clock of this test, in unix seconds.
#[allow(dead_code)]
pub fn server_now() -> u64 {
    clock()
}

/// Sets the server clock of this test to `unix` seconds, also into the
/// past (a stored sample of an older release).
#[allow(dead_code)]
pub fn set_server_clock_at(unix: u64) {
    CLOCK.with(|clock| clock.set(unix as i64 - system_now() as i64));
}

/// Moves the server clock of this test forward.
pub fn advance_server_clock(seconds: u64) {
    CLOCK.with(|clock| clock.set(clock.get() + seconds as i64));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// The server stores the record, and the client sees an error.
    LoseAppendReply,
    /// Each join request reaches the server twice.
    DoubleJoin,
    /// Each append gets `unavailable`, and nothing is stored.
    Unavailable,
    /// Each append after the first stored one gets `unauthorized`.
    RejectPlainAppends,
    /// Each `Answer` is refused as `unauthorized`.
    RejectAnswers,
    /// The server changes the tokens, and the client sees an error.
    LoseRotateReply,
    /// Each fetch gets `unavailable`.
    FetchUnavailable,
    /// Each new log gets `unavailable`, and nothing is made.
    CreateLogUnavailable,
    /// Each join post gets `unavailable`, and nothing is stored.
    PostUnavailable,
    /// The server stores each join post, and the client sees an error.
    LosePostReply,
    /// Each request gets `unavailable`.
    Down,
    /// The server makes the next new log, and the client sees an
    /// error. The fault ends after that request.
    LoseCreateLogReply,
    /// Each delete of a log gets `unavailable`, and nothing is deleted.
    DeleteLogUnavailable,
    /// Each new join box gets `unavailable`, and nothing is made.
    CreateJoinBoxUnavailable,
    /// Each issue gets `unavailable`, and nothing is made.
    IssueUnavailable,
    /// The server uses the next voucher, and the client sees an error.
    LoseRedeemReply,
    /// The server stores the next right, and the client sees an error.
    /// The fault ends after that request.
    LoseMakeRightReply,
    /// Each `MakeRight` gets `invalid`, and nothing is stored.
    RefuseMakeRight,
}

#[derive(Clone)]
pub struct Shared {
    pub service: Arc<Mutex<QueueService>>,
    pub fault: Arc<Mutex<Fault>>,
    pub appends: Arc<Mutex<Vec<Operation>>>,
    /// Appends that the service refused as unauthorized.
    pub refused: Arc<Mutex<usize>>,
    /// Token rotations that the service accepted.
    pub rotations: Arc<Mutex<usize>>,
    /// The requests that reached this service, faults included.
    pub requests: Arc<Mutex<usize>>,
    /// The `request_many` calls with more than one request.
    pub batches: Arc<Mutex<usize>>,
    /// Each request that the service handled, as JSON.
    pub seen: Arc<Mutex<Vec<String>>>,
    /// The ID of each log that this service made, as base64url.
    pub logs: Arc<Mutex<Vec<String>>>,
    /// The TLS identity of the service, as `tnomd` has it.
    identity: Arc<Identity>,
    /// A count of the writes to logs, for the wait of `watch`, as the
    /// connection layer of `tnomd` waits.
    writes: Arc<(Mutex<u64>, std::sync::Condvar)>,
}

struct Identity {
    certificate: Vec<u8>,
    private_key: Zeroizing<Vec<u8>>,
}

impl Shared {
    // The service gets its own TLS identity from rcgen.
    fn new(service: QueueService) -> Result<Self> {
        let made =
            rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
        let identity = Identity {
            certificate: made.cert.der().to_vec(),
            private_key: Zeroizing::new(made.signing_key.serialize_der()),
        };
        Self::with_identity(service, identity)
    }

    fn with_identity(
        mut service: QueueService,
        identity: Identity,
    ) -> Result<Self> {
        service.set_identity(
            identity.certificate.clone(),
            identity.private_key.clone(),
        )?;
        Ok(Self {
            service: Arc::new(Mutex::new(service)),
            fault: Arc::new(Mutex::new(Fault::None)),
            appends: Arc::new(Mutex::new(Vec::new())),
            refused: Arc::new(Mutex::new(0)),
            rotations: Arc::new(Mutex::new(0)),
            requests: Arc::new(Mutex::new(0)),
            batches: Arc::new(Mutex::new(0)),
            seen: Arc::default(),
            logs: Arc::default(),
            identity: Arc::new(identity),
            writes: Arc::default(),
        })
    }

    /// SHA-256 of the certificate of this service.
    pub fn pin(&self) -> Token {
        Fixed(Sha256::digest(&self.identity.certificate).into())
    }

    /// A key list signed with the TLS key of this service.
    pub fn sign_key_list(
        &self,
        counter: u64,
        keys: Vec<ListedKey>,
    ) -> SignedKeyList {
        im_server::sign_key_list(
            &self.identity.certificate,
            &self.identity.private_key,
            counter,
            keys,
        )
        .unwrap()
    }

    pub fn fault(&self, fault: Fault) {
        *self.fault.lock().unwrap() = fault;
    }

    pub fn requests(&self) -> usize {
        *self.requests.lock().unwrap()
    }

    /// The number of handled requests of one operation.
    #[allow(dead_code)]
    pub fn count(&self, op: &str) -> usize {
        let marker = format!("\"op\":\"{op}\"");
        let all = self.seen.lock().unwrap();
        all.iter().filter(|request| request.contains(&marker)).count()
    }

    /// This service got a request that names a log of `other`.
    pub fn saw_a_log_of(&self, other: &Shared) -> bool {
        let logs = other.logs.lock().unwrap();
        self.seen
            .lock()
            .unwrap()
            .iter()
            .any(|request| logs.iter().any(|log| request.contains(log)))
    }
}

/// One more in-process service, with its own pin and secret.
pub struct Service {
    pub shared: Shared,
    pub enrollment: Token,
    pub connection: ConnectionInfo,
}

impl Service {
    /// Adds this service as gateway `id` to a state, with its
    /// enrollment secret if `paid`.
    pub fn add_to(
        &self,
        state: &mut serde_json::Value,
        id: u32,
        paid: bool,
    ) {
        let entry = serde_json::json!({
            "id": id,
            "connection": {
                "endpoint": self.connection.endpoint,
                "pin": serde_json::to_value(&self.connection.pin).unwrap(),
            },
            "name": self.name(),
        });
        state["gateways"].as_array_mut().unwrap().push(entry);
        if paid {
            self.pay(state, id);
        }
    }

    /// Puts the enrollment secret of this service in gateway `id`.
    pub fn pay(&self, state: &mut serde_json::Value, id: u32) {
        let gateway = state["gateways"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|gateway| gateway["id"] == id)
            .unwrap();
        gateway["enrollment"] =
            serde_json::to_value(&self.enrollment).unwrap();
    }

    /// The code of a new voucher of this service.
    #[allow(dead_code)]
    pub fn voucher(&self) -> String {
        let right = self.shared.service.lock().unwrap().add_voucher();
        VoucherCode {
            endpoint: self.connection.endpoint.clone(),
            pin: self.connection.pin.clone(),
            right: right.unwrap(),
        }
        .encode()
        .to_string()
    }

    /// The shown name of the gateway.
    pub fn name(&self) -> String {
        let (host, _) = self.connection.endpoint.rsplit_once(':').unwrap();
        host.to_owned()
    }
}

pub struct Direct(pub Shared);

impl Direct {
    // A watch waits out of the lock of the service, as tnomd does: it
    // checks again after each write, until news or the end of its wait.
    fn call(&self, operation: Operation) -> Result<Reply> {
        let Operation::Watch { wait, .. } = &operation else {
            return self.call_once(operation);
        };
        let deadline = std::time::Instant::now()
            + Duration::from_secs((*wait).into());
        loop {
            let seen = *self.0.writes.0.lock().unwrap();
            let reply = self.call_once(operation.clone())?;
            let empty = matches!(&reply, Reply::Changed { logs } if logs.is_empty());
            let now = std::time::Instant::now();
            if !empty || now >= deadline {
                return Ok(reply);
            }
            let (lock, wake) = &*self.0.writes;
            let count = lock.lock().unwrap();
            let _ = wake
                .wait_timeout_while(count, deadline - now, |count| {
                    *count == seen
                })
                .unwrap();
        }
    }

    fn call_once(&self, operation: Operation) -> Result<Reply> {
        let append = matches!(operation, Operation::Append { .. });
        let rotate = matches!(operation, Operation::RotateTokens { .. });
        self.0
            .seen
            .lock()
            .unwrap()
            .push(serde_json::to_string(&operation)?);
        let (response, written) = {
            let mut service = self.0.service.lock().unwrap();
            let response = service.handle(Request {
                version: im_wire::PROTOCOL_VERSION,
                request_id: 1,
                operation,
            });
            (response, service.take_written())
        };
        if !written.is_empty() {
            let (lock, wake) = &*self.0.writes;
            *lock.lock().unwrap() += 1;
            wake.notify_all();
        }
        if rotate && matches!(response.outcome, Outcome::Ok(_)) {
            *self.0.rotations.lock().unwrap() += 1;
        }
        if append
            && matches!(
                response.outcome,
                Outcome::Error(im_wire::Code::Unauthorized)
            )
        {
            *self.0.refused.lock().unwrap() += 1;
        }
        if let Outcome::Ok(Reply::Log { log }) = &response.outcome {
            self.0.logs.lock().unwrap().push(log.encode());
        }
        match response.outcome {
            Outcome::Ok(reply) => Ok(reply),
            Outcome::Error(code) => Err(ServiceError(code).into()),
        }
    }
}

impl Mailbox for Direct {
    fn request_many(
        &mut self,
        operations: Vec<Operation>,
    ) -> Vec<Result<Reply>> {
        if operations.len() > 1 {
            *self.0.batches.lock().unwrap() += 1;
        }
        operations.into_iter().map(|op| self.request(op)).collect()
    }

    fn request(&mut self, operation: Operation) -> Result<Reply> {
        *self.0.requests.lock().unwrap() += 1;
        let fault = *self.0.fault.lock().unwrap();
        if fault == Fault::Down {
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        if let Operation::Append { .. } = &operation {
            if fault == Fault::Unavailable {
                return Err(
                    ServiceError(im_wire::Code::Unavailable).into()
                );
            }
            if fault == Fault::RejectPlainAppends
                && !self.0.appends.lock().unwrap().is_empty()
            {
                return Err(
                    ServiceError(im_wire::Code::Unauthorized).into()
                );
            }
            self.0.appends.lock().unwrap().push(operation.clone());
            if fault == Fault::LoseAppendReply {
                self.call(operation)?;
                return Err(anyhow!("connection lost"));
            }
        }
        if fault == Fault::LoseRotateReply
            && matches!(operation, Operation::RotateTokens { .. })
        {
            let _ = self.call(operation);
            return Err(anyhow!("connection lost"));
        }
        if fault == Fault::RejectAnswers
            && matches!(operation, Operation::Answer { .. })
        {
            return Err(ServiceError(im_wire::Code::Unauthorized).into());
        }
        if fault == Fault::FetchUnavailable
            && matches!(
                operation,
                Operation::Fetch { .. } | Operation::FetchAnswer { .. }
            )
        {
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        let post = matches!(operation, Operation::PostJoin { .. });
        let create = matches!(operation, Operation::CreateLog { .. });
        if fault == Fault::LoseCreateLogReply && create {
            *self.0.fault.lock().unwrap() = Fault::None;
            self.call(operation)?;
            return Err(anyhow!("connection lost"));
        }
        if (fault == Fault::PostUnavailable && post)
            || (fault == Fault::CreateLogUnavailable && create)
        {
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        if fault == Fault::IssueUnavailable
            && matches!(operation, Operation::Issue { .. })
        {
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        if fault == Fault::LoseRedeemReply
            && matches!(operation, Operation::Redeem { .. })
        {
            self.call(operation)?;
            return Err(anyhow!("connection lost"));
        }
        if fault == Fault::LoseMakeRightReply
            && matches!(operation, Operation::MakeRight { .. })
        {
            *self.0.fault.lock().unwrap() = Fault::None;
            self.call(operation)?;
            return Err(anyhow!("connection lost"));
        }
        if fault == Fault::RefuseMakeRight
            && matches!(operation, Operation::MakeRight { .. })
        {
            return Err(ServiceError(im_wire::Code::Invalid).into());
        }
        if fault == Fault::CreateJoinBoxUnavailable
            && matches!(operation, Operation::CreateJoinBox { .. })
        {
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        if fault == Fault::DeleteLogUnavailable
            && matches!(operation, Operation::DeleteLog { .. })
        {
            self.0
                .seen
                .lock()
                .unwrap()
                .push(serde_json::to_string(&operation)?);
            return Err(ServiceError(im_wire::Code::Unavailable).into());
        }
        if fault == Fault::LosePostReply && post {
            self.call(operation)?;
            return Err(anyhow!("connection lost"));
        }
        if fault == Fault::DoubleJoin
            && matches!(operation, Operation::PostJoin { .. })
        {
            self.call(operation.clone())?;
        }
        self.call(operation)
    }
}

/// A server that shows one client a different history.
#[allow(dead_code)]
#[derive(Clone)]
pub enum Lie {
    /// Fetch replies leave out the record with this payload.
    Hide(Blob),
    /// Fetch replies give the record with this payload a wrong digest.
    Digest(Blob),
    /// Fetch replies show the record with this payload as deleted.
    Erase(Blob),
    /// The first fetch reply with this payload leaves the record out.
    HideOnce(Blob),
}

pub struct Lying {
    inner: Direct,
    lie: Lie,
    hidden: bool,
}

impl Mailbox for Lying {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let reply = self.inner.request(operation)?;
        let Reply::Records { mut records, oldest } = reply else {
            return Ok(reply);
        };
        let same = |record: &im_wire::Record, blob: &Blob| {
            record
                .payload
                .as_ref()
                .is_some_and(|payload| payload.data() == blob.data())
        };
        match &self.lie {
            Lie::Hide(blob) => records.retain(|r| !same(r, blob)),
            Lie::HideOnce(blob) if !self.hidden => {
                let count = records.len();
                records.retain(|r| !same(r, blob));
                self.hidden = records.len() < count;
            }
            Lie::HideOnce(_) => {}
            Lie::Digest(blob) => {
                for record in records.iter_mut() {
                    if same(record, blob) {
                        record.digest = Fixed([0xEE; 32]);
                    }
                }
            }
            Lie::Erase(blob) => {
                for record in records.iter_mut() {
                    if same(record, blob) {
                        record.payload = None;
                    }
                }
            }
        }
        Ok(Reply::Records { records, oldest })
    }
}

/// A server whose reply to `TokenKeys` is changed by `change`.
pub struct Tampering {
    inner: Direct,
    change: fn(&mut Reply),
}

impl Mailbox for Tampering {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let keys = matches!(operation, Operation::TokenKeys {});
        let mut reply = self.inner.request(operation)?;
        if keys {
            (self.change)(&mut reply);
        }
        Ok(reply)
    }
}

/// A server whose reply to `TokenKeys` is changed by a closure.
pub struct Replacing {
    inner: Box<dyn Mailbox>,
    change: Arc<dyn Fn(&mut Reply) + Send + Sync>,
}

impl Mailbox for Replacing {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let keys = matches!(operation, Operation::TokenKeys {});
        let mut reply = self.inner.request(operation)?;
        if keys {
            (self.change)(&mut reply);
        }
        Ok(reply)
    }
}

pub struct Fixture {
    pub root: TempDir,
    pub shared: Shared,
    pub enrollment: Token,
    /// The services after the first one, by pin.
    others: Arc<Mutex<Vec<(Token, Shared)>>>,
}

fn new_service(path: &std::path::Path) -> Result<(Shared, Token)> {
    let enrollment = Fixed(random_bytes()?);
    let vault = Vault::create(path, PASSWORD)?;
    let mut service = QueueService::new(vault, Some(enrollment.clone()))?;
    service.set_clock(clock);
    Ok((Shared::new(service)?, enrollment))
}

impl Fixture {
    pub fn new() -> Result<Self> {
        let root = tempdir()?;
        let (shared, enrollment) = new_service(&root.path().join("s"))?;
        Ok(Self { root, shared, enrollment, others: Arc::default() })
    }

    pub fn fault(&self, fault: Fault) {
        self.shared.fault(fault);
    }

    /// Makes one more service with its own pin. The connector of
    /// each client of this fixture finds it by its pin.
    pub fn second(&self) -> Result<Service> {
        let mut others = self.others.lock().unwrap();
        let number = others.len() + 2;
        let path = self.root.path().join(format!("s{number}"));
        let (shared, enrollment) = new_service(&path)?;
        let pin = shared.pin();
        others.push((pin.clone(), shared.clone()));
        Ok(Service {
            shared,
            enrollment,
            connection: ConnectionInfo {
                endpoint: format!("127.0.0.{number}:1"),
                pin,
            },
        })
    }

    /// A connector that maps each pin to its service.
    pub fn connector(&self) -> Box<dyn Connector> {
        let first = self.shared.clone();
        let pin = self.connection().pin;
        let others = self.others.clone();
        Box::new(move |connection: &ConnectionInfo| {
            let shared = if connection.pin == pin {
                first.clone()
            } else {
                others
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(known, _)| *known == connection.pin)
                    .map(|(_, shared)| shared.clone())
                    .ok_or_else(|| anyhow!("connection refused"))?
            };
            Ok(Box::new(Direct(shared)) as Box<dyn Mailbox>)
        })
    }

    /// A new client whose first gateway is `service`.
    pub fn client_on(
        &self,
        name: &str,
        service: &Service,
    ) -> Result<Client> {
        let vault = Vault::create(&self.root.path().join(name), PASSWORD)?;
        Client::initialize(
            vault,
            self.connector(),
            service.connection.clone(),
            service.enrollment.clone(),
        )
    }

    /// Gives the service a new enrollment secret, as `tnomd --setup` does.
    #[allow(dead_code)]
    pub fn rotate_enrollment(&self) -> Result<Token> {
        let token: Token = Fixed(random_bytes()?);
        self.shared.service.lock().unwrap().set_enrollment(&token)?;
        Ok(token)
    }

    #[allow(dead_code)]
    pub fn rotations(&self) -> usize {
        *self.shared.rotations.lock().unwrap()
    }

    /// The number of appends to a log that the server took.
    #[allow(dead_code)]
    pub fn appends_to(&self, log: &im_wire::LogId) -> usize {
        let appends = self.shared.appends.lock().unwrap();
        appends
            .iter()
            .filter(|op| {
                matches!(op, Operation::Append { log: l, .. } if l == log)
            })
            .count()
    }

    #[allow(dead_code)]
    pub fn unauthorized_appends(&self) -> usize {
        *self.shared.refused.lock().unwrap()
    }

    pub fn mailbox(&self) -> Box<dyn Mailbox> {
        Box::new(Direct(self.shared.clone()))
    }

    /// A fixture on a stored server: its vault and its TLS identity
    /// (`identity.json` beside the vault), as a sample keeps them.
    #[allow(dead_code)]
    pub fn open_server(
        root: TempDir,
        server: &std::path::Path,
    ) -> Result<Self> {
        let vault = Vault::open(&server.join("vault"), PASSWORD)?;
        let mut service = QueueService::new(vault, None)?;
        service.set_clock(clock);
        let text = std::fs::read(server.join("identity.json"))?;
        let (certificate, private_key): (Vec<u8>, Vec<u8>) =
            serde_json::from_slice(&text)?;
        let identity = Identity {
            certificate,
            private_key: Zeroizing::new(private_key),
        };
        let shared = Shared::with_identity(service, identity)?;
        Ok(Self {
            root,
            shared,
            enrollment: Fixed([0; 32]),
            others: Arc::default(),
        })
    }

    /// Closes the services and gives the directory of the fixture. Each
    /// client of it must be dropped first, so that the vaults close.
    #[allow(dead_code)]
    pub fn into_root(self) -> TempDir {
        let Self { root, shared, others, .. } = self;
        drop((shared, others));
        root
    }

    /// Writes the TLS identity of the first service, for a sample.
    #[allow(dead_code)]
    pub fn write_identity(&self, path: &std::path::Path) -> Result<()> {
        let identity = &self.shared.identity;
        let pair =
            (identity.certificate.clone(), identity.private_key.to_vec());
        std::fs::write(path, serde_json::to_vec(&pair)?)?;
        Ok(())
    }

    pub fn connection(&self) -> ConnectionInfo {
        ConnectionInfo {
            endpoint: "127.0.0.1:1".into(),
            pin: self.shared.pin(),
        }
    }

    pub fn client(&self, name: &str) -> Result<Client> {
        let vault = Vault::create(&self.root.path().join(name), PASSWORD)?;
        Client::initialize(
            vault,
            self.connector(),
            self.connection(),
            self.enrollment.clone(),
        )
    }

    /// Changes the stored client state of a closed profile.
    pub fn edit_state(
        &self,
        name: &str,
        change: impl FnOnce(&mut serde_json::Value),
    ) -> Result<()> {
        let path = self.root.path().join(name);
        let mut vault = Vault::open(&path, PASSWORD)?;
        vault.transaction(|conn| {
            let mut state: serde_json::Value =
                im_core::vault::record_get(conn, "client-state-v2")?
                    .unwrap();
            change(&mut state);
            im_core::vault::record_put(conn, "client-state-v2", &state)
        })
    }

    pub fn reopen(&self, name: &str) -> Result<Client> {
        Client::open(
            Vault::open(&self.root.path().join(name), PASSWORD)?,
            self.connector(),
        )
    }

    /// Reopens a client whose server shows it a different history.
    #[allow(dead_code)]
    pub fn reopen_lying(&self, name: &str, lie: Lie) -> Result<Client> {
        Client::open(
            Vault::open(&self.root.path().join(name), PASSWORD)?,
            im_core::client::single(Box::new(Lying {
                inner: Direct(self.shared.clone()),
                lie,
                hidden: false,
            })),
        )
    }

    /// Reopens a client whose server changes each key list.
    pub fn reopen_tampered(
        &self,
        name: &str,
        change: fn(&mut Reply),
    ) -> Result<Client> {
        Client::open(
            Vault::open(&self.root.path().join(name), PASSWORD)?,
            im_core::client::single(Box::new(Tampering {
                inner: Direct(self.shared.clone()),
                change,
            })),
        )
    }

    /// Gives a closed profile a registration on the first service, as
    /// a voucher gives it, in place of the enrollment secret.
    pub fn register(&self, name: &str) -> Result<()> {
        let secret: Token = Fixed(random_bytes()?);
        let (blinded, _state) = im_token::blind(&mut rand::rngs::OsRng)?;
        let mut service = self.shared.service.lock().unwrap();
        let right = service.add_voucher()?;
        let response = service.handle(Request {
            version: im_wire::PROTOCOL_VERSION,
            request_id: 1,
            operation: Operation::Redeem {
                right,
                secret: secret.clone(),
                blinded: vec![blinded],
            },
        });
        drop(service);
        assert!(matches!(response.outcome, Outcome::Ok(_)));
        self.edit_state(name, |state| {
            let gateway = state["gateways"][0].as_object_mut().unwrap();
            gateway.remove("enrollment");
            gateway.insert(
                "registration".into(),
                serde_json::to_value(&secret).unwrap(),
            );
        })
    }

    /// A new voucher code of the first service. The code is good for
    /// one use.
    pub fn voucher(&self) -> String {
        let right = self.shared.service.lock().unwrap().add_voucher();
        VoucherCode {
            endpoint: self.connection().endpoint,
            pin: self.shared.pin(),
            right: right.unwrap(),
        }
        .encode()
        .to_string()
    }

    /// A new profile whose first gateway comes from a new voucher.
    pub fn voucher_client(&self, name: &str) -> Result<Client> {
        self.client_from_voucher(name, &self.voucher())
    }

    /// A new profile whose first gateway comes from `code`.
    pub fn client_from_voucher(
        &self,
        name: &str,
        code: &str,
    ) -> Result<Client> {
        let vault = Vault::create(&self.root.path().join(name), PASSWORD)?;
        Client::initialize_with_voucher(vault, self.connector(), code)
    }

    /// A new profile from a new voucher, whose first service shows it
    /// the key lists that `change` makes.
    pub fn voucher_client_replacing(
        &self,
        name: &str,
        change: impl Fn(&mut Reply) + Send + Sync + 'static,
    ) -> Result<Client> {
        let change: Arc<dyn Fn(&mut Reply) + Send + Sync> =
            Arc::new(change);
        let mut inner = self.connector();
        let pin = self.shared.pin();
        let connector = move |connection: &ConnectionInfo| {
            let mailbox = inner.connect(connection)?;
            Ok(if connection.pin == pin {
                Box::new(Replacing {
                    inner: mailbox,
                    change: change.clone(),
                }) as Box<dyn Mailbox>
            } else {
                mailbox
            })
        };
        let vault = Vault::create(&self.root.path().join(name), PASSWORD)?;
        Client::initialize_with_voucher(
            vault,
            Box::new(connector),
            &self.voucher(),
        )
    }

    /// The stored client state of a closed profile.
    pub fn read_state(&self, name: &str) -> Result<serde_json::Value> {
        let mut vault =
            Vault::open(&self.root.path().join(name), PASSWORD)?;
        vault.transaction(|conn| {
            Ok(im_core::vault::record_get(conn, "client-state-v2")?
                .unwrap())
        })
    }

    /// The record of the last append.
    #[allow(dead_code)]
    pub fn last_record(&self) -> Blob {
        match self.shared.appends.lock().unwrap().last() {
            Some(Operation::Append { record, .. }) => record.clone(),
            _ => panic!("no append"),
        }
    }

    /// A direct chat between two new clients, ready on both sides.
    pub fn pair(&self) -> Result<(Client, Client, String, String)> {
        let mut alice = self.client("a")?;
        let mut bob = self.client("b")?;
        let code = alice.create_contact(&named("Chat"))?;
        let bob_chat = bob.join(&code)?;
        pump(&mut alice, &mut bob)?;
        let alice_chat = alice.snapshot()?.chats[0].id.clone();
        Ok((alice, bob, alice_chat, bob_chat))
    }
}

pub fn pump(alice: &mut Client, bob: &mut Client) -> Result<()> {
    for _ in 0..4 {
        alice.sync()?;
        bob.sync()?;
    }
    Ok(())
}

pub mod devices;
