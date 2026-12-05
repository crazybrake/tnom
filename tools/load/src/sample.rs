//! Samples of the CPU and the resident memory of some processes, and of
//! the size of the server database and its WAL, once each second.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);

/// The samples of one process.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub count: u64,
    pub cpu_peak: f64,
    pub cpu_sum: f64,
    pub rss_peak_kib: u64,
    pub rss_sum_kib: u64,
}

impl Usage {
    pub fn cpu_mean(&self) -> f64 {
        self.cpu_sum / self.count.max(1) as f64
    }

    pub fn rss_mean_kib(&self) -> u64 {
        self.rss_sum_kib / self.count.max(1)
    }

    fn add(&mut self, rss_kib: u64, cpu: f64) {
        self.count += 1;
        self.cpu_peak = self.cpu_peak.max(cpu);
        self.cpu_sum += cpu;
        self.rss_peak_kib = self.rss_peak_kib.max(rss_kib);
        self.rss_sum_kib += rss_kib;
    }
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
}

/// The lines of `ps -o pid=,rss=,%cpu=`: pid to (RSS in KiB, CPU %).
pub fn parse_ps(output: &str) -> HashMap<u32, (u64, f64)> {
    let mut found = HashMap::new();
    for line in output.lines() {
        let mut words = line.split_whitespace();
        let (Some(pid), Some(rss), Some(cpu)) =
            (words.next(), words.next(), words.next())
        else {
            continue;
        };
        let (Ok(pid), Ok(rss), Ok(cpu)) =
            (pid.parse(), rss.parse(), cpu.replace(',', ".").parse())
        else {
            continue;
        };
        found.insert(pid, (rss, cpu));
    }
    found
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
                sample(&current, &database, &mut samples);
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

fn sample(
    pids: &BTreeMap<String, u32>,
    database: &std::path::Path,
    samples: &mut Samples,
) {
    let db = file_size(&database.join("vault.db"));
    let wal = file_size(&database.join("vault.db-wal"));
    samples.db_peak = samples.db_peak.max(db);
    samples.wal_peak = samples.wal_peak.max(wal);
    samples.db_last = db;
    samples.wal_last = wal;
    if pids.is_empty() {
        return;
    }
    let list: Vec<String> = pids.values().map(u32::to_string).collect();
    // ps ends with 1 when a pid is gone; the other lines still count
    let Ok(output) = Command::new("ps")
        .args(["-o", "pid=,rss=,%cpu=", "-p", &list.join(",")])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    let found = parse_ps(&String::from_utf8_lossy(&output.stdout));
    for (name, pid) in pids {
        if let Some(&(rss, cpu)) = found.get(pid) {
            samples.usage.entry(name.clone()).or_default().add(rss, cpu);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_ps_are_read() {
        let found =
            parse_ps("  412  10240   3.5\n77 2048 0,0\nbad line\n");
        assert_eq!(found.get(&412), Some(&(10240, 3.5)));
        assert_eq!(found.get(&77), Some(&(2048, 0.0)));
        assert_eq!(found.len(), 2);
    }

    #[test]
    fn a_sample_sees_a_process_and_the_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("vault.db"), [0u8; 100]).unwrap();
        let pids =
            BTreeMap::from([("self".to_owned(), std::process::id())]);
        let mut samples = Samples::default();
        sample(&pids, dir.path(), &mut samples);
        let usage = samples.usage.get("self").expect("a sample of self");
        assert_eq!(usage.count, 1);
        assert!(usage.rss_peak_kib > 0);
        assert_eq!((samples.db_last, samples.wal_last), (100, 0));
        // the thread stops at once, before its first sample
        let sampler = Sampler::start(dir.path().to_owned());
        assert!(sampler.stop().usage.is_empty());
    }
}
