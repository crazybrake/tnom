//! Two `Session` values on one profile, as `tnom` and `tnom-gui` use it.
//! The sessions use the real worker, real TLS, and a real queue service.

use anyhow::{anyhow, ensure, Context, Result};
use im_app::action::Action;
use im_app::session::Session;
use im_app::state::Phase;
use im_app::worker::{SetupInput, UnlockFailure};
use im_core::{
    client::{Client, ConnectionInfo, Delivery, NewDirect, Setup},
    mailbox::{Mailbox, ServiceError},
    vault::{random_bytes, Vault},
};
use im_net::{accept, server_config, RemoteMailbox};
use im_server::QueueService;
use im_wire::{
    read_frame, voucher::VoucherCode, write_frame, Fixed, Operation,
    Reply, Request, Token,
};
use sha2::{Digest, Sha256};
use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use zeroize::Zeroizing;

const PASSWORD: &str = "synthetic shared profile password";
const BUSY: &str = "The profile is open in another client; close it first";

struct Server {
    root: TempDir,
    connection: ConnectionInfo,
    enrollment: Token,
    stop: Arc<AtomicBool>,
    service: Arc<Mutex<QueueService>>,
    fetch_gate: Arc<Mutex<Option<FetchGate>>>,
}

struct FetchGate {
    reached: mpsc::Sender<()>,
    release: mpsc::Receiver<()>,
}

