//! Control of a real `tnomd` child process. The binary is the release
//! build: `TNOMD_BIN`, or `tnomd` next to the tool binary.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

pub(crate) const PASSWORD: &str = "synthetic load test password";
const START_WAIT: Duration = Duration::from_secs(60);
const STOP_WAIT: Duration = Duration::from_secs(20);
/// The longest run of `tnomd --setup`, `--voucher`, or `--print-pin`.
const TOOL_WAIT: Duration = Duration::from_secs(120);

pub struct Tnomd {
    binary: PathBuf,
    dir: PathBuf,
    listen: SocketAddr,
    public: SocketAddr,
    flags: Vec<String>,
    child: Option<Child>,
    pid: u32,
}

fn find_binary() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TNOMD_BIN") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe()?;
    // the test binaries sit one level deeper, in deps/
    for dir in exe.ancestors().skip(1).take(2) {
        let path = dir.join("tnomd");
        if path.is_file() {
            return Ok(path);
        }
    }
    bail!("tnomd not found: build it with --release or set TNOMD_BIN")
}

impl Tnomd {
    /// Starts `tnomd` with its profile under `dir` (made on the first
    /// start) and waits for its listen line. `flags` are added to the
    /// command line as they are.
    pub fn start(
        dir: &Path,
        listen: SocketAddr,
        public: SocketAddr,
        flags: &[String],
    ) -> Result<Tnomd> {
        std::fs::create_dir_all(dir)?;
        let mut tnomd = Tnomd {
            binary: find_binary()?,
            dir: dir.to_owned(),
            listen,
            public,
            flags: flags.to_vec(),
            child: None,
            pid: 0,
        };
        tnomd.write_password()?;
        tnomd.ensure_profile()?;
        tnomd.spawn()?;
        Ok(tnomd)
    }

    /// The endpoint that the next start gives to `--public-endpoint`.
    pub fn set_public(&mut self, public: SocketAddr) {
        self.public = public;
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The address that the server listens on (a real port, also when
    /// `start` got port 0).
    pub fn listen(&self) -> SocketAddr {
        self.listen
    }

    /// The profile directory, for the statistics and database checks.
    pub fn profile(&self) -> PathBuf {
        self.dir.join("server")
    }

    /// SIGKILL: the process ends with no cleanup.
    pub fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// SIGTERM, then wait for the exit; SIGKILL after a deadline.
    pub fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        // SAFETY: the pid is of our own running child.
        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) };
        let deadline = Instant::now() + STOP_WAIT;
        while Instant::now() < deadline {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Starts the stopped or killed server again on the same address.
    pub fn restart(&mut self) -> Result<()> {
        self.stop();
        self.spawn()
    }

    /// Makes `n` vouchers that name `public` as the server endpoint.
    /// `tnomd` needs the profile for itself, so a running server stops
    /// first and starts again after.
    pub fn vouchers(
        &mut self,
        n: u32,
        public: SocketAddr,
    ) -> Result<Vec<String>> {
        let was_running = self.child.is_some();
        self.stop();
        let mut command = self.command(public);
        command.args(["--voucher", &n.to_string()]);
        let output = output_within(command, TOOL_WAIT);
        if was_running {
            self.spawn()?;
        }
        let output = output?;
        if !output.status.success() {
            bail!("tnomd --voucher failed: {:?}", output.status);
        }
        let codes: Vec<String> = String::from_utf8(output.stdout)?
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        if codes.len() != n as usize {
            bail!("tnomd gave {} vouchers, not {n}", codes.len());
        }
        Ok(codes)
    }

    /// The TLS pin of the server, as `--print-pin` prints it.
    pub fn pin(&self) -> Result<String> {
        let mut command = self.command(self.public);
        command.arg("--print-pin");
        let output = output_within(command, TOOL_WAIT)?;
        if !output.status.success() {
            bail!("tnomd --print-pin failed: {:?}", output.status);
        }
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    }

    fn write_password(&self) -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(self.dir.join("password"))?;
        std::io::Write::write_all(&mut file, PASSWORD.as_bytes())?;
        Ok(())
    }

