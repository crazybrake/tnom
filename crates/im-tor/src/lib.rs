//! Tor for the clients: Arti on a runtime of its own, behind the
//! blocking `OnionDialer` of `im-net`.
mod bridges;
mod pipe;

pub use im_core::client::Bridges;
pub use im_net::{tor_dirs, TorDirs};

/// The variable that names the folder of the bridge programs.
pub const PT_DIR_ENV: &str = "TNOM_PT_DIR";

/// The folder of the bridge programs: `TNOM_PT_DIR`, else the folder of
/// this executable.
pub fn programs_dir() -> PathBuf {
    programs_dir_from(
        std::env::var_os(PT_DIR_ENV),
        std::env::current_exe().ok(),
    )
}

fn programs_dir_from(
    chosen: Option<std::ffi::OsString>,
    executable: Option<PathBuf>,
) -> PathBuf {
    match chosen.filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => executable
            .and_then(|path| path.parent().map(PathBuf::from))
            .unwrap_or_default(),
    }
}

/// Make the Tor of a profile.
pub fn arti(
    dirs: TorDirs,
    bridges: Bridges,
) -> Result<Arc<dyn OnionDialer>> {
    Ok(ArtiDialer::new(dirs, bridges, programs_dir())?)
}

use anyhow::{anyhow, bail, Result};
use arti_client::{
    config::BoolOrAuto, BootstrapBehavior, IsolationToken, StreamPrefs,
    TorClient,
};
use im_core::mailbox::TorNotReady;
use im_net::{OnionDialer, TorStatus};
use std::{
    collections::HashMap,
    net::TcpStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Instant,
};
use tor_hscrypto::pk::HsId;
use tor_rtcompat::tokio::TokioRustlsRuntime;

/// Tor in the process: one Arti client on a tokio runtime of its own.
/// Arti makes no connection before the first dial.
pub struct ArtiDialer {
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
    handle: tokio::runtime::Handle,
    client: Arc<TorClient<TokioRustlsRuntime>>,
    isolation: Mutex<HashMap<String, IsolationToken>>,
    /// The reason of the last dial that failed before Tor was ready.
    failure: Arc<Mutex<Option<String>>>,
    /// The bootstrap of Tor; a dial that ends does not stop it.
    bootstrap: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// The dials that wait now: while one waits, Tor is connecting.
    waiting: AtomicUsize,
}

impl ArtiDialer {
    pub fn new(
        dirs: TorDirs,
        bridges: Bridges,
        programs: PathBuf,
    ) -> Result<Arc<Self>> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tor")
            .enable_all()
            .build()?;
        // A missing program shows its name, not a silent wait.
        for program in bridges::transports(&bridges, &programs).programs {
            if !program.path.is_file() {
                let name = program
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                bail!("The bridge program {name} is missing");
            }
        }
        let config = bridges::config(&dirs, &bridges, &programs)?;
        let client = {
            let _inside = runtime.enter();
            TorClient::with_runtime(TokioRustlsRuntime::current()?)
                .config(config)
                .bootstrap_behavior(BootstrapBehavior::Manual)
                .create_unbootstrapped()?
        };
        Ok(Arc::new(Self {
            handle: runtime.handle().clone(),
            runtime: Mutex::new(Some(runtime)),
            client,
            isolation: Mutex::default(),
            failure: Arc::default(),
            bootstrap: Mutex::default(),
            waiting: AtomicUsize::new(0),
        }))
    }

    /// Stop Tor: the open streams close, and each later dial is not
    /// ready.
    pub fn stop(&self) {
        if let Some(runtime) = lock(&self.runtime).take() {
            runtime.shutdown_background();
        }
    }

    fn stopped(&self) -> bool {
        lock(&self.runtime).is_none()
    }

    /// Start the bootstrap if it does not run and Tor is not ready. A
    /// bootstrap that failed starts again at the next dial.
    fn kick(&self) {
        let mut bootstrap = lock(&self.bootstrap);
        let running =
            bootstrap.as_ref().is_some_and(|task| !task.is_finished());
        if running || self.client.bootstrap_status().ready_for_traffic() {
            return;
        }
        let client = self.client.clone();
        let failure = self.failure.clone();
        *bootstrap = Some(self.handle.spawn(async move {
            if let Err(error) = client.bootstrap().await {
                *lock(&failure) = Some(format!("{error}"));
            }
        }));
    }

    fn token(&self, isolation: &str) -> IsolationToken {
        *lock(&self.isolation)
            .entry(isolation.to_owned())
            .or_insert_with(IsolationToken::new)
    }

    /// The error of a dial that failed: before Tor was ready it is
    /// `TorNotReady`, and the status shows the reason.
    fn failed(&self, reason: String) -> anyhow::Error {
        if self.client.bootstrap_status().ready_for_traffic() {
            return anyhow!("{reason}");
        }
        *lock(&self.failure) = Some(reason.clone());
        anyhow::Error::new(TorNotReady).context(reason)
    }
}

