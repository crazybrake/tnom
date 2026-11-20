use anyhow::{anyhow, ensure, Context, Result};
use im_core::{
    client::{
        ChatId, Client, ConnectionInfo, Delivery, Setup, Verification,
    },
    vault::{random_bytes, record_put, Vault},
};
use im_net::{accept, server_config, RemoteMailbox};
use im_server::QueueService;
use im_wire::{read_frame, write_frame, Fixed, Request, Token};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    net::TcpListener,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tempfile::tempdir;

const PASSWORD: &[u8] = b"synthetic TLS integration password";
const TLS_RECORD: &str = "evidence.tls";
type TlsMaterial = (Vec<u8>, Vec<u8>);

struct RunningService {
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<Result<usize>>>,
}

impl RunningService {
    fn start(
        listener: TcpListener,
        service: QueueService,
        material: TlsMaterial,
    ) -> Result<Self> {
        listener.set_nonblocking(true)?;
        let config = server_config(material.0, material.1)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let service = Arc::new(Mutex::new(service));
        let task = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(60);
            let mut workers = Vec::new();
            let mut accept_error = false;
            while workers.len() < 2 && !stopped.load(Ordering::Acquire) {
                if Instant::now() >= deadline {
                    accept_error = true;
                    break;
                }
                let stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(error)
                        if error.kind() == ErrorKind::WouldBlock =>
                    {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(_) => {
                        accept_error = true;
                        break;
                    }
                };
                stream.set_nonblocking(false)?;
                let config = config.clone();
                let service = service.clone();
                workers.push(thread::spawn(move || -> Result<usize> {
                    let mut stream = accept(stream, config)?;
                    let mut requests = 0;
                    while requests < 512 {
                        stream.begin_frame()?;
                        let request =
                            match read_frame::<_, Request>(&mut stream) {
                                Ok(request) => request,
                                Err(_) => return Ok(requests),
                            };
                        let response = service
                            .lock()
                            .map_err(|_| anyhow!("service lock failed"))?
                            .handle(request);
                        write_frame(&mut stream, &response)?;
                        requests += 1;
                    }
                    Err(anyhow!("connection request limit reached"))
                }));
            }
            let connections = workers.len();
            let mut requests = 0;
            let mut worker_error = false;
            for worker in workers {
                match worker.join() {
                    Ok(Ok(count)) => requests += count,
                    _ => worker_error = true,
                }
            }
            ensure!(!accept_error, "bounded listener failed");
            ensure!(!worker_error, "TLS service worker failed");
            ensure!(connections == 2, "expected two real TLS connections");
            Ok(requests)
        });
        Ok(Self { stop, task: Some(task) })
    }

    fn finish(mut self) -> Result<usize> {
        self.stop.store(true, Ordering::Release);
        self.task
            .take()
            .unwrap()
            .join()
            .map_err(|_| anyhow!("TLS service thread failed"))?
    }
}

impl Drop for RunningService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

fn client(
    vault: Vault,
    connection: &ConnectionInfo,
    enrollment: &Token,
) -> Result<Client> {
    let mailbox = RemoteMailbox::connect(
        &connection.endpoint,
        connection.pin.clone(),
    )?;
    Client::initialize(
        vault,
        im_core::client::single(Box::new(mailbox)),
        connection.clone(),
        enrollment.clone(),
    )
    .context("initialize TLS client")
}

fn reopen(vault: Vault) -> Result<Client> {
    let connection = Client::connection(&vault)?
        .ok_or_else(|| anyhow!("saved connection missing"))?;
    let mailbox =
        RemoteMailbox::connect(&connection.endpoint, connection.pin)?;
    Client::open(vault, im_core::client::single(Box::new(mailbox)))
        .context("reopen TLS client")
}

fn delivery(client: &Client, id: &str) -> Result<Delivery> {
    client.snapshot()?.chats[0]
        .messages
        .iter()
        .find(|message| message.id == id)
        .map(|message| message.delivery)
        .ok_or_else(|| anyhow!("expected message missing"))
}

fn exchange(
    sender: &mut Client,
    recipient: &mut Client,
    chat: &ChatId,
    text: &str,
) -> Result<()> {
    let count = recipient.snapshot()?.chats[0].messages.len();
    let id = sender.send(chat.clone(), text)?;
    assert_eq!(delivery(sender, &id)?, Delivery::Queued);
    sender.sync().context("submit text over TLS")?;
    assert_eq!(delivery(sender, &id)?, Delivery::ServerAccepted);
    assert_eq!(recipient.snapshot()?.chats[0].messages.len(), count);
    recipient.sync().context("receive text over TLS")?;
    let snapshot = recipient.snapshot()?;
    let messages = &snapshot.chats[0].messages;
    assert_eq!(messages.len(), count + 1);
    let incoming = messages
        .iter()
        .find(|message| message.id == id)
        .ok_or_else(|| anyhow!("received message missing"))?;
    assert!(!incoming.outgoing);
    assert!(incoming.text == text);
    assert_eq!(delivery(sender, &id)?, Delivery::ServerAccepted);
    sender.sync().context("receive receipt over TLS")?;
    assert_eq!(delivery(sender, &id)?, Delivery::PeerReceived);
    Ok(())
}

fn no_plaintext_files(root: &Path, markers: &[&[u8]]) -> Result<()> {
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_dir() {
            no_plaintext_files(&path, markers)?;
            continue;
        }
        let bytes = fs::read(path)?;
        for marker in markers {
            assert!(
                !bytes.windows(marker.len()).any(|part| part == *marker),
                "private marker appeared in application files"
            );
        }
    }
    Ok(())
}

