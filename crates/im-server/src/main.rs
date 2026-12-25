use anyhow::{anyhow, Result};
use clap::{Command, CommandFactory, Parser};
use im_cli::{
    init_logs_from, parse_args, print_meta, read_password_fd, CommonArgs,
    Exit, LogGuard, VERSION,
};
use im_core::brand;
use im_core::client::ConnectionInfo;
use im_core::mailbox::is_onion;
use im_core::paths::{ensure_parent, server_profile, Env, ProfileError};
use im_core::profile_lock::ProfileBusy;
use im_core::server_code::ServerCode;
use im_core::vault::{
    harden_process, profile_exists, random_bytes, record_put, NotAProfile,
    Vault, WrongPassword,
};
use im_server::net::{self, NetCounters, NetSettings};
use im_server::objects::StoreSettings;
use im_server::schema::{NewerDatabase, SERVER_SCHEMA};
use im_server::{
    access::{AccessSettings, DAY, MAX_BATCH, MAX_DAYS},
    stats,
    voucher::VoucherCode,
    QueueService,
};
use im_wire::{Fixed, Token};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const STATS_EVERY: Duration = Duration::from_secs(60);

const MAX_VOUCHERS: u32 = 10_000;

/// Trust No One Messenger: the queue server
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
    /// Read the password from this file: a regular file that the group
    /// and the others cannot write. For systemd or Docker secrets
    #[arg(
        long,
        env = brand::PASSWORD_FILE_ENV,
        value_name = "PATH",
        hide_env_values = true
    )]
    password_file: Option<PathBuf>,
    /// Listen address
    #[arg(
        short,
        long,
        env = brand::LISTEN_ENV,
        default_value = brand::DEFAULT_LISTEN,
        value_name = "HOST:PORT"
    )]
    listen: String,
    /// Address that clients use, as it goes into the server code;
    /// default is --listen
    #[arg(
        long,
        env = brand::PUBLIC_ENDPOINT_ENV,
        value_name = "HOST:PORT"
    )]
    public_endpoint: Option<String>,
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
    /// Make N voucher rights and print N codes, one on each line. Stop
    /// the server first
    #[arg(
        long,
        value_name = "N",
        value_parser =
            clap::value_parser!(u32).range(1..=MAX_VOUCHERS as i64),
        conflicts_with_all = [
            "check", "print_pin", "setup", "show_enrollment",
            "rotate_enrollment", "stats", "rotate_token_keys"
        ]
    )]
    voucher: Option<u32>,
    /// With --voucher: print each code with a QR code below it. Default
    /// off
    #[arg(long, requires = "voucher")]
    qr: bool,
    /// End the current token keys now and make each old token invalid
    /// at once. Stop the server first
    #[arg(
        long,
        conflicts_with_all = [
            "check", "print_pin", "setup", "show_enrollment",
            "rotate_enrollment", "stats", "voucher"
        ]
    )]
    rotate_token_keys: bool,
    /// Print the statistics that the server wrote and exit; needs no
    /// password
    #[arg(
        long,
        conflicts_with_all = [
            "check", "print_pin", "setup", "show_enrollment",
            "rotate_enrollment", "rotate_token_keys"
        ]
    )]
    stats: bool,
    #[command(flatten)]
    access: AccessArgs,
    #[command(flatten)]
    store: StoreArgs,
    #[command(flatten)]
    net: NetArgs,
    #[command(flatten)]
    common: CommonArgs,
}

