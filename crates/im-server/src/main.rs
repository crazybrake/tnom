use anyhow::{anyhow, Result};
use clap::{Command, CommandFactory, Parser};
use im_cli::{
    init_logs, parse_args, print_meta, read_password_fd, CommonArgs, Exit,
    LogGuard, VERSION,
};
use im_core::brand;
use im_core::paths::{ensure_parent, server_profile, Env, ProfileError};
use im_core::vault::{
    harden_process, random_bytes, record_get, record_put, Vault,
};
use im_server::QueueService;
use im_wire::{read_frame, write_frame, Fixed, Request, Token};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAX_CONNECTIONS: usize = 64;

const POLL: Duration = Duration::from_millis(50);

/// Private messenger queue server
#[derive(Parser, Debug)]
#[command(name = brand::SERVER_NAME, version = VERSION)]
struct Cli {
    /// Profile name or path
    #[arg(
        short,
        long,
        env = brand::SERVER_PROFILE_ENV,
        value_name = "NAME-OR-PATH",
        hide_env_values = true
    )]
    profile: Option<OsString>,
    /// Listen address
    #[arg(
        short,
        long,
        env = brand::LISTEN_ENV,
        default_value = brand::DEFAULT_LISTEN,
        value_name = "HOST:PORT"
    )]
    listen: String,
    /// Create the profile; on an existing profile, show the enrollment
    /// secret and keep it
    #[arg(long, conflicts_with_all = ["check", "print_pin"])]
    setup: bool,
    /// Make a new enrollment secret. Each client then runs /enroll
    #[arg(
        long,
        conflicts_with_all = ["check", "print_pin", "show_enrollment"]
    )]
    rotate_enrollment: bool,
    /// Show the enrollment secret on the terminal and exit
    #[arg(long, conflicts_with_all = ["check", "print_pin", "setup"])]
    show_enrollment: bool,
    /// Validate the setup and exit
    #[arg(long, conflicts_with = "print_pin")]
    check: bool,
    /// Print the TLS pin and exit
    #[arg(long)]
    print_pin: bool,
    #[command(flatten)]
    common: CommonArgs,
}

struct SetupRequired;

impl std::fmt::Debug for SetupRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("setup required")
    }
}

impl std::fmt::Display for SetupRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Initial setup is required; use --setup")
    }
}

impl std::error::Error for SetupRequired {}

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
struct TlsRecord {
    certificate: Vec<u8>,
    private_key: Vec<u8>,
}

struct ConnectionSlot(Arc<AtomicUsize>);

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn reserve_connection(
    active: &Arc<AtomicUsize>,
) -> Option<ConnectionSlot> {
    let mut count = active.load(Ordering::Acquire);
    loop {
        if count >= MAX_CONNECTIONS {
            return None;
        }
        match active.compare_exchange_weak(
            count,
            count + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Some(ConnectionSlot(active.clone())),
            Err(actual) => count = actual,
        }
    }
}

/// The enrollment secret, kept in the encrypted server profile, so that an
/// operator can show it again and need not rotate it.
const ENROLLMENT_SECRET: &str = "server-enrollment-secret";

fn stored_enrollment(vault: &mut Vault) -> Result<Option<Token>> {
    vault.transaction(|conn| record_get(conn, ENROLLMENT_SECRET))
}

/// Shows the secret on the controlling terminal only, so that it never
/// goes to standard output or a log.
fn show_secret(enrollment: &Token) -> Result<()> {
    let mut terminal = OpenOptions::new().write(true).open("/dev/tty")?;
    let encoded = Zeroizing::new(enrollment.encode());
    writeln!(terminal, "Enrollment: {}", encoded.as_str())?;
    terminal.flush()?;
    Ok(())
}

/// The secret to set on the service and the secret to show. `--setup`
/// on a new profile and `--rotate-enrollment` make a new one; `--setup`
/// on an existing profile shows the stored one and changes nothing.
fn enrollment_plan(
    vault: &mut Vault,
    cli: &Cli,
) -> Result<(Option<Token>, Option<Token>)> {
    let stored = stored_enrollment(vault)?;
    let new = cli.rotate_enrollment || (cli.setup && stored.is_none());
    if new {
        let token: Token = Fixed(random_bytes()?);
        vault.transaction(|conn| {
            record_put(conn, ENROLLMENT_SECRET, &token)
        })?;
        return Ok((Some(token.clone()), Some(token)));
    }
    Ok((None, if cli.setup { stored } else { None }))
}