impl Server {
    fn start() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let vault = Vault::create(
            &root.path().join("server"),
            PASSWORD.as_bytes(),
        )?;
        let generated = rcgen::generate_simple_self_signed(vec![
            "localhost".into(),
            "127.0.0.1".into(),
        ])?;
        let cert = generated.cert.der().to_vec();
        let key = Zeroizing::new(generated.signing_key.serialize_der());
        let config = server_config(cert.clone(), key.to_vec())?;
        let enrollment: Token = Fixed(random_bytes()?);
        let mut queue =
            QueueService::new(vault, Some(enrollment.clone()))?;
        queue.set_identity(cert.clone(), key)?;
        let service = Arc::new(Mutex::new(queue));
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let connection = ConnectionInfo {
            endpoint: format!("tls://{}", listener.local_addr()?),
            pin: Fixed(Sha256::digest(&cert).into()),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let fetch_gate = Arc::new(Mutex::new(None::<FetchGate>));
        let gate = fetch_gate.clone();
        let shared = service.clone();
        thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let config = config.clone();
                let service = shared.clone();
                let gate = gate.clone();
                thread::spawn(move || -> Result<()> {
                    let mut stream = accept(stream, config)?;
                    loop {
                        stream.begin_frame()?;
                        let request: Request = read_frame(&mut stream)?;
                        let fetch = matches!(
                            request.operation,
                            Operation::Fetch { .. }
                        );
                        let response = service
                            .lock()
                            .map_err(|_| anyhow!("lock failed"))?
                            .handle(request);
                        if fetch {
                            let pending = gate.lock().unwrap().take();
                            if let Some(pending) = pending {
                                let _ = pending.reached.send(());
                                let _ = pending.release.recv();
                            }
                        }
                        write_frame(&mut stream, &response)?;
                    }
                });
            }
        });
        Ok(Self {
            root,
            connection,
            enrollment,
            stop,
            service,
            fetch_gate,
        })
    }

    fn profile(&self) -> PathBuf {
        self.root.path().join("profile")
    }

    fn setup(&self) -> SetupInput {
        SetupInput {
            connection: self.connection.clone(),
            enrollment: self.enrollment.clone(),
        }
    }

    fn hold_next_fetch(&self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (reached, observed) = mpsc::channel();
        let (release, released) = mpsc::channel();
        *self.fetch_gate.lock().unwrap() =
            Some(FetchGate { reached, release: released });
        (observed, release)
    }

    fn voucher(&self) -> Result<String> {
        Ok(VoucherCode {
            endpoint: self.connection.endpoint.clone(),
            pin: self.connection.pin.clone(),
            right: self.service.lock().unwrap().add_voucher()?,
        }
        .encode()
        .to_string())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn password() -> Zeroizing<String> {
    Zeroizing::new(PASSWORD.to_owned())
}

/// Ticks until the condition is true, for at most 10 seconds.
fn wait(session: &mut Session, done: impl Fn(&Session) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        session.tick();
        if done(session) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

fn is_open(session: &Session) -> bool {
    matches!(session.state.phase, Phase::Open)
        && session.state.active_chat().is_some()
}

/// A first start: creates the profile, one contact chat, and quits.
fn first_session(server: &Server) -> Result<Session> {
    let mut session = Session::new(server.profile(), false)?;
    session.perform(Action::Unlock {
        password: password(),
        setup: Some(server.setup().into()),
    });
    assert!(wait(&mut session, |s| matches!(s.state.phase, Phase::Open)));
    session.perform(Action::Contact(im_core::client::NewDirect {
        name: "Chat".into(),
        note: None,
    }));
    assert!(wait(&mut session, is_open), "no chat after /contact");
    Ok(session)
}

fn quit(session: &mut Session) {
    session.perform(Action::Quit);
    assert!(wait(session, |s| matches!(s.state.phase, Phase::Stopped)));
}

/// Opens an existing profile; the lock may need a moment after a quit.
fn reopen(path: &Path) -> Result<Session> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let mut session = Session::new(path.to_owned(), false)?;
        session
            .perform(Action::Unlock { password: password(), setup: None });
        assert!(wait(&mut session, |s| {
            matches!(s.state.phase, Phase::Open)
                || s.state.unlock_failure.is_some()
        }));
        if matches!(session.state.phase, Phase::Open)
            || Instant::now() > end
        {
            return Ok(session);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn two_sessions_on_one_profile_take_turns() -> Result<()> {
    let server = Server::start()?;
    let mut first = first_session(&server)?;
    let chat = first.state.active_chat().unwrap().id.clone();

    let mut second = Session::new(server.profile(), false)?;
    second.perform(Action::Unlock { password: password(), setup: None });
    assert!(wait(&mut second, |s| s.state.unlock_failure.is_some()));
    assert_eq!(second.state.unlock_failure, Some(UnlockFailure::Busy));
    let notice = second.state.notice.as_ref().unwrap();
    assert_eq!(notice.text, BUSY);
    assert!(notice.error);
    drop(second);

    quit(&mut first);
    drop(first);
    let third = reopen(&server.profile())?;
    assert!(matches!(third.state.phase, Phase::Open));
    let chats = &third.state.active_chat().unwrap().id;
    assert_eq!(chats, &chat);
    Ok(())
}

#[test]
fn a_draft_from_one_client_is_in_the_other() -> Result<()> {
    let server = Server::start()?;
    let mut first = first_session(&server)?;
    let chat = first.state.active_chat().unwrap().id.clone();
    first.perform(Action::EditDraft(Zeroizing::new("half".into())));
    first.tick();
    quit(&mut first);
    drop(first);
    let second = reopen(&server.profile())?;
    assert!(matches!(second.state.phase, Phase::Open));
    assert_eq!(second.state.draft(&chat), "half");
    Ok(())
}

/// A mailbox that connects again once when the server closed an idle
/// connection, as the `LazyMailbox` of the apps does. A test server
/// closes a connection after 10 s with no request, and the setup of a
/// slow machine keeps a client idle that long.
struct Reconnecting {
    connection: ConnectionInfo,
    remote: Option<RemoteMailbox>,
}

impl Reconnecting {
    fn send(&mut self, operation: Operation) -> Result<Reply> {
        let remote = match self.remote.as_mut() {
            Some(remote) => remote,
            None => self.remote.insert(RemoteMailbox::connect(
                &self.connection.endpoint,
                self.connection.pin.clone(),
            )?),
        };
        let result = remote.request(operation);
        // a refusal of the server keeps the connection; any other
        // error leaves it unusable
        if result.as_ref().is_err_and(|e| !e.is::<ServiceError>()) {
            self.remote = None;
        }
        result
    }
}

impl Mailbox for Reconnecting {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let reused = self.remote.is_some();
        let result = self.send(operation.clone());
        if reused && self.remote.is_none() {
            return self.send(operation);
        }
        result
    }
}

fn tls_client(path: &Path, server: &Server) -> Result<Client> {
    let connector: Box<dyn im_core::client::Connector> =
        Box::new(|connection: &ConnectionInfo| {
            let mailbox = Reconnecting {
                connection: connection.clone(),
                remote: None,
            };
            Ok(Box::new(mailbox) as Box<dyn Mailbox>)
        });
    Client::initialize_with_voucher(
        Vault::create(path, PASSWORD.as_bytes())?,
        connector,
        &server.voucher()?,
    )
}

#[derive(Debug)]
struct DuringFetch {
    saved: usize,
    healthy_delivery: bool,
}

fn measure_while_fetch_waits() -> Result<DuringFetch> {
    // the time of each setup step: a failed run on a CI runner shows
    // where the setup waits (a server closes a connection after 10 s
    // with no request)
    let begin = Instant::now();
    let step = |name: &str| {
        eprintln!("setup {name}: {} ms", begin.elapsed().as_millis());
    };
    let stalled = Server::start()?;
    let healthy = Server::start()?;
    step("servers");
    let mut sender = tls_client(&stalled.profile(), &stalled)?;
    step("sender");
    let mut first_peer =
        tls_client(&stalled.root.path().join("peer"), &stalled)?;
    step("first peer");
    let mut second_peer = tls_client(&healthy.profile(), &healthy)?;
    step("second peer");
    let healthy_id = sender
        .redeem(&healthy.voucher()?)
        .context("register at the healthy gateway")?;
    step("redeem");
    ensure!(
        sender
            .snapshot()?
            .gateways
            .iter()
            .filter(|g| g.registered)
            .count()
            == 2,
        "expected two registered gateways"
    );
    let make_chat = |sender: &mut Client, peer: &mut Client, gateway| {
        let invite = sender.create_contact_on(
            gateway,
            &NewDirect { name: "Fixture chat".into(), note: None },
        )?;
        step("contact code");
        let own = sender.snapshot()?.chats.last().unwrap().id.clone();
        let other = peer.join(&invite)?;
        step("join");
        for _ in 0..6 {
            sender.sync()?;
            peer.sync()?;
        }
        step("syncs");
        ensure!(
            sender.snapshot()?.chats.iter().any(|chat| {
                chat.id == own && chat.setup == Setup::Ready
            }),
            "fixture chat is not ready"
        );
        Ok::<_, anyhow::Error>((own, other))
    };
    let (first, _) = make_chat(&mut sender, &mut first_peer, 0)
        .context("prepare the chat on the stalled gateway")?;
    let (second, second_remote) =
        make_chat(&mut sender, &mut second_peer, healthy_id)
            .context("prepare the chat on the healthy gateway")?;
    drop(sender);

    // Keep the reader open through the measurement to avoid affecting
    // the writer's cache when the reader closes.
    let reader =
        Vault::open_read_only(&stalled.profile(), PASSWORD.as_bytes())?;
    let (reached, release) = stalled.hold_next_fetch();
    let mut session = Session::new(stalled.profile(), false)?;
    session.perform(Action::Unlock { password: password(), setup: None });
    ensure!(wait(&mut session, is_open), "profile did not open");
    step("open");
    reached.recv_timeout(Duration::from_secs(5))?;
    step("first fetch");
    let started = Instant::now();
    for (id, text) in
        [(&first, "first payload"), (&second, "second payload")]
    {
        session.perform(Action::SelectChat(id.clone()));
        session.perform(Action::EditDraft(text.to_owned().into()));
        session.perform(Action::PreviewSend(text.to_owned().into()));
        ensure!(
            session.state.send_previews(id).len() == 1,
            "missing preview"
        );
    }

    let saved = |session: &Session| {
        session
            .state
            .snapshot
            .chats
            .iter()
            .filter(|chat| {
                (chat.id == first || chat.id == second)
                    && chat.messages.iter().any(|message| message.outgoing)
            })
            .count()
    };
    let healthy_delivery = |peer: &mut Client| -> Result<bool> {
        peer.sync()?;
        Ok(peer.snapshot()?.chats.iter().any(|chat| {
            chat.id == second_remote
                && chat.messages.iter().any(|message| {
                    !message.outgoing && message.text == "second payload"
                })
        }))
    };
    let mut observed_delivery = false;
    while started.elapsed() < Duration::from_millis(750) {
        session.tick();
        observed_delivery |= healthy_delivery(&mut second_peer)?;
        if saved(&session) == 2 && observed_delivery {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let stored: serde_json::Value = reader
        .get("client-state-v2")?
        .context("missing stored client state")?;
    let chats =
        stored["chats"].as_array().context("missing stored chats")?;
    let durable = [(&first, "first payload"), (&second, "second payload")]
        .into_iter()
        .map(|(id, text)| {
            chats
                .iter()
                .find(|chat| chat["id"] == id.as_str())
                .and_then(|chat| chat["messages"].as_array())
                .into_iter()
                .flatten()
                .filter(|message| {
                    message["outgoing"] == true && message["text"] == text
                })
                .count()
        })
        .sum();
    let measured = DuringFetch {
        saved: durable,
        healthy_delivery: observed_delivery,
    };
    release.send(())?;
    ensure!(
        wait(&mut session, |s| saved(s) == 2),
        "local writes did not recover"
    );
    let local_time = started.elapsed();
    ensure!(
        wait(&mut session, |s| {
            s.state
                .snapshot
                .chats
                .iter()
                .filter(|chat| {
                    (chat.id == first || chat.id == second)
                        && chat.messages.iter().any(|message| {
                            message.outgoing
                                && matches!(
                                    message.delivery,
                                    Delivery::ServerAccepted
                                        | Delivery::PeerReceived
                                )
                        })
                })
                .count()
                == 2
        }),
        "server acceptance did not recover"
    );
    let accepted_time = started.elapsed();
    ensure!(
        healthy_delivery(&mut second_peer)?,
        "healthy peer did not receive the message"
    );

    session.lock();
    ensure!(
        wait(&mut session, |s| !s.is_locking()),
        "profile stayed open"
    );
    let mut reopened = reopen(&stalled.profile())?;
    assert_eq!(saved(&reopened), 2);
    quit(&mut reopened);
    eprintln!(
        "during fetch: {} local writes, healthy delivery: {}; both saved by {} ms, both accepted by {} ms",
        measured.saved,
        measured.healthy_delivery,
        local_time.as_millis(),
        accepted_time.as_millis(),
    );
    Ok(measured)
}

#[test]
fn stalled_fetch_probe_recovers_and_keeps_the_writes() -> Result<()> {
    measure_while_fetch_waits()?;
    Ok(())
}

#[test]
#[ignore = "enable when network work is split from the profile worker"]
fn sends_are_saved_and_the_other_gateway_delivers_during_a_stalled_fetch(
) -> Result<()> {
    let measured = measure_while_fetch_waits()?;
    assert_eq!(measured.saved, 2, "the held fetch blocked local writes");
    assert!(
        measured.healthy_delivery,
        "the held gateway blocked its peer"
    );
    Ok(())
}