/// The settings of access, the same for each person.
#[derive(clap::Args, Debug)]
struct AccessArgs {
    /// Live chat budget of a registration
    #[arg(long, default_value_t = 1000, value_name = "COUNT")]
    chat_budget: u32,
    /// Invitations at the start of a registration
    #[arg(long, default_value_t = 3, value_name = "COUNT")]
    invite_start: u32,
    /// Days to refill one invitation
    #[arg(
        long,
        default_value_t = 7,
        value_name = "DAYS",
        value_parser = clap::value_parser!(u64).range(1..=MAX_DAYS)
    )]
    invite_refill_days: u64,
    /// The most invitations a registration holds
    #[arg(long, default_value_t = 20, value_name = "COUNT")]
    invite_max: u32,
    /// Days before the first invitation of an invited person; 0 means
    /// no delay
    #[arg(
        long,
        default_value_t = 7,
        value_name = "DAYS",
        value_parser = clap::value_parser!(u64).range(0..=MAX_DAYS)
    )]
    invite_delay_days: u64,
    /// New registrations for each day
    #[arg(long, default_value_t = 200, value_name = "COUNT")]
    daily_registrations: u32,
    /// Tokens in one batch
    #[arg(
        long,
        default_value_t = 50,
        value_name = "COUNT",
        value_parser = clap::value_parser!(u32).range(1..=MAX_BATCH as i64)
    )]
    token_batch: u32,
    /// Days of one token key period; an old key is valid one more
    /// period
    #[arg(
        long,
        default_value_t = 30,
        value_name = "DAYS",
        value_parser = clap::value_parser!(u64).range(1..=MAX_DAYS)
    )]
    token_period_days: u64,
}

impl AccessArgs {
    fn settings(&self) -> Result<AccessSettings, &'static str> {
        let days = |days: u64| {
            days.checked_mul(DAY).ok_or("A number of days is too large")
        };
        let settings = AccessSettings {
            chat_budget: self.chat_budget,
            invite_start: self.invite_start,
            invite_refill: days(self.invite_refill_days)?,
            invite_max: self.invite_max,
            invite_delay: days(self.invite_delay_days)?,
            daily_registrations: self.daily_registrations,
            batch_size: self.token_batch,
            key_period: days(self.token_period_days)?,
        };
        settings.validate()?;
        Ok(settings)
    }
}

/// The limits of the connections.
#[derive(clap::Args, Debug)]
struct NetArgs {
    /// The most connections at one time
    #[arg(
        long,
        default_value_t = 10_000,
        value_name = "COUNT",
        value_parser = clap::value_parser!(u64).range(1..=1_000_000)
    )]
    max_connections: u64,
    /// Seconds with no frame after which a connection closes; a waiting
    /// watch is no idle time
    #[arg(
        long,
        default_value_t = 120,
        value_name = "SECONDS",
        value_parser = clap::value_parser!(u64).range(10..=3600)
    )]
    idle_timeout: u64,
}

impl NetArgs {
    fn settings(&self) -> NetSettings {
        NetSettings {
            max_connections: self.max_connections as usize,
            idle_timeout: Duration::from_secs(self.idle_timeout),
        }
    }
}

/// Serves on tokio until SIGTERM or SIGINT. SIGHUP opens the log file
/// again, SIGUSR1 writes the counters, and `stats.json` is written each
/// `STATS_EVERY`.
fn run_async(
    listener: TcpListener,
    config: Arc<rustls::ServerConfig>,
    service: QueueService,
    net: NetSettings,
    logs: &LogGuard,
    data: &Path,
) -> Result<()> {
    use tokio::signal::unix::{signal, SignalKind};
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let service = Arc::new(Mutex::new(service));
        let counters = Arc::new(NetCounters::default());
        let mut term = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut hangup = signal(SignalKind::hangup())?;
        let mut user = signal(SignalKind::user_defined1())?;
        let server = net::serve(
            listener,
            config,
            service.clone(),
            net,
            counters.clone(),
            std::future::pending(),
        );
        tokio::pin!(server);
        // stats.json in a task of its own: its wait for the lock of the
        // service never holds up the accept loop or a signal
        let stats =
            tokio::spawn(publish_stats(service.clone(), data.to_owned()));
        tracing::info!("listening");
        loop {
            tokio::select! {
                result = &mut server => return result,
                _ = term.recv() => break,
                _ = interrupt.recv() => break,
                _ = hangup.recv() => match logs.reopen() {
                    Ok(()) => tracing::info!("log file opened again"),
                    Err(_) => eprintln!("The log file could not open"),
                },
                _ = user.recv() => tracing::warn!(
                    accepted = counters.accepted.load(Ordering::Relaxed),
                    rejected = counters.rejected.load(Ordering::Relaxed),
                    active = counters.active.load(Ordering::Relaxed),
                    "counters"
                ),
            }
        }
        stats.abort();
        tracing::info!("stopping");
        Ok(())
    })
}