/// The error of a dial, apart by kind: a bad address is not a fault of
/// Tor.
#[derive(Debug)]
enum DialError {
    Tor(arti_client::Error),
    Pipe(std::io::Error),
}

impl std::fmt::Display for DialError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Tor(error) => write!(f, "{error}"),
            Self::Pipe(error) => write!(f, "{error}"),
        }
    }
}

impl From<arti_client::Error> for DialError {
    fn from(error: arti_client::Error) -> Self {
        Self::Tor(error)
    }
}

impl From<std::io::Error> for DialError {
    fn from(error: std::io::Error) -> Self {
        Self::Pipe(error)
    }
}

/// One dial that waits, for the time of the dial.
struct Waiting<'a>(&'a AtomicUsize);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Drop for ArtiDialer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl OnionDialer for ArtiDialer {
    fn dial(
        &self,
        host: &str,
        port: u16,
        deadline: Instant,
        isolation: &str,
    ) -> Result<TcpStream> {
        if self.stopped() {
            return Err(
                anyhow::Error::new(TorNotReady).context("Tor stopped")
            );
        }
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        if let Err(error) = host.parse::<HsId>() {
            bail!("The onion address is not valid: {error}");
        }
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(&self.waiting);
        *lock(&self.failure) = None;
        self.kick();
        let mut prefs = StreamPrefs::new();
        prefs
            .connect_to_onion_services(BoolOrAuto::Explicit(true))
            .set_isolation(self.token(isolation));
        let client = self.client.clone();
        let (send, receive) = mpsc::sync_channel(1);
        // The wait is on this thread, not on a tokio timer, so a stop of
        // the runtime during the dial ends it with no panic.
        let task = self.handle.spawn(async move {
            let result = async {
                client.bootstrap().await?;
                let stream = client
                    .connect_with_prefs((host.as_str(), port), &prefs)
                    .await?;
                Ok::<_, DialError>(pipe::pipe(stream).await?)
            }
            .await;
            let _ = send.send(result);
        });
        let wait = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(wait) {
            Ok(Ok(stream)) => Ok(stream),
            Ok(Err(error)) => Err(self.failed(error.to_string())),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                task.abort();
                Err(self.failed("Tor could not connect in time".into()))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(anyhow::Error::new(TorNotReady).context("Tor stopped"))
            }
        }
    }

    fn stop(&self) {
        ArtiDialer::stop(self);
    }

    fn status(&self) -> TorStatus {
        if self.stopped() {
            return TorStatus::Off;
        }
        let status = self.client.bootstrap_status();
        if status.ready_for_traffic() {
            return TorStatus::Ready;
        }
        if self.waiting.load(Ordering::SeqCst) == 0 {
            if let Some(reason) = lock(&self.failure).clone() {
                return TorStatus::Failed(reason);
            }
        }
        let percent = (status.as_frac().clamp(0.0, 1.0) * 100.0) as u8;
        TorStatus::Connecting(percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A v3 onion name of a zero key: well formed, and no service.
    const NAME: &str =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaam2dqd.onion";

    /// A Tor whose only bridge is a closed local port, through a bridge
    /// program that never answers: it never reaches the network.
    fn offline(dir: &tempfile::TempDir) -> Arc<ArtiDialer> {
        use std::os::unix::fs::PermissionsExt;
        let programs = dir.path().join("pt");
        std::fs::create_dir_all(&programs).unwrap();
        let program = programs.join("lyrebird");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 10\n").unwrap();
        std::fs::set_permissions(
            &program,
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let line = "obfs4 127.0.0.1:9 0123456789ABCDEF0123456789ABCDEF01234567 cert=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA iat-mode=0";
        ArtiDialer::new(
            tor_dirs(&dir.path().join("profile")),
            Bridges::Lines(vec![line.into()]),
            programs,
        )
        .unwrap()
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(3)
    }

    #[test]
    fn status_is_connecting_then_failed_with_no_network() {
        let dir = tempfile::tempdir().unwrap();
        let tor = offline(&dir);
        assert!(matches!(tor.status(), TorStatus::Connecting(_)));
        let error = tor.dial(NAME, 443, soon(), NAME).unwrap_err();
        assert!(error.is::<TorNotReady>(), "{error:#}");
        assert!(matches!(tor.status(), TorStatus::Failed(_)));
        tor.stop();
    }

    #[test]
    fn a_failed_tor_comes_back_on_the_next_dial() {
        let dir = tempfile::tempdir().unwrap();
        let tor = offline(&dir);
        assert!(tor.dial(NAME, 443, soon(), NAME).is_err());
        assert!(matches!(tor.status(), TorStatus::Failed(_)));
        let again = tor.clone();
        let dial = std::thread::spawn(move || {
            again.dial(NAME, 443, soon(), NAME).is_err()
        });
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            !matches!(tor.status(), TorStatus::Failed(_)),
            "a new dial must start Tor again"
        );
        assert!(dial.join().unwrap());
        tor.stop();
    }

    #[test]
    fn an_invalid_onion_address_is_not_a_tor_failure() {
        let dir = tempfile::tempdir().unwrap();
        let tor = offline(&dir);
        let bad = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.onion";
        let error = tor.dial(bad, 443, soon(), bad).unwrap_err();
        assert!(!error.is::<TorNotReady>(), "{error:#}");
        assert!(matches!(tor.status(), TorStatus::Connecting(_)));
        tor.stop();
    }

    #[test]
    fn a_missing_bridge_program_gives_its_reason() {
        let dir = tempfile::tempdir().unwrap();
        let line = "obfs4 192.0.2.1:443 0123456789ABCDEF0123456789ABCDEF01234567 cert=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA iat-mode=0";
        let made = ArtiDialer::new(
            tor_dirs(&dir.path().join("profile")),
            Bridges::Lines(vec![line.into()]),
            dir.path().join("pt"),
        );
        let error = made.err().expect("a missing program must fail");
        assert_eq!(
            error.to_string(),
            "The bridge program lyrebird is missing"
        );
        let made = ArtiDialer::new(
            tor_dirs(&dir.path().join("profile")),
            Bridges::Snowflake,
            dir.path().join("pt"),
        );
        let error = made.err().expect("a missing program must fail");
        assert_eq!(
            error.to_string(),
            "The bridge program snowflake-client is missing"
        );
        // with no bridges no program is needed
        ArtiDialer::new(
            tor_dirs(&dir.path().join("profile")),
            Bridges::Off,
            dir.path().join("pt"),
        )
        .unwrap()
        .stop();
    }

    #[test]
    fn programs_dir_takes_the_override() {
        assert_eq!(
            programs_dir_from(
                Some("/opt/pt".into()),
                Some("/app/bin/tnom".into())
            ),
            PathBuf::from("/opt/pt")
        );
        assert_eq!(
            programs_dir_from(None, Some("/app/bin/tnom".into())),
            PathBuf::from("/app/bin")
        );
        assert_eq!(
            programs_dir_from(
                Some("".into()),
                Some("/app/bin/tnom".into())
            ),
            PathBuf::from("/app/bin")
        );
    }

    #[test]
    fn a_dial_after_stop_is_not_ready() {
        let dir = tempfile::tempdir().unwrap();
        let tor = offline(&dir);
        tor.stop();
        let error = tor.dial(NAME, 443, soon(), NAME).unwrap_err();
        assert!(error.is::<TorNotReady>(), "{error:#}");
    }
}