fn tls_record(vault: &mut Vault, setup: bool) -> Result<TlsRecord> {
    if let Some(record) = vault.get("server-tls")? {
        return Ok(record);
    }
    if !setup {
        return Err(SetupRequired.into());
    }
    let generated = rcgen::generate_simple_self_signed(vec![
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
    ])?;
    let private_key =
        Zeroizing::new(generated.signing_key.serialize_der());
    let record = TlsRecord {
        certificate: generated.cert.der().to_vec(),
        private_key: private_key.to_vec(),
    };
    vault.transaction(|conn| record_put(conn, "server-tls", &record))?;
    Ok(record)
}

fn serve_connection(
    socket: TcpStream,
    config: Arc<rustls::ServerConfig>,
    service: Arc<Mutex<QueueService>>,
) -> Result<()> {
    let mut channel = im_net::accept(socket, config)?;
    loop {
        channel.begin_frame()?;
        let request: Request = read_frame(&mut channel)?;
        let response = service
            .lock()
            .map_err(|_| anyhow!("service unavailable"))?
            .handle(request);
        write_frame(&mut channel, &response)?;
    }
}

struct Signals {
    stop: Arc<AtomicBool>,
    reopen: Arc<AtomicBool>,
    counters: Arc<AtomicBool>,
}

impl Signals {
    fn register() -> io::Result<Self> {
        let signals = Self {
            stop: Arc::new(AtomicBool::new(false)),
            reopen: Arc::new(AtomicBool::new(false)),
            counters: Arc::new(AtomicBool::new(false)),
        };
        signal_hook::flag::register(libc::SIGTERM, signals.stop.clone())?;
        signal_hook::flag::register(libc::SIGINT, signals.stop.clone())?;
        signal_hook::flag::register(libc::SIGHUP, signals.reopen.clone())?;
        signal_hook::flag::register(
            libc::SIGUSR1,
            signals.counters.clone(),
        )?;
        Ok(signals)
    }
}

fn listen(
    listener: TcpListener,
    config: Arc<rustls::ServerConfig>,
    service: QueueService,
    signals: &Signals,
    logs: &LogGuard,
) -> Result<()> {
    let service = Arc::new(Mutex::new(service));
    let active = Arc::new(AtomicUsize::new(0));
    let mut accepted = 0u64;
    let mut rejected = 0u64;
    listener.set_nonblocking(true)?;
    tracing::info!("listening");
    while !signals.stop.load(Ordering::SeqCst) {
        if signals.reopen.swap(false, Ordering::SeqCst) {
            match logs.reopen() {
                Ok(()) => tracing::info!("log file opened again"),
                Err(_) => eprintln!("The log file could not open"),
            }
        }
        if signals.counters.swap(false, Ordering::SeqCst) {
            tracing::warn!(
                accepted,
                rejected,
                active = active.load(Ordering::Acquire),
                "counters"
            );
        }
        let socket = match listener.accept() {
            Ok((socket, _)) => socket,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(POLL);
                continue;
            }
            Err(_) => continue,
        };
        if socket.set_nonblocking(false).is_err() {
            continue;
        }
        let Some(slot) = reserve_connection(&active) else {
            rejected += 1;
            tracing::warn!("connection limit reached");
            continue;
        };
        accepted += 1;
        let config = config.clone();
        let service = service.clone();
        let _ = thread::Builder::new()
            .name("queue-connection".into())
            .spawn(move || {
                let _slot = slot;
                let _ = serve_connection(socket, config, service);
            });
    }
    tracing::info!("stopping");
    Ok(())
}

fn command(env: &Env) -> Command {
    let default = match server_profile(None, env) {
        Ok(path) => path.display().to_string(),
        Err(_) => "unknown; set HOME or use --profile".to_owned(),
    };
    Cli::command().after_help(format!("Default profile: {default}"))
}

fn password(common: &CommonArgs) -> Result<Zeroizing<String>, Exit> {
    if let Some(fd) = common.password_fd {
        return read_password_fd(fd);
    }
    // The prompt turns off terminal signals and raises SIGINT itself on
    // Ctrl-C. Without a handler the process ends before the prompt puts
    // the terminal back, and the terminal then ignores Ctrl-C.
    let interrupted = Arc::new(AtomicBool::new(false));
    let handler =
        signal_hook::flag::register(libc::SIGINT, interrupted.clone())
            .map_err(|_| Exit::Internal)?;
    let result = rpassword::prompt_password("Password: ");
    signal_hook::low_level::unregister(handler);
    match result {
        Ok(secret) => Ok(Zeroizing::new(secret)),
        Err(_) if interrupted.load(Ordering::SeqCst) => {
            Err(Exit::Interrupted)
        }
        Err(_) => Err(Exit::Unavailable),
    }
}