/// Writes `stats.json` each `STATS_EVERY`, until the runtime stops.
async fn publish_stats(service: Arc<Mutex<QueueService>>, data: PathBuf) {
    let mut every = tokio::time::interval(STATS_EVERY);
    let mut failing = false;
    loop {
        every.tick().await;
        let service = service.clone();
        let data = data.clone();
        let published = tokio::task::spawn_blocking(move || {
            service.lock().ok().map(|mut s| s.publish_stats(&data))
        })
        .await
        .ok()
        .flatten();
        let failed = !matches!(published, Some(Ok(())));
        // warn on the first failure only; a success re-arms it
        if failed && !failing {
            tracing::warn!("statistics could not be written");
        }
        failing = failed;
    }
}

/// The limits of large objects (the transfer log) and of all records.
#[derive(clap::Args, Debug)]
struct StoreArgs {
    /// The most bytes of one transfer log (with B, KiB, MiB, or GiB)
    #[arg(
        long,
        default_value = "2GiB",
        value_name = "SIZE",
        value_parser = parse_size
    )]
    transfer_log_bytes: u64,
    /// The most bytes that one transfer log takes in each minute
    #[arg(
        long,
        default_value = "64MiB",
        value_name = "SIZE",
        value_parser = parse_size
    )]
    transfer_rate: u64,
    /// The most bytes of all records of the server
    #[arg(
        long,
        default_value = "8GiB",
        value_name = "SIZE",
        value_parser = parse_size
    )]
    total_bytes: u64,
    /// The most bytes of all transfer logs together; less than
    /// --total-bytes, so that the rest stays for the chats
    #[arg(
        long,
        default_value = "4GiB",
        value_name = "SIZE",
        value_parser = parse_size
    )]
    transfer_total_bytes: u64,
    /// The endpoint of large objects that clients use; none is the
    /// endpoint of the server
    #[arg(long, value_name = "HOST:PORT")]
    objects_endpoint: Option<String>,
}

impl StoreArgs {
    fn settings(&self) -> Result<StoreSettings, &'static str> {
        if self.transfer_total_bytes >= self.total_bytes {
            return Err("--transfer-total-bytes must be less than \
                --total-bytes, so that room stays for the chats");
        }
        Ok(StoreSettings {
            transfer_log_bytes: self.transfer_log_bytes,
            transfer_rate_bytes: self.transfer_rate,
            total_bytes: self.total_bytes,
            transfer_total_bytes: self.transfer_total_bytes,
            endpoint: self.objects_endpoint.clone(),
        })
    }
}

/// A size: a whole number and one of `B`, `KiB`, `MiB`, or `GiB`.
fn parse_size(text: &str) -> Result<u64, String> {
    let bad = || format!("invalid size {text:?}: use B, KiB, MiB, or GiB");
    let split =
        text.find(|c: char| !c.is_ascii_digit()).ok_or_else(bad)?;
    let (number, unit) = text.split_at(split);
    let shift = match unit {
        "B" => 0,
        "KiB" => 10,
        "MiB" => 20,
        "GiB" => 30,
        _ => return Err(bad()),
    };
    let number: u64 = number.parse().map_err(|_| bad())?;
    number
        .checked_shl(shift)
        .filter(|v| v >> shift == number)
        .ok_or_else(bad)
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

/// The enrollment secret, kept in the encrypted server profile, so that an
/// operator can show it again and need not rotate it.
const ENROLLMENT_SECRET: &str = "server-enrollment-secret";

fn stored_enrollment(vault: &Vault) -> Result<Option<Token>> {
    vault.get(ENROLLMENT_SECRET)
}

const MAX_ENDPOINT: usize = 1024;

/// The endpoint that goes into the server code.
fn code_endpoint(
    listen: &str,
    public: Option<&str>,
) -> Result<String, &'static str> {
    let endpoint = match public {
        Some(public) => public,
        None => {
            let host = listen.rsplit_once(':').map_or(listen, |p| p.0);
            if matches!(host, "0.0.0.0" | "::" | "[::]") {
                return Err("Use --public-endpoint with a listen \
                            address for all interfaces");
            }
            listen
        }
    };
    if endpoint.is_empty() || endpoint.len() > MAX_ENDPOINT {
        return Err("The public endpoint must have 1 to 1024 bytes");
    }
    Ok(endpoint.to_owned())
}

