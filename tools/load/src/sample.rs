//! Samples of the CPU and the resident memory of some processes, and of
//! the size of the server database and its WAL, once each second.
//!
//! The numbers of a process come from `proc_pidinfo` (macOS), with no
//! child process: a spawn of `ps` fails when the tool holds over 10 240
//! open files (run 2 with 10 000 connections).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);

/// The samples of one process.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// Memory samples.
    pub count: u64,
    /// CPU samples: one less than `count` for each pid, as the CPU of a
    /// second needs two samples.
    pub cpu_count: u64,
    cpu_peak: f64,
    cpu_sum: f64,
    rss_peak_kib: u64,
    rss_sum_kib: u64,
}

impl Usage {
    /// CPU in percent of one core; `None` with no CPU sample.
    pub fn cpu_mean(&self) -> Option<f64> {
        (self.cpu_count > 0).then(|| self.cpu_sum / self.cpu_count as f64)
    }

    pub fn cpu_peak(&self) -> Option<f64> {
        (self.cpu_count > 0).then_some(self.cpu_peak)
    }

    pub fn rss_peak_kib(&self) -> Option<u64> {
        (self.count > 0).then_some(self.rss_peak_kib)
    }

    pub fn rss_mean_kib(&self) -> Option<u64> {
        (self.count > 0).then(|| self.rss_sum_kib / self.count)
    }

    fn add_rss(&mut self, rss_kib: u64) {
        self.count += 1;
        self.rss_peak_kib = self.rss_peak_kib.max(rss_kib);
        self.rss_sum_kib += rss_kib;
    }

    fn add_cpu(&mut self, cpu: f64) {
        self.cpu_count += 1;
        self.cpu_peak = self.cpu_peak.max(cpu);
        self.cpu_sum += cpu;
    }
}

/// A value with one decimal, or "n/a" when there is no sample.
pub fn one_decimal(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |value| format!("{value:.1}"))
}

/// A value in KiB as MiB with one decimal, or "n/a".
pub fn mib_of_kib(value: Option<u64>) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |kib| format!("{:.1}", kib as f64 / 1024.0),
    )
}

/// All samples of a run. A process counts only while it runs.
#[derive(Clone, Debug, Default)]
pub struct Samples {
    pub usage: BTreeMap<String, Usage>,
    /// Bytes.
    pub db_peak: u64,
    pub db_last: u64,
    pub wal_peak: u64,
    pub wal_last: u64,
    /// Samples of a process that failed for another reason than its end.
    pub errors: u64,
    pub last_error: Option<String>,
}

impl Samples {
    /// "none", or the count and the last error.
    pub fn errors_text(&self) -> String {
        match &self.last_error {
            Some(last) if self.errors > 0 => {
                format!("{} (the last: {last})", self.errors)
            }
            _ => "none".to_owned(),
        }
    }
}

/// The CPU time (user and system, ns) and the resident memory (KiB) of
/// `pid`. An error `ESRCH`: the process is gone.
#[cfg(target_os = "macos")]
#[allow(deprecated)] // the timebase calls of libc; mach2 is not needed
pub fn read_pid(pid: u32) -> std::io::Result<(u64, u64)> {
    use std::sync::OnceLock;
    static TIMEBASE: OnceLock<(u64, u64)> = OnceLock::new();
    // the CPU times of the task info are in mach time units
    let &(numer, denom) = TIMEBASE.get_or_init(|| {
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: the call fills the struct that it gets.
        let done = unsafe { libc::mach_timebase_info(&mut base) };
        if done != 0 || base.denom == 0 {
            (1, 1)
        } else {
            (u64::from(base.numer), u64::from(base.denom))
        }
    });
    let pid = libc::c_int::try_from(pid)
        .map_err(|_| std::io::Error::from_raw_os_error(libc::ESRCH))?;
    // SAFETY: a zeroed proc_taskinfo is a valid value (only integers).
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the buffer is one proc_taskinfo of `size` bytes.
    let got = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if got <= 0 {
        return Err(std::io::Error::last_os_error());
    }
    if got != size {
        return Err(std::io::Error::other("a short task info"));
    }
    let ticks = info.pti_total_user + info.pti_total_system;
    let ns =
        (u128::from(ticks) * u128::from(numer) / u128::from(denom)) as u64;
    Ok((ns, info.pti_resident_size / 1024))
}

/// Only macOS has a reader; on another system each sample is an error.
#[cfg(not(target_os = "macos"))]
pub fn read_pid(_pid: u32) -> std::io::Result<(u64, u64)> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

pub struct Sampler {
    pids: Arc<Mutex<BTreeMap<String, u32>>>,
    stop: mpsc::Sender<()>,
    thread: JoinHandle<Samples>,
}