fn fail(exit: Exit, text: &str) -> Exit {
    eprintln!("{text}");
    exit
}

fn serve(
    cli: &Cli,
    mut vault: Vault,
    tls: &mut TlsRecord,
    logs: &LogGuard,
) -> Result<Exit> {
    let pin = Fixed(Sha256::digest(&tls.certificate).into());
    let config = im_net::server_config(
        tls.certificate.clone(),
        std::mem::take(&mut tls.private_key),
    )?;
    let (enrollment, shown) = enrollment_plan(&mut vault, cli)?;
    let service = QueueService::new(vault, enrollment)?;
    let Ok(listener) = TcpListener::bind(&cli.listen) else {
        return Ok(fail(
            Exit::Unavailable,
            "The listen address could not open",
        ));
    };
    if let Some(enrollment) = &shown {
        show_secret(enrollment)?;
    }
    println!("Pin: {}", pin.encode());
    println!("Listening: {}", listener.local_addr()?);
    io::stdout().flush()?;
    let signals = Signals::register()?;
    listen(listener, config, service, &signals, logs)?;
    Ok(Exit::Ok)
}

fn run() -> Exit {
    let env = Env::current();
    let cli: Cli = parse_args(command(&env));
    if print_meta(&cli.common, command(&env)) {
        return Exit::Ok;
    }
    let profile = match server_profile(cli.profile.as_deref(), &env) {
        Ok(profile) => profile,
        Err(ProfileError::MissingHome) => {
            return fail(
                Exit::Config,
                "HOME is not set; set HOME or use --profile PATH",
            );
        }
        Err(ProfileError::BadName) => {
            return fail(Exit::Usage, "Invalid profile name");
        }
    };
    let logs = match init_logs(&cli.common, brand::SERVER_LOG_ENV, true) {
        Ok(logs) => logs,
        Err(exit) => return fail(exit, "The log file could not open"),
    };
    if harden_process().is_err() {
        return fail(Exit::Internal, "Process protection could not start");
    }
    let Ok(exists) = profile.try_exists() else {
        return fail(Exit::NoPermission, "The profile cannot be read");
    };
    if !exists && !cli.setup && !cli.rotate_enrollment {
        return fail(Exit::Config, &SetupRequired.to_string());
    }
    let secret = match password(&cli.common) {
        Ok(secret) => secret,
        Err(Exit::Interrupted) => return Exit::Interrupted,
        Err(exit) => return fail(exit, "The password could not be read"),
    };
    let vault = if exists {
        Vault::open(&profile, secret.as_bytes())
    } else if ensure_parent(&profile).is_err() {
        return fail(
            Exit::NoPermission,
            "The profile directory could not be created",
        );
    } else {
        Vault::create(&profile, secret.as_bytes())
    };
    drop(secret);
    let Ok(mut vault) = vault else {
        return fail(Exit::NoPermission, "The profile could not open");
    };
    if cli.show_enrollment {
        return match stored_enrollment(&mut vault) {
            Ok(Some(token)) if show_secret(&token).is_ok() => Exit::Ok,
            Ok(Some(_)) => {
                fail(Exit::Unavailable, "No terminal to show it")
            }
            Ok(None) => fail(
                Exit::Config,
                "This profile keeps no enrollment secret; \
                 use --rotate-enrollment",
            ),
            Err(_) => fail(Exit::Internal, "Server failed"),
        };
    }
    let creates = cli.setup || cli.rotate_enrollment;
    let mut tls = match tls_record(&mut vault, creates) {
        Ok(record) => record,
        Err(error) if error.is::<SetupRequired>() => {
            return fail(Exit::Config, &SetupRequired.to_string());
        }
        Err(_) => return fail(Exit::Internal, "Server failed"),
    };
    if cli.check {
        return Exit::Ok;
    }
    if cli.print_pin {
        let pin: Token = Fixed(Sha256::digest(&tls.certificate).into());
        println!("{}", pin.encode());
        return Exit::Ok;
    }
    match serve(&cli, vault, &mut tls, &logs) {
        Ok(exit) => exit,
        Err(_) => fail(Exit::Internal, "Server failed"),
    }
}

fn main() {
    run().exit();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_limit_releases_a_slot_after_disconnect() {
        let active = Arc::new(AtomicUsize::new(0));
        let mut slots = Vec::new();
        for _ in 0..64 {
            slots.push(
                reserve_connection(&active)
                    .expect("connection below limit must get a slot"),
            );
        }
        assert!(reserve_connection(&active).is_none());
        slots.pop();
        assert!(reserve_connection(&active).is_some());
        drop(slots);
        assert_eq!(active.load(Ordering::Acquire), 0);
    }
}