/// The host of an endpoint `HOST:PORT`, with no `tls://`.
fn endpoint_host(endpoint: &str) -> &str {
    let endpoint = endpoint.strip_prefix("tls://").unwrap_or(endpoint);
    endpoint.rsplit_once(':').map_or(endpoint, |(host, _)| host)
}

/// A v3 onion name: 56 characters of base32 that end in `d` (version
/// 3), then `.onion`.
fn is_v3_onion(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    host.strip_suffix(".onion").is_some_and(|name| {
        name.len() == 56
            && name.ends_with('d')
            && name.bytes().all(|b| {
                b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b)
            })
    })
}

/// An endpoint of a code is `HOST:PORT` with a port of 1 to 65535: a
/// client cannot reach an endpoint with no port.
fn has_port(endpoint: &str) -> bool {
    let endpoint = endpoint.strip_prefix("tls://").unwrap_or(endpoint);
    endpoint.rsplit_once(':').is_some_and(|(host, port)| {
        !host.is_empty()
            && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port > 0)
    })
}

/// Each endpoint has a port, and an onion server does not give away its
/// host: each of its endpoints is a v3 onion address.
fn check_onion(
    public: Option<&str>,
    objects: Option<&str>,
) -> Result<(), &'static str> {
    for endpoint in [public, objects].into_iter().flatten() {
        if !has_port(endpoint) {
            return Err("An endpoint must be HOST:PORT, for example \
                        NAME.onion:443");
        }
    }
    for endpoint in [public, objects].into_iter().flatten() {
        let host = endpoint_host(endpoint);
        if is_onion(host) && !is_v3_onion(host) {
            return Err("The onion address must be a v3 address");
        }
    }
    let onion =
        public.is_some_and(|endpoint| is_onion(endpoint_host(endpoint)));
    if onion
        && objects
            .is_some_and(|endpoint| !is_onion(endpoint_host(endpoint)))
    {
        return Err(
            "With an onion public endpoint, the objects endpoint \
                    must be an onion address",
        );
    }
    Ok(())
}

/// Width of the empty border around a QR code, in modules.
const QR_QUIET: usize = 4;

/// The code line, an empty line, and the same code as a QR code.
///
/// The text is built in one buffer with its final capacity, and the QR
/// code is drawn here with half blocks (as the `Dense1x2` renderer of
/// the `qrcode` crate does). A growing `String` would leave freed copies
/// of the server code in memory that `Zeroizing` cannot wipe.
fn server_code_text(code: &ServerCode) -> Zeroizing<String> {
    code_text("Server code: ", &code.encode())
}

/// The same drawing for any code: the label and the code on one line,
/// an empty line, and the QR code.
fn code_text(label: &str, encoded: &str) -> Zeroizing<String> {
    let qr = qrcode::QrCode::new(encoded.as_bytes()).ok();
    let side = qr.as_ref().map_or(0, |qr| qr.width() + 2 * QR_QUIET);
    // each half block is at most 3 bytes in UTF-8
    let capacity = label.len()
        + encoded.len()
        + 2
        + side.div_ceil(2) * (side * 3 + 1);
    let mut text = Zeroizing::new(String::with_capacity(capacity));
    text.push_str(label);
    text.push_str(encoded);
    text.push_str("\n\n");
    let Some(qr) = qr else { return text };
    let dark = |x: usize, y: usize| {
        let inside = |v: usize| (QR_QUIET..side - QR_QUIET).contains(&v);
        inside(x)
            && inside(y)
            && qr[(x - QR_QUIET, y - QR_QUIET)] == qrcode::Color::Dark
    };
    for y in (0..side).step_by(2) {
        for x in 0..side {
            text.push(
                match (dark(x, y), y + 1 < side && dark(x, y + 1)) {
                    (false, false) => ' ',
                    (false, true) => '\u{2584}',
                    (true, false) => '\u{2580}',
                    (true, true) => '\u{2588}',
                },
            );
        }
        text.push('\n');
    }
    text
}

