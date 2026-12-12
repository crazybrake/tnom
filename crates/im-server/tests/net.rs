//! The async connection layer of tnomd: tasks, the wait of `watch`,
//! the connection limit, and the idle timeout, over real TLS.
use im_core::mailbox::Mailbox;
use im_core::vault::Vault;
use im_net::{Connector, RemoteMailbox, TlsConnector};
use im_server::net::{serve, NetCounters, NetSettings};
use im_server::QueueService;
use im_wire::{
    Blob, Fixed, Hash, LogId, Operation, Reply, Token, WatchLog,
};
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const PASSWORD: &[u8] = b"net test password";
const ENROLLMENT: Token = Fixed([1; 32]);

struct Server {
    _dir: TempDir,
    endpoint: String,
    pin: Token,
    counters: Arc<NetCounters>,
}

fn start(max_connections: usize, idle: Duration) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let vault =
        Vault::create(&dir.path().join("profile"), PASSWORD).unwrap();
    let service = QueueService::new(vault, Some(ENROLLMENT)).unwrap();
    let key =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()])
            .unwrap();
    let cert = key.cert.der().to_vec();
    let pin = Fixed(Sha256::digest(&cert).into());
    let config =
        im_net::server_config(cert, key.signing_key.serialize_der())
            .unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    listener.set_nonblocking(true).unwrap();
    let counters = Arc::new(NetCounters::default());
    let shared = counters.clone();
    let settings = NetSettings { max_connections, idle_timeout: idle };
    let service = Arc::new(Mutex::new(service));
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener =
                tokio::net::TcpListener::from_std(listener).unwrap();
            let never = std::future::pending::<()>();
            let _ =
                serve(listener, config, service, settings, shared, never)
                    .await;
        });
    });
    Server { _dir: dir, endpoint, pin, counters }
}

fn connect(server: &Server) -> RemoteMailbox {
    RemoteMailbox::connect(&server.endpoint, server.pin.clone()).unwrap()
}

fn hash(token: &Token) -> Hash {
    Fixed(Sha256::digest(token.0).into())
}

const READ: Token = Fixed([2; 32]);
const WRITE: Token = Fixed([3; 32]);

fn log(mailbox: &mut RemoteMailbox) -> LogId {
    let reply = mailbox
        .request(Operation::CreateLog {
            enrollment: Some(ENROLLMENT),
            token: None,
            read_hash: hash(&READ),
            write_hash: hash(&WRITE),
            manage_hash: hash(&Fixed([4; 32])),
            kind: None,
        })
        .unwrap();
    let Reply::Log { log } = reply else { panic!() };
    log
}

fn append(mailbox: &mut RemoteMailbox, log: &LogId) {
    let reply = mailbox
        .request(Operation::Append {
            log: log.clone(),
            write: WRITE,
            record: Blob::new(vec![7; 10]).unwrap(),
            record_hash: None,
        })
        .unwrap();
    assert!(matches!(reply, Reply::Appended { .. }));
}

fn watch(
    mailbox: &mut RemoteMailbox,
    log: &LogId,
    wait: u32,
) -> Vec<LogId> {
    watch_after(mailbox, log, 0, wait)
}

fn watch_after(
    mailbox: &mut RemoteMailbox,
    log: &LogId,
    after: u64,
    wait: u32,
) -> Vec<LogId> {
    let logs = vec![WatchLog { log: log.clone(), read: READ, after }];
    match mailbox.request(Operation::Watch { logs, wait }).unwrap() {
        Reply::Changed { logs } => logs,
        other => panic!("{other:?}"),
    }
}

// The first watch of a connection names each log at once: the server
// cannot know what the client missed before it.
fn primed(server: &Server, log: &LogId) -> RemoteMailbox {
    let mut client = connect(server);
    assert_eq!(watch(&mut client, log, 1), vec![log.clone()]);
    client
}

