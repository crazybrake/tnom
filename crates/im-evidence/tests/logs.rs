//! No secret goes into a log. A person restores a backup and comes back
//! into the chats, with the log of `tnom -vvv` in a file. The worker is
//! the one of the clients, and TLS and the server are real. The file has
//! one test only: a log belongs to the whole process.

mod common;

use anyhow::{Context, Result};
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use common::devices::{group_of, settle, sync_all};
use common::{named, PASSWORD};
use im_app::worker::{self, Command, Event};
use im_cli::{ColorChoice, CommonArgs, LogFormat};
use im_core::backup::{BackupKeys, Reader, RecoveryKey};
use im_core::client::{open_key_copy, single, Client, Connector};
use im_core::vault::{random_bytes, record_get, Vault};
use im_net::RemoteMailbox;
use im_server::net::{serve, NetCounters, NetSettings};
use im_server::QueueService;
use im_wire::voucher::VoucherCode;
use im_wire::{Fixed, Token};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const TEXT: &str = "a private text of this chat";

/// A server with TLS on a local port, until it drops.
struct Served {
    root: TempDir,
    endpoint: String,
    pin: Token,
    service: Arc<Mutex<QueueService>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Served {
    fn start() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let made =
            rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
        let certificate = made.cert.der().to_vec();
        let key = made.signing_key.serialize_der();
        let pin = Fixed(Sha256::digest(&certificate).into());
        let config =
            im_net::server_config(certificate.clone(), key.clone())?;
        let vault = Vault::create(&root.path().join("s"), PASSWORD)?;
        let mut service =
            QueueService::new(vault, Some(Fixed(random_bytes()?)))?;
        service.set_identity(certificate, key.into())?;
        let service = Arc::new(Mutex::new(service));
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        let address = ("127.0.0.1", 0);
        let listener =
            runtime.block_on(tokio::net::TcpListener::bind(address))?;
        let port = listener.local_addr()?.port();
        let shared = service.clone();
        runtime.spawn(serve(
            listener,
            config,
            shared,
            NetSettings::default(),
            Arc::<NetCounters>::default(),
            std::future::pending::<()>(),
        ));
        Ok(Self {
            root,
            endpoint: format!("localhost:{port}"),
            pin,
            service,
            runtime: Some(runtime),
        })
    }

    fn stop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(5));
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn connector(&self) -> Result<Box<dyn Connector>> {
        let remote =
            RemoteMailbox::connect(&self.endpoint, self.pin.clone())?;
        Ok(single(Box::new(remote)))
    }

    /// A new profile from a new voucher, and the code of the voucher.
    fn client(&self, name: &str) -> Result<(Client, VoucherCode)> {
        let right = self.service.lock().unwrap().add_voucher()?;
        let code = VoucherCode {
            endpoint: self.endpoint.clone(),
            pin: self.pin.clone(),
            right,
        };
        let vault = Vault::create(&self.path(name), PASSWORD)?;
        let connector = self.connector()?;
        let text = code.encode();
        let client =
            Client::initialize_with_voucher(vault, connector, &text)?;
        Ok((client, code))
    }

    /// The stored state of a closed profile.
    fn state(&self, name: &str) -> Result<Value> {
        let mut vault = Vault::open(&self.path(name), PASSWORD)?;
        vault.transaction(|conn| {
            record_get(conn, "client-state-v2")?.context("a state")
        })
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A worker, as each client runs it.
struct Worker {
    commands: SyncSender<Command>,
    events: Receiver<Event>,
}

impl Worker {
    fn open(path: PathBuf) -> Result<Self> {
        let (commands, events) = worker::spawn()?;
        let worker = Self { commands, events };
        let password = String::from_utf8(PASSWORD.to_vec())?.into();
        worker.send(Command::Unlock { path, password, setup: None });
        Ok(worker)
    }

    fn send(&self, command: Command) {
        self.commands.send(command).unwrap();
    }

    fn until(&self, what: &str, wanted: impl Fn(&Event) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let event = self.events.recv_timeout(left);
            if wanted(&event.unwrap_or_else(|_| panic!("no {what}"))) {
                return;
            }
        }
    }

    fn close(self) {
        self.send(Command::Lock);
        self.until("lock", |event| matches!(event, Event::Locked));
        self.send(Command::Quit);
    }
}