/// Shows the secret and the server code on the controlling terminal
/// only, so that they never go to standard output or a log.
fn show_secret(
    enrollment: &Token,
    endpoint: String,
    pin: Token,
) -> Result<()> {
    let terminal = OpenOptions::new().write(true).open("/dev/tty")?;
    show_secret_on(terminal, enrollment, endpoint, pin)
}

fn show_secret_on(
    mut terminal: std::fs::File,
    enrollment: &Token,
    endpoint: String,
    pin: Token,
) -> Result<()> {
    let encoded = Zeroizing::new(enrollment.encode());
    writeln!(terminal, "Enrollment: {}", encoded.as_str())?;
    let code = ServerCode {
        connection: ConnectionInfo { endpoint, pin },
        enrollment: enrollment.clone(),
    };
    write!(terminal, "{}", server_code_text(&code).as_str())?;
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

fn command(env: &Env) -> Command {
    let default = match server_profile(None, env) {
        Ok(path) => path.display().to_string(),
        Err(_) => "unknown; set HOME or use --profile".to_owned(),
    };
    Cli::command().after_help(format!("Default profile: {default}"))
}

const NO_SOURCE: &str = "No password source and no terminal: use \
    --password-fd N, --password-file PATH, TNOMD_PASSWORD_FILE, or a \
    systemd credential tnomd-password in $CREDENTIALS_DIRECTORY";

/// Reads the password, in this order: `--password-fd`, `--password-file`
/// or `TNOMD_PASSWORD_FILE`, the systemd credential, the terminal. The
/// error text never holds the password.
fn password(cli: &Cli) -> Result<Zeroizing<String>, (Exit, &'static str)> {
    let unread = |exit| (exit, "The password could not be read");
    if let Some(fd) = cli.common.password_fd {
        return read_password_fd(fd).map_err(unread);
    }
    if let Some(path) = &cli.password_file {
        tracing::info!("password from a file");
        return read_password_file(path);
    }
    if let Some(dir) = std::env::var_os("CREDENTIALS_DIRECTORY") {
        let path = PathBuf::from(dir).join(brand::CREDENTIAL);
        if path.exists() {
            tracing::info!("password from a systemd credential");
            return read_password_file(&path);
        }
    }
    if !std::io::stdin().is_terminal() {
        return Err((Exit::Config, NO_SOURCE));
    }
    prompt_password().map_err(unread)
}

/// Reads a password file: a regular file (after a link) that the group
/// and the others cannot write. A file that others can read is used
/// with a warning. One line end at the end is removed.
fn read_password_file(
    path: &Path,
) -> Result<Zeroizing<String>, (Exit, &'static str)> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(path)
        .map_err(|_| (Exit::Config, "The password file cannot be read"))?;
    if !meta.file_type().is_file() {
        return Err((
            Exit::Config,
            "The password file is not a regular file",
        ));
    }
    let mode = meta.permissions().mode();
    if mode & 0o022 != 0 {
        return Err((
            Exit::NoPermission,
            "The password file is unsafe: others can write it",
        ));
    }
    if mode & 0o004 != 0 {
        eprintln!("Warning: others can read the password file");
    }
    let bytes = Zeroizing::new(std::fs::read(path).map_err(|_| {
        (Exit::Config, "The password file cannot be read")
    })?);
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        (Exit::Config, "The password file is not UTF-8 text")
    })?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    Ok(Zeroizing::new(text.to_owned()))
}

