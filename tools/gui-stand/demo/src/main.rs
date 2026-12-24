//! Demo bed for im-gui: a real TLS queue server, three profiles, two
//! direct chats, one group, and messages. Alice quits so that im-gui can
//! open her profile; the server, Bob, and Carol keep running.
use anyhow::{anyhow, bail, Result};
use im_app::action::Action;
use im_app::session::Session;
use im_app::state::{Panel, Phase};
use im_app::worker::SetupInput;
use im_core::client::{ConnectionInfo, Setup};
use im_core::group::GroupKind;
use im_core::vault::{random_bytes, Vault};
use im_net::{accept, server_config};
use im_server::QueueService;
use im_wire::{read_frame, write_frame, Fixed, Request, Token};
use sha2::{Digest, Sha256};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const PASSWORD: &str = "demo password for im-gui";
mod ios;

#[derive(Clone)]
struct ServerControl {
    paused: Arc<AtomicBool>,
    streams: Arc<Mutex<Vec<Weak<TcpStream>>>>,
}

impl ServerControl {
    fn pause(&self) {
        self.paused.store(true, Ordering::Release);
        let streams = self
            .streams
            .lock()
            .map(|mut streams| std::mem::take(&mut *streams))
            .unwrap_or_default();
        for stream in streams.into_iter().filter_map(|s| s.upgrade()) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
    fn resume(&self) {
        self.paused.store(false, Ordering::Release);
    }
}

fn server(root: &Path) -> Result<(ConnectionInfo, Token, ServerControl)> {
    std::fs::create_dir_all(root)?;
    let vault = Vault::create(&root.join("server"), PASSWORD.as_bytes())?;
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
    let connection = ConnectionInfo {
        endpoint: format!("tls://{}", listener.local_addr()?),
        pin: Fixed(Sha256::digest(&cert).into()),
    };
    let control = ServerControl {
        paused: Arc::new(AtomicBool::new(false)),
        streams: Arc::new(Mutex::new(Vec::new())),
    };
    let server_control = control.clone();
    thread::spawn(move || loop {
        let Ok((stream, _)) = listener.accept() else { continue };
        let Ok(tracked) = stream.try_clone().map(Arc::new) else {
            continue;
        };
        {
            let Ok(mut streams) = server_control.streams.lock() else {
                continue;
            };
            if server_control.paused.load(Ordering::Acquire) {
                continue;
            }
            streams.retain(|s| s.strong_count() > 0);
            streams.push(Arc::downgrade(&tracked));
        }
        let config = config.clone();
        let service = service.clone();
        thread::spawn(move || -> Result<()> {
            let _tracking = tracked;
            let mut stream = accept(stream, config)?;
            loop {
                stream.begin_frame()?;
                let request: Request = read_frame(&mut stream)?;
                let response = service
                    .lock()
                    .map_err(|_| anyhow!("lock"))?
                    .handle(request);
                write_frame(&mut stream, &response)?;
            }
        });
    });
    Ok((connection, enrollment, control))
}

fn spin(
    all: &mut [Session],
    what: &str,
    done: impl Fn(&[Session]) -> bool,
) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        for s in all.iter_mut() {
            s.tick();
        }
        if done(all) {
            println!("ok: {what}");
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    bail!("timeout: {what}")
}

fn code(s: &Session) -> Option<Zeroizing<String>> {
    match &s.state.view().panel {
        Panel::Invitation(code) => Some(code.clone()),
        _ => None,
    }
}

fn ready_direct(s: &Session) -> usize {
    s.state
        .snapshot
        .chats
        .iter()
        .filter(|c| c.kind == GroupKind::Direct && c.setup == Setup::Ready)
        .count()
}

fn send(s: &mut Session, chat: &str, text: &str) {
    s.perform(Action::SelectChat(chat.to_owned()));
    s.perform(Action::Send(Zeroizing::new(text.to_owned())));
}

fn new_direct(name: &str) -> im_core::client::NewDirect {
    im_core::client::NewDirect { name: name.into(), note: None }
}

fn main() -> Result<()> {
    let root = PathBuf::from(std::env::args().nth(1).expect("root dir"));
    std::fs::create_dir_all(&root)?;
    if std::env::args().nth(2).as_deref() == Some("verify-ios") {
        return ios::verify(root);
    }
    let (connection, enrollment, control) = server(&root)?;
    if std::env::args().nth(2).as_deref() == Some("ios") {
        return ios::run(root, connection, enrollment, control);
    }
    let setup = || SetupInput {
        connection: connection.clone(),
        enrollment: enrollment.clone(),
    };
    let mut all = Vec::new();
    for name in ["alice", "bob", "carol", "dave"] {
        let mut s = Session::new(root.join(name), false)?;
        s.perform(Action::Unlock {
            password: Zeroizing::new(PASSWORD.to_owned()),
            setup: Some(setup().into()),
        });
        all.push(s);
    }
    spin(&mut all, "four profiles open", |a| {
        a.iter().all(|s| matches!(s.state.phase, Phase::Open))
    })?;
    // direct chats: alice-bob, alice-carol
    for (peer, label) in [(1usize, "Bob"), (2usize, "Carol")] {
        all[0].perform(Action::Contact(new_direct(label)));
        spin(&mut all, "contact code", |a| code(&a[0]).is_some())?;
        let invite = code(&all[0]).unwrap();
        all[0].perform(Action::ClosePanel);
        all[peer].perform(Action::Join(invite, None));
        let want = peer;
        spin(&mut all, "direct chat ready", move |a| {
            ready_direct(&a[0]) >= want && ready_direct(&a[want]) >= 1
        })?;
        let chat = all[0]
            .state
            .snapshot
            .chats
            .iter()
            .rfind(|c| c.kind == GroupKind::Direct)
            .unwrap()
            .id
            .clone();
        all[0].perform(Action::SelectChat(chat));
        all[0].perform(Action::Rename(label.to_owned()));
        let name = label.to_owned();
        spin(&mut all, "rename", move |a| {
            a[0].state.snapshot.chats.iter().any(|c| c.label == name)
        })?;
        thread::sleep(Duration::from_millis(300));
    }
    let chat_of = |s: &Session, kind: GroupKind, nth: usize| {
        s.state
            .snapshot
            .chats
            .iter()
            .filter(|c| c.kind == kind)
            .nth(nth)
            .map(|c| c.id.clone())
            .unwrap()
    };
    let ab = chat_of(&all[0], GroupKind::Direct, 0);
    let ac = chat_of(&all[0], GroupKind::Direct, 1);
    let ba = chat_of(&all[1], GroupKind::Direct, 0);
    let ca = chat_of(&all[2], GroupKind::Direct, 0);
    let talk: [(usize, &str, &str); 6] = [
        (0, &ab, "Hi Bob! Did you see the new tnom window?"),
        (1, &ba, "Yes, the list and the chat side by side now."),
        (1, &ba, "And the window can be narrow: then only one panel."),
        (0, &ab, "Right click a chat: the chat menu opens."),
        (2, &ca, "Alice, are we on for the review at 5?"),
        (0, &ac, "Yes, see you then."),
    ];
    for (who, chat, text) in talk {
        let (chat, text) = (chat.to_owned(), text.to_owned());
        send(&mut all[who], &chat, &text);
        let probe = text.clone();
        spin(&mut all, "message", move |a| {
            a[who]
                .state
                .snapshot
                .chats
                .iter()
                .any(|c| c.messages.iter().any(|m| m.text == probe))
        })?;
        thread::sleep(Duration::from_millis(300));
    }
    // a group of three
    all[0].perform(Action::CreateGroup("Team Alpha".to_owned()));
    spin(&mut all, "group", |a| {
        a[0].state
            .snapshot
            .chats
            .iter()
            .any(|c| c.kind == GroupKind::Group)
    })?;
    let group = chat_of(&all[0], GroupKind::Group, 0);
    for peer in [1usize, 2] {
        all[0].perform(Action::SelectChat(group.clone()));
        all[0].perform(Action::Invite);
        spin(&mut all, "group code", |a| code(&a[0]).is_some())?;
        let invite = code(&all[0]).unwrap();
        all[0].perform(Action::ClosePanel);
        all[peer].perform(Action::Join(invite, None));
        let want = peer + 1;
        spin(&mut all, "group member", move |a| {
            a[0].state.snapshot.chats.iter().any(|c| {
                c.kind == GroupKind::Group && c.members.len() >= want
            }) && a[peer].state.snapshot.chats.iter().any(|c| {
                c.kind == GroupKind::Group && c.setup == Setup::Ready
            })
        })?;
    }
    let lines: [(usize, &str); 4] = [
        (0, "Welcome to Team Alpha."),
        (1, "Hello all."),
        (2, "Hi! Who has the notes from Monday?"),
        (1, "I do, I will post them after lunch."),
    ];
    for (who, text) in lines {
        let chat = chat_of(&all[who], GroupKind::Group, 0);
        send(&mut all[who], &chat, text);
        let probe = text.to_owned();
        let sent = spin(&mut all, "group message", move |a| {
            a[who]
                .state
                .snapshot
                .chats
                .iter()
                .any(|c| c.messages.iter().any(|m| m.text == probe))
        });
        if sent.is_err() {
            let notice =
                all[who].state.notice.as_ref().map(|n| n.text.clone());
            println!("skip: group message of {who}: {notice:?}");
        }
        thread::sleep(Duration::from_millis(300));
    }
    // a link with approval: dave asks to join and waits for alice.
    all[0].perform(Action::SelectChat(group.clone()));
    all[0].perform(Action::Link { uses: 5, days: 7 });
    if spin(&mut all, "link code", |a| code(&a[0]).is_some()).is_ok() {
        let invite = code(&all[0]).unwrap();
        all[0].perform(Action::ClosePanel);
        all[3].perform(Action::Join(invite, None));
        let asked = spin(&mut all, "join request", |a| {
            a[0].state
                .snapshot
                .chats
                .iter()
                .any(|c| !c.requests.is_empty())
        });
        if asked.is_err() {
            println!("skip: no join request");
        }
    }
    all[0].perform(Action::Quit);
    spin(&mut all, "alice quit", |a| {
        matches!(a[0].state.phase, Phase::Stopped)
    })?;
    println!("READY {}", root.join("alice").display());
    // bob and carol stay online; one more message from Bob later
    let started = Instant::now();
    let mut later = false;
    loop {
        for s in all.iter_mut().skip(1) {
            s.tick();
        }
        if !later && started.elapsed() > Duration::from_secs(90) {
            send(&mut all[1], &ba, "One more thing: the notes are up.");
            later = true;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