/// The secrets of the test, each with its name. A failure tells the
/// name, never the value.
#[derive(Default)]
struct Secrets(Vec<(String, Vec<u8>)>);

impl Secrets {
    fn bytes(&mut self, name: &str, bytes: &[u8]) {
        assert!(bytes.len() >= 16, "{name} is too short to search");
        self.0.push((name.into(), bytes.to_vec()));
    }

    /// The bytes of a JSON value of a key or a token.
    fn token(&mut self, name: &str, value: &Value) -> Result<()> {
        let token: Token = serde_json::from_value(value.clone())
            .map_err(|_| anyhow::anyhow!("{name} is no token"))?;
        // a log with no right to write or manage has a zero there
        if token != Fixed([0; 32]) {
            self.bytes(name, &token.0);
        }
        Ok(())
    }

    /// Each secret of a stored state, by the name of its field.
    fn state(&mut self, value: &Value) -> Result<()> {
        const FIELDS: [&str; 9] = [
            "read",
            "write",
            "manage",
            "old_manage",
            "secret",
            "registration",
            "enrollment",
            "record_token",
            "token",
        ];
        match value {
            Value::Object(fields) => {
                for (name, value) in fields {
                    if FIELDS.contains(&name.as_str()) && value.is_string()
                    {
                        self.token(name, value)?;
                    }
                    self.state(value)?;
                }
            }
            Value::Array(all) => {
                for value in all {
                    self.state(value)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The root keys and the tokens of the sealed copy of a file.
    fn copy(
        &mut self,
        file: &Path,
        key: &RecoveryKey,
        keys: &BackupKeys,
    ) -> Result<()> {
        let file = std::fs::read(file)?;
        for part in Reader::new(&file[..], keys)? {
            let part: Value = serde_json::from_slice(&part?)?;
            let Some(sealed) = part.get("keys") else { continue };
            let copy = open_key_copy(&serde_json::to_vec(sealed)?, key)?;
            let chats = copy["chats"].as_array().context("chats")?;
            assert_eq!(chats.len(), 2, "the chats of the copy");
            for chat in chats {
                self.token("root key", &chat["root"])?;
            }
            self.state(&copy)?;
        }
        Ok(())
    }

    fn count(&self, name: &str) -> usize {
        self.0.iter().filter(|(found, _)| found == name).count()
    }
}

/// The forms in which a log can show bytes: as they are, base64 of both
/// alphabets, hex of both cases, and the list that `Debug` writes.
fn forms(bytes: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    vec![
        ("raw", bytes.to_vec()),
        ("base64url", URL_SAFE_NO_PAD.encode(bytes).into()),
        ("base64", STANDARD_NO_PAD.encode(bytes).into()),
        ("HEX", hex.to_uppercase().into()),
        ("hex", hex.into()),
        ("list", format!("{bytes:?}").trim_matches(['[', ']']).into()),
    ]
}

/// The forms of two words that follow each other: a text or one word on
/// each line, a list that `Debug` writes, and an escaped line end.
fn word_forms(one: &str, two: &str) -> [String; 3] {
    [
        format!("{one} {two}"),
        format!("\"{one}\", \"{two}\""),
        format!("{one}\\n{two}"),
    ]
}

fn has(log: &[u8], wanted: &[u8]) -> bool {
    log.windows(wanted.len()).any(|part| part == wanted)
}

/// A log, and the same with one space for each run of white space: so a
/// value on many lines, as `{:#?}` writes it, looks like one on a line.
struct Log {
    text: Vec<u8>,
    flat: Vec<u8>,
}

impl Log {
    fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read(path)?;
        let mut flat: Vec<u8> = Vec::new();
        for byte in &text {
            let space = byte.is_ascii_whitespace();
            if !space {
                flat.push(*byte);
            } else if flat.last() != Some(&b' ') {
                flat.push(b' ');
            }
        }
        Ok(Self { text, flat })
    }

    fn shows(&self, wanted: &[u8]) -> bool {
        has(&self.text, wanted) || has(&self.flat, wanted)
    }
}

const LAYOUTS: [&str; 6] =
    ["text", "lines", "list", "pretty", "escaped", "bytes"];

/// Two words, or bytes, that only this line of the control has.
fn layout_words(module: &str, layout: &str) -> [String; 2] {
    ["one", "two"].map(|word| format!("{module}-{layout}-{word}"))
}

fn layout_bytes(module: &str) -> [u8; 32] {
    Sha256::digest(module).into()
}

/// Each layout on which the search must find words or bytes, from each
/// crate.
fn write_layouts() {
    macro_rules! write {
        ($($module:literal),*) => {$(
            for layout in LAYOUTS {
                let words = layout_words($module, layout);
                let text = match layout {
                    "text" => words.join(" "),
                    "lines" => words.join("\n"),
                    "list" => format!("{words:?}"),
                    "pretty" => format!("{:#?}", Some(words)),
                    "escaped" => format!("{:?}", words.join("\n")),
                    _ => format!("{:#?}", Some(layout_bytes($module))),
                };
                tracing::trace!(target: $module, "{text}");
            }
        )*};
    }
    write!("im_core", "im_net", "im_app");
}

fn check_layouts(log: &Log) {
    for module in ["im_core", "im_net", "im_app"] {
        for layout in LAYOUTS {
            let found = if layout == "bytes" {
                let forms = forms(&layout_bytes(module));
                forms.iter().any(|(_, bytes)| log.shows(bytes))
            } else {
                let [one, two] = layout_words(module, layout);
                let forms = word_forms(&one, &two);
                forms.iter().any(|form| log.shows(form.as_bytes()))
            };
            assert!(found, "{module} {layout}");
        }
    }
}

/// The search finds each form in the lines of each crate at `trace`, so
/// a secret that is not found is not there.
fn write_control() -> &'static [u8] {
    const CONTROL: &[u8] = b"the control value of 32 bytes...";
    for (form, bytes) in forms(CONTROL) {
        let text = String::from_utf8(bytes).unwrap();
        tracing::trace!(target: "im_core::control", "{form} {text}");
        tracing::trace!(target: "im_net::control", "{form} {text}");
        tracing::trace!(target: "im_app::control", "{form} {text}");
    }
    CONTROL
}

fn check_control(log: &[u8], control: &[u8]) {
    let log = String::from_utf8_lossy(log);
    for (form, bytes) in forms(control) {
        for module in ["im_core", "im_net", "im_app"] {
            let from = format!("TRACE {module}::control: {form} ");
            let mut lines = log.lines().filter(|l| l.contains(&from));
            let line = lines
                .next()
                .unwrap_or_else(|| panic!("no {form} line of {module}"));
            assert!(has(line.as_bytes(), &bytes), "{module} {form}");
        }
    }
}

#[test]
fn no_secret_goes_into_a_log() -> Result<()> {
    let mut served = Served::start()?;
    let log = served.path("log");
    let common = CommonArgs {
        verbose: 3,
        quiet: false,
        log_file: Some(log.clone()),
        log_format: LogFormat::Text,
        color: ColorChoice::Never,
        password_fd: None,
        completions: None,
        man: false,
    };
    let guard = im_cli::init_logs(&common, "TNOM_LOG_OF_NO_TEST", false);
    assert!(guard.is_ok(), "no log");
    let control = write_control();
    write_layouts();
    let mut secrets = Secrets::default();
    secrets.bytes("password", PASSWORD);
    secrets.bytes("text", TEXT.as_bytes());
    let entropy: [u8; 32] = random_bytes()?;
    let key = || RecoveryKey::from_bytes(entropy);
    let keys = key().keys();
    secrets.bytes("recovery key", &entropy);
    secrets.bytes("archive key", keys.archive.bytes());
    secrets.bytes("roots key", keys.roots.as_ref().unwrap().bytes());
    let words = key().words();
    let words: Vec<&str> = words.split_whitespace().collect();
    assert_eq!(words.len(), 24);
    // two words of the 24 together are no chance
    for pair in words.windows(2) {
        for form in word_forms(pair[0], pair[1]) {
            secrets.0.push(("words".into(), form.into()));
        }
    }
    secrets.bytes("all words", words.join(" ").as_bytes());

    Client::set_return_wait(Some(Duration::ZERO));
    let (mut alice, a_voucher) = served.client("a")?;
    let (mut bob, b_voucher) = served.client("b")?;
    for code in [a_voucher, b_voucher] {
        secrets.bytes("voucher", &code.right.0);
        secrets.bytes("voucher code", code.encode().as_bytes());
    }
    let code = alice.create_contact(&named("Bob"))?;
    secrets.bytes("contact code", code.as_bytes());
    bob.join(&code)?;
    sync_all(&mut [&mut alice, &mut bob])?;
    let team = group_of(&mut [&mut alice, &mut bob])?;
    alice.send(team[0].clone(), TEXT)?;
    settle(&mut [&mut alice, &mut bob])?;
    drop(alice);

    // the old device makes the key and writes the file
    let folder = served.path("folder");
    std::fs::create_dir(&folder)?;
    let old = Worker::open(served.path("a"))?;
    old.until("start", |event| matches!(event, Event::Ready(_)));
    old.send(Command::RecoveryKey(key()));
    old.until("key", |e| matches!(e, Event::Backup(v) if v.key));
    old.send(Command::BackupFolder(folder.clone()));
    let wrote =
        |e: &Event| matches!(e, Event::Backup(v) if v.last.is_some());
    old.until("file", wrote);
    old.close();
    let file = std::fs::read_dir(&folder)?.next().context("a file")??;
    let file = file.path();
    secrets.copy(&file, &key(), &keys)?;
    secrets.state(&served.state("a")?)?;

    // wrong words first, then the restore and the return
    let new = Worker::open(served.path("new"))?;
    new.until("setup", |event| matches!(event, Event::NeedsSetup));
    let restore = |key| Command::Restore { file: file.clone(), key };
    new.send(restore(RecoveryKey::from_bytes([8; 32])));
    new.until("refusal", |e| matches!(e, Event::RestoreFailed(_)));
    new.send(restore(key()));
    new.until(
        "restore",
        |e| matches!(e, Event::Ready(s) if s.returning == 2),
    );
    let end = Instant::now() + Duration::from_secs(20);
    let mut back = None;
    while back.is_none() {
        assert!(Instant::now() < end, "no return");
        bob.sync()?;
        while let Ok(event) =
            new.events.recv_timeout(Duration::from_millis(100))
        {
            let Event::Update(shot, _) = event else { continue };
            if shot.returning == 0 {
                back = shot.chats.into_iter().find(|c| !c.saved);
            }
        }
    }
    // a server that goes away gives errors
    served.stop();
    let chat = back.context("a chat")?.id;
    new.send(Command::Send(chat, TEXT.to_owned().into()));
    new.until("error", |e| matches!(e, Event::Update(_, false)));
    new.close();
    drop(bob);
    for name in ["new", "b"] {
        secrets.state(&served.state(name)?)?;
    }
    for name in ["root key", "read", "write", "manage", "registration"] {
        assert!(secrets.count(name) >= 2, "no {name} to search");
    }

    let log = Log::read(&log)?;
    check_control(&log.text, control);
    check_layouts(&log);
    for line in [
        "im_app::worker: unlock",
        "im_app::worker: restore failed",
        "im_app::worker: mailbox request failed",
        "operation=\"append\"",
    ] {
        assert!(log.shows(line.as_bytes()), "the log has no {line:?}");
    }
    for (name, bytes) in &secrets.0 {
        for (form, bytes) in forms(bytes) {
            assert!(!log.shows(&bytes), "{name} is in the log as {form}");
        }
    }
    // the log names no server either (docs/threat-model.md)
    assert!(!log.shows(served.endpoint.as_bytes()), "the server");
    Ok(())
}