fn prompt_password() -> Result<Zeroizing<String>, Exit> {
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
    settings: AccessSettings,
    data: &Path,
) -> Result<Exit> {
    // Checked at start in `run`.
    let store = cli.store.settings().map_err(|text| anyhow!(text))?;
    let pin = Fixed(Sha256::digest(&tls.certificate).into());
    // the service signs its key list with the TLS key: its own copy
    let certificate = tls.certificate.clone();
    let private_key = Zeroizing::new(tls.private_key.clone());
    let config = im_net::server_config(
        tls.certificate.clone(),
        std::mem::take(&mut tls.private_key),
    )?;
    let endpoint =
        match code_endpoint(&cli.listen, cli.public_endpoint.as_deref()) {
            Ok(endpoint) => endpoint,
            Err(text) => return Ok(fail(Exit::Usage, text)),
        };
    tracing::info!("the codes name the server {endpoint}");
    if let Some(objects) = &cli.store.objects_endpoint {
        tracing::info!("the objects endpoint is {objects}");
    }
    let (enrollment, shown) = enrollment_plan(&mut vault, cli)?;
    let created =
        cli.setup && !cli.rotate_enrollment && enrollment.is_some();
    let mut service = QueueService::new(vault, enrollment)?;
    service.set_access_settings(settings);
    service.set_store_settings(store);
    service.set_identity(certificate, private_key)?;
    let Ok(listener) = TcpListener::bind(&cli.listen) else {
        return Ok(fail(
            Exit::Unavailable,
            "The listen address could not open",
        ));
    };
    if let Some(enrollment) = &shown {
        // A service manager starts the setup with no terminal: the
        // secret stays in the profile, and the server goes on.
        match OpenOptions::new().write(true).open("/dev/tty") {
            Ok(terminal) => {
                show_secret_on(
                    terminal,
                    enrollment,
                    endpoint,
                    pin.clone(),
                )?;
            }
            Err(_) => {
                if created {
                    eprint!("Profile created at {}. ", data.display());
                }
                eprintln!(
                    "The enrollment secret is not shown: no terminal. Show \
                     it with tnomd --show-enrollment on a terminal."
                );
            }
        }
    }
    println!("Pin: {}", pin.encode());
    println!("Listening: {}", listener.local_addr()?);
    tracing::info!("listening on {}", listener.local_addr()?);
    io::stdout().flush()?;
    run_async(listener, config, service, cli.net.settings(), logs, data)?;
    Ok(Exit::Ok)
}

/// Makes the rights and prints one code on each line.
fn vouchers(cli: &Cli, vault: Vault, tls: &TlsRecord, count: u32) -> Exit {
    let endpoint =
        match code_endpoint(&cli.listen, cli.public_endpoint.as_deref()) {
            Ok(endpoint) => endpoint,
            Err(text) => return fail(Exit::Usage, text),
        };
    let pin: Token = Fixed(Sha256::digest(&tls.certificate).into());
    let made = QueueService::new(vault, None)
        .and_then(|mut service| service.add_vouchers(count));
    let Ok(rights) = made else {
        return fail(Exit::Internal, "The vouchers could not be made");
    };
    for right in rights {
        let code = VoucherCode {
            endpoint: endpoint.clone(),
            pin: pin.clone(),
            right,
        };
        if cli.qr {
            // A voucher is a secret: the buffer is wiped after use.
            let text = code_text("", &code.encode());
            println!("{}", *text);
        } else {
            println!("{}", *code.encode());
        }
    }
    Exit::Ok
}

/// Ends the current token keys now. Old tokens are invalid at once.
fn rotate_token_keys(vault: Vault) -> Exit {
    let done = QueueService::new(vault, None)
        .and_then(|mut service| service.rotate_token_keys());
    if done.is_err() {
        return fail(Exit::Internal, "The token keys could not turn over");
    }
    println!("The token keys are ended; old tokens are invalid");
    Exit::Ok
}

/// The database has a schema version above this build.
fn newer_database(vault: &mut Vault) -> bool {
    vault
        .transaction(|conn| {
            let version: u32 =
                conn.query_row("PRAGMA user_version", [], |row| {
                    row.get(0)
                })?;
            Ok(version)
        })
        .is_ok_and(|version| version > SERVER_SCHEMA)
}

