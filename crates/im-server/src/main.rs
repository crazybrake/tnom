use anyhow::{anyhow, Result};
use im_core::vault::{harden_process, random_bytes, record_put, Vault};
use im_server::QueueService;
use im_wire::{read_frame, write_frame, Fixed, Request, Token};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fmt,
    fs::OpenOptions,
    io::{self, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAX_CONNECTIONS: usize = 64;

struct Options {
    profile: PathBuf,
    listen: String,
    setup: bool,
}

#[derive(Debug)]
enum OperatorError {
    Arguments,
    SetupRequired,
}

impl fmt::Display for OperatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Arguments => "Invalid arguments; use --help",
            Self::SetupRequired => {
                "Initial setup is required; use --setup"
            }
        })
    }
}

impl std::error::Error for OperatorError {}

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

fn options() -> Result<Option<Options>> {
    let mut args = std::env::args_os().skip(1);
    let mut profile = None;
    let mut listen = None;
    let mut setup = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help") if profile.is_none() && listen.is_none() => {
                if setup || args.next().is_some() {
                    return Err(OperatorError::Arguments.into());
                }
                println!(concat!(
                    "Usage: im-server --profile PATH ",
                    "--listen HOST:PORT [--setup]\n",
                    "--setup creates or rotates the enrollment secret."
                ));
                return Ok(None);
            }
            Some("--profile") if profile.is_none() => {
                profile = Some(PathBuf::from(argument_value(&mut args)?));
            }
            Some("--listen") if listen.is_none() => {
                listen = Some(
                    argument_value(&mut args)?
                        .into_string()
                        .map_err(|_| OperatorError::Arguments)?,
                );
            }
            Some("--setup") if !setup => setup = true,
            _ => return Err(OperatorError::Arguments.into()),
        }
    }
    Ok(Some(Options {
        profile: profile.ok_or(OperatorError::Arguments)?,
        listen: listen.ok_or(OperatorError::Arguments)?,
        setup,
    }))
}

fn argument_value(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString> {
    let value = args.next().ok_or(OperatorError::Arguments)?;
    if value.is_empty() || value.to_string_lossy().starts_with("--") {
        return Err(OperatorError::Arguments.into());
    }
    Ok(value)
}

fn tls_record(vault: &mut Vault, setup: bool) -> Result<TlsRecord> {
    if let Some(record) = vault.get("server-tls")? {
        return Ok(record);
    }
    if !setup {
        return Err(OperatorError::SetupRequired.into());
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

fn listen(
    listener: TcpListener,
    config: Arc<rustls::ServerConfig>,
    service: QueueService,
) -> Result<()> {
    let service = Arc::new(Mutex::new(service));
    let active = Arc::new(AtomicUsize::new(0));
    for incoming in listener.incoming() {
        let socket = match incoming {
            Ok(socket) => socket,
            Err(_) => continue,
        };
        let Some(slot) = reserve_connection(&active) else {
            continue;
        };
        let config = config.clone();
        let service = service.clone();
        let _ = thread::Builder::new()
            .name("queue-connection".into())
            .spawn(move || {
                let _slot = slot;
                let _ = serve_connection(socket, config, service);
            });
    }
    Ok(())
}

fn run() -> Result<()> {
    let Some(options) = options()? else {
        return Ok(());
    };
    harden_process()?;
    let exists = options.profile.try_exists()?;
    if !exists && !options.setup {
        return Err(OperatorError::SetupRequired.into());
    }
    let password =
        Zeroizing::new(rpassword::prompt_password("Password: ")?);
    let mut vault = if exists {
        Vault::open(&options.profile, password.as_bytes())?
    } else {
        Vault::create(&options.profile, password.as_bytes())?
    };
    drop(password);
    let mut tls = tls_record(&mut vault, options.setup)?;
    let pin = Fixed(Sha256::digest(&tls.certificate).into());
    let config = im_net::server_config(
        tls.certificate.clone(),
        std::mem::take(&mut tls.private_key),
    )?;
    drop(tls);
    let enrollment: Option<Token> =
        if options.setup { Some(Fixed(random_bytes()?)) } else { None };
    let service = QueueService::new(vault, enrollment.clone())?;
    let listener = TcpListener::bind(&options.listen)?;
    if let Some(enrollment) = enrollment {
        let mut terminal =
            OpenOptions::new().write(true).open("/dev/tty")?;
        let encoded = Zeroizing::new(enrollment.encode());
        writeln!(terminal, "Enrollment: {}", encoded.as_str())?;
        terminal.flush()?;
    }
    println!("Pin: {}", pin.encode());
    println!("Listening: {}", listener.local_addr()?);
    io::stdout().flush()?;
    listen(listener, config, service)
}

fn main() {
    if let Err(error) = run() {
        if let Some(error) = error.downcast_ref::<OperatorError>() {
            eprintln!("{error}");
        } else {
            eprintln!("Server failed");
        }
        std::process::exit(1);
    }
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
