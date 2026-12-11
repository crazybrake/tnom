//! Tor for the clients: Arti on a runtime of its own, behind the
//! blocking `OnionDialer` of `im-net`.
mod bridges;
#[cfg(target_os = "ios")]
mod ios;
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
use arti_client::HasKind;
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
    #[cfg(target_os = "ios")]
    native: Option<bridges::Lease>,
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
        #[cfg(not(target_os = "ios"))]
        let config = {
            for program in
                bridges::transports(&bridges, &programs).programs
            {
                if !program.path.is_file() {
                    let name = program
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    bail!("The bridge program {name} is missing");
                }
            }
            bridges::config(&dirs, &bridges, &programs)?
        };
        #[cfg(target_os = "ios")]
        let (config, native) = {
            drop(programs);
            ios::configure(&dirs, &bridges)?
        };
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
            #[cfg(target_os = "ios")]
            native,
        }))
    }

    /// Stop Tor: the open streams close, and each later dial is not
    /// ready.
    pub fn stop(&self) {
        if let Some(runtime) = lock(&self.runtime).take() {
            #[cfg(target_os = "ios")]
            if let Some(native) = &self.native {
                native.stop();
            }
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

    /// The error of a dial that failed: before Tor was ready, or with a
    /// fault of the path to Tor (`fault`), it is `TorNotReady`, and the
    /// status shows the reason. Else the onion service is at fault.
    fn failed(&self, reason: String, fault: bool) -> anyhow::Error {
        if !fault && self.client.bootstrap_status().ready_for_traffic() {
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

impl DialError {
    /// The error is a fault of the path to Tor, not of the service.
    fn tor_fault(&self) -> bool {
        match self {
            Self::Tor(error) => tor_fault(error.kind()),
            Self::Pipe(_) => false,
        }
    }
}

/// A kind of error of the path to the Tor network: no local network, no
/// bridge, no circuit. Arti tells that it was ready long after the
/// network is gone, so the kind of the error decides.
fn tor_fault(kind: arti_client::ErrorKind) -> bool {
    use arti_client::ErrorKind as K;
    matches!(
        kind,
        K::TorAccessFailed
            | K::LocalNetworkError
            | K::TorNetworkTimeout
            | K::TransientFailure
            | K::ExternalToolFailed
            | K::BootstrapRequired
            | K::TorDirectoryUnusable
            | K::DirectoryExpired
            | K::ClockSkew
    )
}

/// The state of Tor that the screens show: a failure shows only when no
/// dial waits, also after Tor was ready.
fn status_of(
    ready: bool,
    waiting: usize,
    failure: Option<String>,
    progress: f32,
) -> TorStatus {
    if waiting == 0 {
        if let Some(reason) = failure {
            return TorStatus::Failed(reason);
        }
    }
    if ready {
        return TorStatus::Ready;
    }
    TorStatus::Connecting((progress.clamp(0.0, 1.0) * 100.0) as u8)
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
            Ok(Err(error)) => {
                let fault = error.tor_fault();
                Err(self.failed(error.to_string(), fault))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                task.abort();
                let reason = "Tor could not connect in time".into();
                Err(self.failed(reason, false))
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
        status_of(
            status.ready_for_traffic(),
            self.waiting.load(Ordering::SeqCst),
            lock(&self.failure).clone(),
            status.as_frac(),
        )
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
    fn a_fault_of_the_tor_path_is_told_apart_from_the_service() {
        use arti_client::ErrorKind as K;
        for kind in [
            K::TorAccessFailed,
            K::LocalNetworkError,
            K::TorNetworkTimeout,
            K::TransientFailure,
            K::ExternalToolFailed,
            K::BootstrapRequired,
        ] {
            assert!(tor_fault(kind), "{kind:?}");
        }
        for kind in [
            K::OnionServiceNotFound,
            K::OnionServiceNotRunning,
            K::OnionServiceConnectionFailed,
            K::OnionServiceAddressInvalid,
        ] {
            assert!(!tor_fault(kind), "{kind:?}");
        }
    }

    #[test]
    fn a_failure_after_ready_shows_when_no_dial_waits() {
        let lost = Some("network gone".to_owned());
        assert_eq!(
            status_of(true, 0, lost.clone(), 1.0),
            TorStatus::Failed("network gone".into())
        );
        assert_eq!(status_of(true, 1, lost, 1.0), TorStatus::Ready);
        assert_eq!(status_of(true, 0, None, 1.0), TorStatus::Ready);
        assert_eq!(
            status_of(false, 1, None, 0.5),
            TorStatus::Connecting(50)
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
