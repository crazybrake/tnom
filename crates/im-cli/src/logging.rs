use crate::{CommonArgs, Exit, LogFormat};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing_subscriber::{fmt::MakeWriter, EnvFilter};

const OWN_MODULES: [&str; 11] = [
    "gpui_macos",
    "tnom",
    "tnomd",
    "tnom_gui",
    "im_app",
    "im_core",
    "im_gui",
    "im_net",
    "im_server",
    "im_tui",
    "im_wire",
];
const LEVELS: [&str; 5] = ["error", "warn", "info", "debug", "trace"];

fn is_own(target: &str) -> bool {
    let root = target.split("::").next().unwrap_or(target);
    OWN_MODULES.contains(&root)
}

/// Builds a filter that can enable only the modules of this project.
/// Logs of dependencies can hold key material at trace level.
pub fn level_filter(
    verbose: u8,
    quiet: bool,
    environment: Option<&str>,
) -> String {
    let mut level = match (quiet, verbose) {
        (true, _) => "error",
        (false, 0) => "warn",
        (false, 1) => "info",
        (false, 2) => "debug",
        (false, _) => "trace",
    };
    let mut extra = Vec::new();
    for directive in environment.unwrap_or("").split(',') {
        let directive = directive.trim();
        if let Some(found) = LEVELS.iter().find(|name| **name == directive)
        {
            level = found;
            continue;
        }
        let Some((target, value)) = directive.split_once('=') else {
            continue;
        };
        if is_own(target) && LEVELS.contains(&value) {
            extra.push(directive.to_owned());
        }
    }
    let mut parts = vec!["off".to_owned()];
    parts.extend(OWN_MODULES.iter().map(|name| format!("{name}={level}")));
    parts.extend(extra);
    parts.join(",")
}

fn open_log(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    Ok(file)
}

#[derive(Clone)]
struct SharedFile(Arc<Mutex<File>>);

impl Write for SharedFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("log lock"))?
            .write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().map_err(|_| io::Error::other("log lock"))?.flush()
    }
}

impl<'a> MakeWriter<'a> for SharedFile {
    type Writer = SharedFile;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Keeps the log file for later reopening.
#[derive(Default)]
pub struct LogGuard {
    file: Option<(SharedFile, PathBuf)>,
}

impl LogGuard {
    /// Opens the log path again, for log rotation with SIGHUP.
    pub fn reopen(&self) -> io::Result<()> {
        let Some((shared, path)) = &self.file else {
            return Ok(());
        };
        let fresh = open_log(path)?;
        let mut file =
            shared.0.lock().map_err(|_| io::Error::other("log lock"))?;
        *file = fresh;
        Ok(())
    }
}

fn install<W>(
    common: &CommonArgs,
    filter: EnvFilter,
    writer: W,
    ansi: bool,
) where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(ansi);
    let _ = match common.log_format {
        LogFormat::Text => builder.try_init(),
        LogFormat::Json => builder.json().try_init(),
    };
}

/// Starts logging. With `stderr_allowed` false and no log file, a request
/// for log output is a usage error.
pub fn init_logs(
    common: &CommonArgs,
    filter_env: &str,
    stderr_allowed: bool,
) -> Result<LogGuard, Exit> {
    init_logs_from(common, filter_env, stderr_allowed, 0)
}

/// As `init_logs`, with `base` steps of `-v` given by default: a server
/// shows its info lines with no `-v`.
pub fn init_logs_from(
    common: &CommonArgs,
    filter_env: &str,
    stderr_allowed: bool,
    base: u8,
) -> Result<LogGuard, Exit> {
    let environment = std::env::var(filter_env).ok();
    let directives = level_filter(
        common.verbose.saturating_add(base),
        common.quiet,
        environment.as_deref(),
    );
    let filter =
        EnvFilter::try_new(directives).map_err(|_| Exit::Usage)?;
    if let Some(path) = &common.log_file {
        let file = open_log(path).map_err(|_| Exit::NoPermission)?;
        let shared = SharedFile(Arc::new(Mutex::new(file)));
        install(common, filter, shared.clone(), false);
        return Ok(LogGuard { file: Some((shared, path.clone())) });
    }
    if stderr_allowed {
        install(common, filter, io::stderr, false);
    } else if common.verbose > 0 {
        return Err(Exit::Usage);
    }
    Ok(LogGuard::default())
}

#[cfg(test)]
mod tests {
    use super::is_own;

    #[test]
    fn the_logs_of_each_executable_are_own() {
        assert!(is_own("tnom"));
        assert!(is_own("tnomd::service"));
        assert!(is_own("tnom_gui"));
        assert!(!is_own("im"));
    }
}
