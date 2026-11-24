//! Two `Session` values on one profile, as `tnom` and `tnom-gui` use it.
//! The sessions use the real worker, real TLS, and a real queue service.

use anyhow::{anyhow, Result};
use im_app::action::Action;
use im_app::session::Session;
use im_app::state::Phase;
use im_app::worker::{SetupInput, UnlockFailure};
use im_core::{
    client::ConnectionInfo,
    vault::{random_bytes, Vault},
};
use im_net::{accept, server_config};
use im_server::QueueService;
use im_wire::{read_frame, write_frame, Fixed, Request, Token};
use sha2::{Digest, Sha256};
use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tempfile::TempDir;
use zeroize::Zeroizing;

const PASSWORD: &str = "synthetic shared profile password";
const BUSY: &str =
    "The profile is open in another tnom client; close it first";

struct Server {
    root: TempDir,
    connection: ConnectionInfo,
    enrollment: Token,
    stop: Arc<AtomicBool>,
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
        let config = server_config(
            cert.clone(),
            generated.signing_key.serialize_der(),
        )?;
        let enrollment: Token = Fixed(random_bytes()?);
        let service = Arc::new(Mutex::new(QueueService::new(
            vault,
            Some(enrollment.clone()),
        )?));
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let connection = ConnectionInfo {
            endpoint: format!("tls://{}", listener.local_addr()?),
            pin: Fixed(Sha256::digest(&cert).into()),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let config = config.clone();
                let service = service.clone();
                thread::spawn(move || -> Result<()> {
                    let mut stream = accept(stream, config)?;
                    loop {
                        stream.begin_frame()?;
                        let request: Request = read_frame(&mut stream)?;
                        let response = service
                            .lock()
                            .map_err(|_| anyhow!("lock failed"))?
                            .handle(request);
                        write_frame(&mut stream, &response)?;
                    }
                });
            }
        });
        Ok(Self { root, connection, enrollment, stop })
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