    fn command(&self, public: SocketAddr) -> Command {
        let mut command = Command::new(&self.binary);
        command
            .env_clear()
            .env("HOME", &self.dir)
            .arg("-p")
            .arg(self.profile())
            .arg("--password-file")
            .arg(self.dir.join("password"))
            .arg("-l")
            .arg(self.listen.to_string())
            .arg("--public-endpoint")
            .arg(public.to_string())
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// `--setup` makes the profile. It ends with an error when it finds
    /// no terminal for the enrollment secret, which a load test does not
    /// use; so the check is that the profile opens after it.
    fn ensure_profile(&self) -> Result<()> {
        if self.profile().join("vault.db").exists() {
            return Ok(());
        }
        let mut command = self.command(self.public);
        command.arg("--setup");
        let _ = output_within(command, TOOL_WAIT)?;
        self.pin().context("tnomd --setup did not make a profile")?;
        Ok(())
    }

    fn spawn(&mut self) -> Result<()> {
        let log = File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.dir.join("tnomd.log"))?;
        let mut child = self
            .command(self.public)
            .args(&self.flags)
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .context("tnomd did not start")?;
        let stdout = child.stdout.take().unwrap();
        let (sender, receiver) = mpsc::channel();
        // the thread reads until the end of the pipe, so the child
        // never blocks on a full pipe
        std::thread::spawn(move || {
            for line in
                BufReader::new(stdout).lines().map_while(Result::ok)
            {
                if let Some(addr) = line.strip_prefix("Listening: ") {
                    let _ = sender.send(addr.trim().to_owned());
                }
            }
        });
        self.pid = child.id();
        self.child = Some(child);
        match receiver.recv_timeout(START_WAIT) {
            Ok(text) => {
                self.listen = text.parse().context("listen line")?;
                Ok(())
            }
            Err(_) => {
                self.kill();
                bail!(
                    "tnomd gave no listen line; see {}",
                    self.dir.join("tnomd.log").display()
                )
            }
        }
    }
}

/// Runs `command` to its end and gives its output. After `limit` the
/// child gets SIGKILL and the call fails.
fn output_within(mut command: Command, limit: Duration) -> Result<Output> {
    let child = command
        .stdout(Stdio::piped())
        .spawn()
        .context("tnomd did not start")?;
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    // the thread waits for the exit; the child stays a zombie until
    // then, so its pid is not used again before the kill below
    std::thread::spawn(move || {
        let _ = sender.send(child.wait_with_output());
    });
    match receiver.recv_timeout(limit) {
        Ok(output) => Ok(output?),
        Err(_) => {
            // SAFETY: the pid is of our own child that is not reaped.
            unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
            let _ = receiver.recv();
            bail!("tnomd did not end in {} s", limit.as_secs())
        }
    }
}

impl Drop for Tnomd {
    fn drop(&mut self) {
        self.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "starts a real tnomd; needs the release build"]
    fn tnomd_starts_and_gives_vouchers() {
        let dir = tempfile::tempdir().unwrap();
        let listen: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let public: SocketAddr = "127.0.0.1:7999".parse().unwrap();
        let mut tnomd =
            Tnomd::start(dir.path(), listen, public, &[]).unwrap();
        assert_ne!(tnomd.listen().port(), 0);
        assert!(std::net::TcpStream::connect(tnomd.listen()).is_ok());
        let first = tnomd.pid();
        let codes = tnomd.vouchers(3, public).unwrap();
        assert_eq!(codes.len(), 3);
        assert!(codes.iter().all(|c| c.starts_with("tnom:")), "{codes:?}");
        // the server runs again after the codes
        assert!(std::net::TcpStream::connect(tnomd.listen()).is_ok());
        assert!(!tnomd.pin().unwrap().is_empty());
        tnomd.kill();
        assert!(std::net::TcpStream::connect(tnomd.listen()).is_err());
        tnomd.restart().unwrap();
        assert!(std::net::TcpStream::connect(tnomd.listen()).is_ok());
        assert_ne!(tnomd.pid(), first);
        tnomd.stop();
    }
}