/// Prints the file that the running server wrote.
fn show_stats(profile: &Path) -> Exit {
    match stats::read(profile) {
        Ok(stats) => {
            print!("{}", stats::render(&stats));
            Exit::Ok
        }
        Err(stats::ReadError::Missing) => fail(
            Exit::Config,
            "No statistics yet; the running server writes them each \
             minute",
        ),
        Err(stats::ReadError::Damaged) => {
            fail(Exit::Config, "The statistics file cannot be read")
        }
    }
}

fn run() -> Exit {
    let env = Env::current();
    let cli: Cli = parse_args(command(&env));
    if print_meta(&cli.common, command(&env)) {
        return Exit::Ok;
    }
    let settings = match cli.access.settings() {
        Ok(settings) => settings,
        Err(text) => return fail(Exit::Usage, text),
    };
    if let Err(text) = cli.store.settings() {
        return fail(Exit::Usage, text);
    }
    if let Err(text) = check_onion(
        cli.public_endpoint.as_deref(),
        cli.store.objects_endpoint.as_deref(),
    ) {
        return fail(Exit::Usage, text);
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
    if cli.stats {
        return show_stats(&profile);
    }
    // a running server shows what it does with no -v: the info lines;
    // -v adds each connection and request. a one-time command stays quiet
    let one_time = cli.check
        || cli.print_pin
        || cli.show_enrollment
        || cli.voucher.is_some()
        || cli.rotate_token_keys
        || cli.stats;
    let base = u8::from(!one_time);
    let logs = match init_logs_from(
        &cli.common,
        brand::SERVER_LOG_ENV,
        true,
        base,
    ) {
        Ok(logs) => logs,
        Err(exit) => return fail(exit, "The log file could not open"),
    };
    if harden_process().is_err() {
        return fail(Exit::Internal, "Process protection could not start");
    }
    let exists = match profile_exists(&profile) {
        Ok(exists) => exists,
        Err(error) if error.is::<NotAProfile>() => {
            return fail(Exit::Config, &error.to_string());
        }
        Err(_) => {
            return fail(Exit::NoPermission, "The profile cannot be read");
        }
    };
    if !exists && !cli.setup && !cli.rotate_enrollment {
        return fail(Exit::Config, &SetupRequired.to_string());
    }
    let secret = match password(&cli) {
        Ok(secret) => secret,
        Err((Exit::Interrupted, _)) => return Exit::Interrupted,
        Err((exit, text)) => return fail(exit, text),
    };
    let vault = if exists && (cli.show_enrollment || cli.print_pin) {
        Vault::open_read_only(&profile, secret.as_bytes())
    } else if exists {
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
    let mut vault = match vault {
        Ok(vault) => vault,
        Err(error) if error.is::<ProfileBusy>() => {
            return fail(
                Exit::NoPermission,
                "The profile is in use by another program",
            );
        }
        Err(error) if error.is::<WrongPassword>() => {
            return fail(Exit::NoPermission, "The password is wrong");
        }
        Err(error) => {
            tracing::warn!("the profile could not open: {error:#}");
            let text = format!("The profile could not open: {error:#}");
            return fail(Exit::NoPermission, &text);
        }
    };
    // before any work: a newer database is never changed
    if newer_database(&mut vault) {
        return fail(Exit::Config, &NewerDatabase.to_string());
    }
    tracing::info!("profile opened: {}", profile.display());
    let creates = cli.setup || cli.rotate_enrollment;
    let mut tls = match tls_record(&mut vault, creates) {
        Ok(record) => record,
        Err(error) if error.is::<SetupRequired>() => {
            return fail(Exit::Config, &SetupRequired.to_string());
        }
        Err(_) => return fail(Exit::Internal, "Server failed"),
    };
    if let Some(count) = cli.voucher {
        return vouchers(&cli, vault, &tls, count);
    }
    if cli.rotate_token_keys {
        return rotate_token_keys(vault);
    }
    if cli.show_enrollment {
        let endpoint = match code_endpoint(
            &cli.listen,
            cli.public_endpoint.as_deref(),
        ) {
            Ok(endpoint) => endpoint,
            Err(text) => return fail(Exit::Usage, text),
        };
        let pin: Token = Fixed(Sha256::digest(&tls.certificate).into());
        return match stored_enrollment(&vault) {
            Ok(Some(token))
                if show_secret(&token, endpoint, pin).is_ok() =>
            {
                Exit::Ok
            }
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
    if cli.check {
        return Exit::Ok;
    }
    if cli.print_pin {
        let pin: Token = Fixed(Sha256::digest(&tls.certificate).into());
        println!("{}", pin.encode());
        return Exit::Ok;
    }
    match serve(&cli, vault, &mut tls, &logs, settings, &profile) {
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
    fn a_size_takes_its_unit() {
        assert_eq!(parse_size("2GiB"), Ok(2 << 30));
        assert_eq!(parse_size("64MiB"), Ok(64 << 20));
        assert_eq!(parse_size("512KiB"), Ok(512 << 10));
        assert_eq!(parse_size("10B"), Ok(10));
    }

    #[test]
    fn a_size_needs_a_unit() {
        for text in ["2048", "2GB", "", "-1MiB", "MiB", "1.5GiB"] {
            assert!(parse_size(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_transfer_reserve_must_be_under_the_total() {
        let args = ["tnomd", "--total-bytes", "2GiB"];
        let cli = Cli::try_parse_from(args).unwrap();
        assert!(cli.store.settings().is_err());
        let args = [
            "tnomd",
            "--total-bytes",
            "2GiB",
            "--transfer-total-bytes",
            "1GiB",
        ];
        let cli = Cli::try_parse_from(args).unwrap();
        assert!(cli.store.settings().is_ok());
    }

    #[test]
    fn the_store_defaults_are_the_documented_ones() {
        let cli = Cli::try_parse_from(["tnomd"]).unwrap();
        let store = cli.store.settings().unwrap();
        assert_eq!(store.transfer_log_bytes, 2 << 30);
        assert_eq!(store.transfer_total_bytes, 4 << 30);
        assert_eq!(store.transfer_rate_bytes, 64 << 20);
        assert_eq!(store.total_bytes, 8 << 30);
        assert!(store.endpoint.is_none());
    }

    #[test]
    fn a_listen_address_for_all_interfaces_needs_a_public_endpoint() {
        assert!(code_endpoint("0.0.0.0:7443", None).is_err());
        assert!(code_endpoint("[::]:7443", None).is_err());
        assert_eq!(
            code_endpoint("0.0.0.0:7443", Some("a.b:7443")),
            Ok("a.b:7443".into())
        );
        assert_eq!(
            code_endpoint("127.0.0.1:7443", None),
            Ok("127.0.0.1:7443".into())
        );
    }

    #[test]
    fn the_endpoint_must_have_a_valid_length() {
        assert!(code_endpoint("127.0.0.1:1", Some("")).is_err());
        let long = "a".repeat(1025);
        assert!(code_endpoint("127.0.0.1:1", Some(&long)).is_err());
        let max = "a".repeat(1024);
        assert!(code_endpoint("127.0.0.1:1", Some(&max)).is_ok());
    }

    #[test]
    fn the_code_text_has_the_code_and_a_qr_code() {
        let code = ServerCode {
            connection: ConnectionInfo {
                endpoint: "127.0.0.1:7443".into(),
                pin: Fixed([1; 32]),
            },
            enrollment: Fixed([2; 32]),
        };
        let text = server_code_text(&code);
        assert!(text.starts_with("Server code: ims1:"));
        assert!(text.lines().count() > 10);
        let line = text.lines().next().unwrap();
        let decoded = ServerCode::decode(
            line.strip_prefix("Server code: ").unwrap(),
        )
        .unwrap();
        assert_eq!(decoded.connection.endpoint, "127.0.0.1:7443");
    }

    #[test]
    fn voucher_qr_prints_a_qr_for_each_code() {
        let code = VoucherCode {
            endpoint: "127.0.0.1:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        };
        let text = code_text("", &code.encode());
        let line = text.lines().next().unwrap();
        assert_eq!(VoucherCode::decode(line), Some(code));
        assert!(text.lines().count() > 10);
        assert!(text.contains('\u{2588}'));
    }
}