impl Sampler {
    /// Starts the samples. `database` is the server profile directory,
    /// with `vault.db` and `vault.db-wal`.
    pub fn start(database: PathBuf) -> Sampler {
        let pids = Arc::new(Mutex::new(BTreeMap::new()));
        let (stop, stopped) = mpsc::channel();
        let shared = pids.clone();
        let thread = std::thread::spawn(move || {
            let mut samples = Samples::default();
            let mut last = HashMap::new();
            let begin = Instant::now();
            let mut tick = 1u32;
            loop {
                // the next planned sample time
                let due = begin + EVERY * tick;
                let wait = due.saturating_duration_since(Instant::now());
                match stopped.recv_timeout(wait) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => return samples,
                }
                tick += 1;
                let current = shared.lock().unwrap().clone();
                sample(&current, &database, &mut samples, &mut last);
            }
        });
        Sampler { pids, stop, thread }
    }

    /// Samples the process `pid` under `name` from now on; a restart
    /// gives the new pid under the same name.
    pub fn watch(&self, name: &str, pid: u32) {
        self.pids.lock().unwrap().insert(name.to_owned(), pid);
    }

    pub fn stop(self) -> Samples {
        let _ = self.stop.send(());
        self.thread.join().unwrap_or_default()
    }
}

fn file_size(path: &std::path::Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.len())
}

/// The last sample of a name: the CPU of a second is the difference.
struct Last {
    pid: u32,
    cpu_ns: u64,
    at: Instant,
}

fn sample(
    pids: &BTreeMap<String, u32>,
    database: &std::path::Path,
    samples: &mut Samples,
    last: &mut HashMap<String, Last>,
) {
    let db = file_size(&database.join("vault.db"));
    let wal = file_size(&database.join("vault.db-wal"));
    samples.db_peak = samples.db_peak.max(db);
    samples.wal_peak = samples.wal_peak.max(wal);
    samples.db_last = db;
    samples.wal_last = wal;
    for (name, &pid) in pids {
        let at = Instant::now();
        let (cpu_ns, rss_kib) = match read_pid(pid) {
            Ok(found) => found,
            // a killed process until its restart
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => {
                continue;
            }
            Err(error) => {
                samples.errors += 1;
                samples.last_error = Some(format!("{name}: {error}"));
                continue;
            }
        };
        let usage = samples.usage.entry(name.clone()).or_default();
        usage.add_rss(rss_kib);
        if let Some(before) = last.get(name).filter(|l| l.pid == pid) {
            let wall = at.duration_since(before.at).as_nanos() as f64;
            if wall > 0.0 {
                let busy = cpu_ns.saturating_sub(before.cpu_ns) as f64;
                usage.add_cpu(busy / wall * 100.0);
            }
        }
        last.insert(name.clone(), Last { pid, cpu_ns, at });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // read_pid has a body only on macOS; on other systems it fails
    #[cfg(target_os = "macos")]
    #[test]
    fn a_sample_of_the_own_pid_works() {
        let (cpu, rss) = read_pid(std::process::id()).expect("own pid");
        assert!(rss > 0);
        // a busy loop of 300 ms between two samples is about one core
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("vault.db"), [0u8; 100]).unwrap();
        let pids =
            BTreeMap::from([("self".to_owned(), std::process::id())]);
        let mut samples = Samples::default();
        let mut last = HashMap::new();
        sample(&pids, dir.path(), &mut samples, &mut last);
        let begin = Instant::now();
        let mut spin = 0u64;
        while begin.elapsed() < Duration::from_millis(300) {
            spin = std::hint::black_box(spin.wrapping_add(1));
        }
        sample(&pids, dir.path(), &mut samples, &mut last);
        let usage = samples.usage.get("self").expect("a sample of self");
        assert_eq!((usage.count, usage.cpu_count), (2, 1));
        // other tests run in this process too: at most each core; the
        // wrong time unit (mach ticks on Apple silicon) is 41 times off
        let cores = std::thread::available_parallelism().unwrap().get();
        let busy = usage.cpu_mean().unwrap();
        let most = 100.0 * cores as f64 + 50.0;
        assert!((50.0..most).contains(&busy), "{busy} {cpu}");
        assert!(usage.rss_peak_kib().unwrap() > 0);
        assert_eq!(samples.errors, 0);
        assert_eq!((samples.db_last, samples.wal_last), (100, 0));
        // the thread stops at once, before its first sample
        let sampler = Sampler::start(dir.path().to_owned());
        assert!(sampler.stop().usage.is_empty());
    }

    #[test]
    fn a_process_with_no_samples_shows_n_a() {
        let none = Usage::default();
        assert_eq!(one_decimal(none.cpu_mean()), "n/a");
        assert_eq!(one_decimal(none.cpu_peak()), "n/a");
        assert_eq!(mib_of_kib(none.rss_peak_kib()), "n/a");
        assert_eq!(mib_of_kib(none.rss_mean_kib()), "n/a");
        let mut one = Usage::default();
        one.add_rss(2048);
        one.add_cpu(12.34);
        assert_eq!(one_decimal(one.cpu_mean()), "12.3");
        assert_eq!(mib_of_kib(one.rss_peak_kib()), "2.0");
    }
}