#[test]
fn a_delete_between_two_watches_wakes_the_next() {
    let server = start(64, Duration::from_secs(60));
    let mut writer = connect(&server);
    let log = log(&mut writer);
    append(&mut writer, &log);
    let mut watcher = connect(&server);
    assert_eq!(watch_after(&mut watcher, &log, 1, 1), vec![log.clone()]);
    // a write that moves no seq, between this answer and the next watch
    writer
        .request(Operation::DeleteRecord {
            log: log.clone(),
            seq: 1,
            token: Fixed([4; 32]),
        })
        .unwrap();
    let started = Instant::now();
    assert_eq!(watch_after(&mut watcher, &log, 1, 5), vec![log]);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_request_works_over_the_async_server() {
    let server = start(64, Duration::from_secs(60));
    let mut client = connect(&server);
    let reply = client.request(Operation::Hello {}).unwrap();
    let Reply::Hello { features, .. } = reply else { panic!() };
    assert!(features.contains(&"watch-v1".to_owned()));
}

#[test]
fn a_watch_wakes_on_an_append_from_another_connection() {
    let server = start(64, Duration::from_secs(60));
    let mut writer = connect(&server);
    let log = log(&mut writer);
    let mut watcher = primed(&server, &log);
    let watched = log.clone();
    let started = Instant::now();
    let waiting = thread::spawn(move || watch(&mut watcher, &watched, 8));
    thread::sleep(Duration::from_millis(500));
    append(&mut writer, &log);
    let changed = waiting.join().unwrap();
    assert_eq!(changed, vec![log]);
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_watch_ends_at_its_wait() {
    let server = start(64, Duration::from_secs(60));
    let mut client = connect(&server);
    let log = log(&mut client);
    let mut client = primed(&server, &log);
    let started = Instant::now();
    assert!(watch(&mut client, &log, 1).is_empty());
    assert!(started.elapsed() >= Duration::from_millis(900));
}

#[test]
fn a_closed_watch_frees_its_slot() {
    let server = start(2, Duration::from_secs(60));
    let mut first = connect(&server);
    let log = log(&mut first);
    drop(first);
    let mut watcher = primed(&server, &log);
    watcher
        .set_deadline(Some(Instant::now() + Duration::from_millis(500)));
    let logs = vec![WatchLog { log, read: READ, after: 0 }];
    assert!(watcher.request(Operation::Watch { logs, wait: 30 }).is_err());
    drop(watcher);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(server.counters.active.load(Ordering::Acquire), 0);
}

#[test]
fn the_connection_limit_refuses_the_next() {
    let server = start(2, Duration::from_secs(60));
    let mut a = connect(&server);
    let mut b = connect(&server);
    a.request(Operation::Hello {}).unwrap();
    b.request(Operation::Hello {}).unwrap();
    let third =
        RemoteMailbox::connect(&server.endpoint, server.pin.clone())
            .and_then(|mut c| c.request(Operation::Hello {}));
    assert!(third.is_err());
    assert!(server.counters.rejected.load(Ordering::Acquire) >= 1);
}

#[test]
fn an_idle_connection_closes_at_the_idle_timeout() {
    let server = start(64, Duration::from_millis(500));
    let mut client = connect(&server);
    client.request(Operation::Hello {}).unwrap();
    thread::sleep(Duration::from_millis(1200));
    assert!(client.request(Operation::Hello {}).is_err());
}

#[test]
fn five_hundred_waiting_watches_run_no_request() {
    let server = start(1000, Duration::from_secs(60));
    let mut writer = connect(&server);
    let log = log(&mut writer);
    let mut waiting = Vec::new();
    // the wait outlasts the connects of all clients: on a slow machine
    // they take seconds, and an early watch must not end in the check
    for _ in 0..500 {
        let mut client = primed(&server, &log);
        let log = log.clone();
        waiting.push(thread::spawn(move || watch(&mut client, &log, 30)));
    }
    // each watch waits after its first check: the server ran the log,
    // the 500 primed watches, and the 500 waiting ones
    let ready = 1 + 500 + 500;
    let started = Instant::now();
    while server.counters.requests.load(Ordering::Acquire) < ready
        && started.elapsed() < Duration::from_secs(20)
    {
        thread::sleep(Duration::from_millis(50));
    }
    let before = server.counters.requests.load(Ordering::Acquire);
    assert_eq!(before, ready, "each watch ran its first check");
    thread::sleep(Duration::from_secs(2));
    let after = server.counters.requests.load(Ordering::Acquire);
    assert_eq!(before, after, "requests ran while the watches waited");
    assert!(server.counters.active.load(Ordering::Acquire) >= 500);
    append(&mut writer, &log);
    for handle in waiting {
        assert_eq!(handle.join().unwrap(), vec![log.clone()]);
    }
}

#[test]
fn a_client_that_does_not_read_is_closed_at_the_idle_timeout() {
    let server = start(64, Duration::from_millis(800));
    let mut writer = connect(&server);
    let log = log(&mut writer);
    for _ in 0..8 {
        writer
            .request(Operation::Append {
                log: log.clone(),
                write: WRITE,
                record: Blob::new(vec![7; 100_000]).unwrap(),
                record_hash: None,
            })
            .unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut channel = TlsConnector
        .connect_deadline(&server.endpoint, server.pin.clone(), deadline)
        .unwrap();
    // large replies that the client never reads, until the writes stall
    let fetch = im_wire::Request {
        version: im_wire::PROTOCOL_VERSION,
        request_id: 1,
        operation: Operation::Fetch {
            log,
            read: READ,
            after: 0,
            limit: im_wire::MAX_FETCH,
        },
    };
    for _ in 0..200 {
        if im_wire::write_frame(&mut channel, &fetch).is_err() {
            break;
        }
    }
    // the connection stays open: only the timeout of the server can
    // free its task
    let started = Instant::now();
    while server.counters.active.load(Ordering::Acquire) > 0
        && started.elapsed() < Duration::from_secs(5)
    {
        thread::sleep(Duration::from_millis(100));
    }
    // the writer closed at its idle timeout, the stalled one too
    assert_eq!(server.counters.active.load(Ordering::Acquire), 0);
    drop((channel, writer));
}

#[test]
fn an_unknown_operation_gets_invalid_and_the_connection_stays() {
    use std::io::Write;
    let server = start(64, Duration::from_secs(60));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut channel = TlsConnector
        .connect_deadline(&server.endpoint, server.pin.clone(), deadline)
        .unwrap();
    let unknown =
        br#"{"version":4,"request_id":7,"operation":{"kind":"no_such"}}"#;
    channel.write_all(&(unknown.len() as u32).to_be_bytes()).unwrap();
    channel.write_all(unknown).unwrap();
    let hello = im_wire::Request {
        version: im_wire::PROTOCOL_VERSION,
        request_id: 8,
        operation: Operation::Hello {},
    };
    im_wire::write_frame(&mut channel, &hello).unwrap();
    let first: im_wire::Response =
        im_wire::read_frame(&mut channel).unwrap();
    assert_eq!(first.request_id, 7);
    assert!(matches!(
        first.outcome,
        im_wire::Outcome::Error(im_wire::Code::Invalid)
    ));
    let second: im_wire::Response =
        im_wire::read_frame(&mut channel).unwrap();
    assert!(matches!(
        second.outcome,
        im_wire::Outcome::Ok(Reply::Hello { .. })
    ));
}