#[test]
fn real_tls_chat_receipts_and_all_profiles_survive_service_restart(
) -> Result<()> {
    let root = tempdir()?;
    let service_path = root.path().join("service");
    let mut vault = Vault::create(&service_path, PASSWORD)?;
    let generated = rcgen::generate_simple_self_signed(vec![
        "localhost".into(),
        "127.0.0.1".into(),
    ])?;
    let material = (
        generated.cert.der().to_vec(),
        generated.signing_key.serialize_der(),
    );
    vault.transaction(|conn| record_put(conn, TLS_RECORD, &material))?;
    let pin = Fixed(Sha256::digest(&material.0).into());
    let enrollment = Fixed(random_bytes()?);
    let queue = QueueService::new(vault, Some(enrollment.clone()))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let connection = ConnectionInfo {
        endpoint: format!("tls://{}", listener.local_addr()?),
        pin: pin.clone(),
    };
    let alice_vault = Vault::create(&root.path().join("alice"), PASSWORD)?;
    let bob_vault = Vault::create(&root.path().join("bob"), PASSWORD)?;
    let server =
        RunningService::start(listener.try_clone()?, queue, material)?;
    let mut alice = client(alice_vault, &connection, &enrollment)?;
    let mut bob = client(bob_vault, &connection, &enrollment)?;
    let invitation = alice
        .create_contact(&im_core::client::NewDirect {
            name: "Chat".into(),
            note: None,
        })
        .context("create TLS contact code")?;
    let bob_chat = bob.join(&invitation).context("join over TLS")?;
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    assert!(bob.send(bob_chat.clone(), "blocked before setup").is_err());
    assert_eq!(alice.snapshot()?.chats[0].setup, Setup::Pending);
    alice.sync().context("accept the join over TLS")?;
    assert_eq!(alice.snapshot()?.chats[0].setup, Setup::Ready);
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Pending);
    bob.sync().context("receive the welcome over TLS")?;
    assert_eq!(bob.snapshot()?.chats[0].setup, Setup::Ready);
    let alice_chat = alice.snapshot()?.chats[0].id.clone();
    let code = alice.snapshot()?.chats[0].verification_code.clone();
    assert!(code == bob.snapshot()?.chats[0].verification_code);
    alice.verify(alice_chat.clone(), &code)?;
    bob.verify(bob_chat.clone(), &code)?;
    exchange(
        &mut alice,
        &mut bob,
        &alice_chat,
        "TLS private synthetic outbound: Привет",
    )?;
    exchange(
        &mut bob,
        &mut alice,
        &bob_chat,
        "TLS private synthetic return text",
    )?;
    let pending_a = alice
        .send(alice_chat.clone(), "TLS durable pending text from Alice")?;
    alice.sync().context("persist pending envelope over TLS")?;
    assert_eq!(delivery(&alice, &pending_a)?, Delivery::ServerAccepted);
    let pending_b =
        bob.send(bob_chat.clone(), "TLS durable pending text from Bob")?;
    alice.set_draft(alice_chat.clone(), "TLS durable unsent draft")?;
    drop((alice, bob, invitation, enrollment));
    assert!(server.finish()? > 0);

    let vault = Vault::open(&service_path, PASSWORD)?;
    let material: TlsMaterial = vault
        .get(TLS_RECORD)?
        .ok_or_else(|| anyhow!("saved TLS material missing"))?;
    let restored_pin: [u8; 32] = Sha256::digest(&material.0).into();
    assert!(restored_pin == pin.0);
    let queue = QueueService::new(vault, None)?;
    let alice_vault = Vault::open(&root.path().join("alice"), PASSWORD)?;
    let bob_vault = Vault::open(&root.path().join("bob"), PASSWORD)?;
    let server =
        RunningService::start(listener.try_clone()?, queue, material)?;
    let mut alice = reopen(alice_vault)?;
    let mut bob = reopen(bob_vault)?;
    let a = alice.snapshot()?.chats.remove(0);
    let b = bob.snapshot()?.chats.remove(0);
    assert_eq!(a.verification, Verification::Verified);
    assert_eq!(b.verification, Verification::Verified);
    assert!(a.verification_code == code && b.verification_code == code);
    assert!(a.draft == "TLS durable unsent draft");
    assert_eq!(a.messages.len(), 3);
    assert_eq!(b.messages.len(), 3);
    assert_eq!(delivery(&alice, &pending_a)?, Delivery::ServerAccepted);
    assert_eq!(delivery(&bob, &pending_b)?, Delivery::Queued);
    for _ in 0..3 {
        alice.sync().context("resume Alice delivery over TLS")?;
        bob.sync().context("resume Bob delivery over TLS")?;
    }
    assert_eq!(delivery(&alice, &pending_a)?, Delivery::PeerReceived);
    assert_eq!(delivery(&bob, &pending_b)?, Delivery::PeerReceived);
    assert_eq!(alice.snapshot()?.chats[0].messages.len(), 4);
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 4);
    exchange(
        &mut alice,
        &mut bob,
        &alice_chat,
        "TLS private text after full restart",
    )?;
    exchange(
        &mut bob,
        &mut alice,
        &bob_chat,
        "TLS private reply after full restart",
    )?;
    assert_eq!(alice.snapshot()?.chats[0].messages.len(), 6);
    assert_eq!(bob.snapshot()?.chats[0].messages.len(), 6);
    drop((alice, bob));
    assert!(server.finish()? > 0);
    no_plaintext_files(
        root.path(),
        &[
            b"TLS private synthetic outbound",
            b"TLS private synthetic return text",
            b"TLS durable pending text from Alice",
            b"TLS durable pending text from Bob",
            b"TLS durable unsent draft",
            b"TLS private text after full restart",
            b"TLS private reply after full restart",
        ],
    )?;
    Ok(())
}
