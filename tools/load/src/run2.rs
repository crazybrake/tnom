//! Run 2: the capacity of `tnomd`. A driver on tokio talks the wire
//! protocol with no MLS and no vault: it makes logs, holds a `watch` on
//! one connection for each simulated person, and appends records on a
//! pool of other connections at the rate of each step.

use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context as _, Result};
use im_wire::voucher::VoucherCode;
use im_wire::{
    AccessToken, Blob, Operation, Outcome, Reply, Token, WatchLog,
    MAX_FETCH, MAX_FRAME,
};
use rand::RngCore;
use tokio::sync::{watch, Notify};
use tokio_rustls::TlsConnector;

use crate::conn::{self, Conn, LogKeys, REQUEST_LIMIT};
use crate::report::spread;
use crate::run1::{self, STOP};
use crate::sample::{mib_of_kib, one_decimal, Sampler, Samples};
use crate::server::Tnomd;

/// The connection limit of `tnomd` in the run: 10 000 watch
/// connections, the pool of appends, and room.
const MAX_CONNECTIONS: u32 = 11_000;
/// The token batch of `tnomd` in the run: the largest.
const BATCH: u32 = 500;

/// A step stops the run when its append p99 is over this.
pub const STOP_P99_US: u64 = 1_000_000;
/// A step stops the run when more of its appends than this are refused.
pub const STOP_REFUSED: f64 = 0.01;
/// A driver thread busier than this share of a step limits the step.
pub const DRIVER_BUSY: f64 = 0.8;
/// An event loop of the driver that lags more than this limits a step.
pub const DRIVER_LAG_US: u64 = 100_000;
/// A step whose appends start late more often than this, or send less
/// than `POOL_SENT` of the plan in the step, is a pool limit.
pub const POOL_LATE: f64 = 0.01;
pub const POOL_SENT: f64 = 0.99;

/// The counts of one step.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// Each append that left the driver, with or without an answer.
    pub appends: u64,
    /// The appends that the server took.
    pub appended: u64,
    /// The start (ms from the step start) and the time (µs) of each
    /// append that got an answer, a refusal too.
    pub timed: Vec<(u64, u64)>,
    /// The time (µs) from an append reply to the `watch` answer that
    /// names its log on another connection.
    pub wake_us: Vec<u64>,
    /// `watch` answers that came before the driver had the append reply.
    pub early: u64,
    /// `watch` answers whose record had left the ring of replies: no
    /// wake time.
    pub skipped: u64,
    /// The appends that started in the planned time of the step.
    pub sent: u64,
    /// The appends that started over 100 ms after their planned time.
    pub late: u64,
    pub late_max_ms: u64,
    /// The refusals and the lost answers by operation and code.
    pub refusals: BTreeMap<(String, String), u64>,
}

impl Tally {
    /// Counts one answer of `operation`. Gives true when the server
    /// took the request.
    pub fn answer(&mut self, operation: &str, outcome: &Outcome) -> bool {
        let taken = match outcome {
            Outcome::Ok(_) => true,
            Outcome::Error(code) => {
                let code = format!("{code:?}").to_lowercase();
                self.refuse(operation, &code);
                false
            }
        };
        if operation == "append" {
            self.appends += 1;
            self.appended += u64::from(taken);
        }
        taken
    }

    fn refuse(&mut self, operation: &str, code: &str) {
        *self
            .refusals
            .entry((operation.to_owned(), code.to_owned()))
            .or_default() += 1;
    }

    /// Counts one request of `operation` that got no answer: `why` is
    /// the kind ("no reply", "closed").
    pub fn lost(&mut self, operation: &str, why: &str) {
        self.refuse(operation, why);
        if operation == "append" {
            self.appends += 1;
        }
    }

    /// The appends that the server did not take.
    pub fn refused_appends(&self) -> u64 {
        self.refusals
            .iter()
            .filter(|((operation, _), _)| operation == "append")
            .map(|(_, count)| count)
            .sum()
    }

    pub fn refused_share(&self) -> f64 {
        self.refused_appends() as f64 / self.appends.max(1) as f64
    }

    pub fn append_us(&self) -> Vec<u64> {
        self.timed.iter().map(|(_, us)| *us).collect()
    }
}

/// One step of the run.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// Planned appends a second.
    pub rate: u32,
    pub seconds: u64,
    pub tally: Tally,
    /// The busiest worker thread of the driver: its share of the step.
    pub busiest: f64,
    /// The largest lag of the event loop of the driver.
    pub lag_us: u64,
    pub samples: Option<Samples>,
    /// Open connections of the driver at the end of the step.
    pub open: usize,
    /// The open connections that `tnomd` counts.
    pub server_active: Option<u64>,
    /// The machine slept in the step: its numbers are not valid.
    pub slept: bool,
    /// Only for the step with long requests.
    pub long: Option<Long>,
    /// Jobs still queued when the wait after the step ended: dropped,
    /// not sent in the next step.
    pub dropped: u64,
}

impl Row {
    /// The pool of appends fell behind the plan: over 1 % of the appends
    /// started late, or under 99 % of the planned appends left in the
    /// step. The append times then do not show the planned rate.
    pub fn pool_limit(&self) -> bool {
        let planned = u64::from(self.rate) * self.seconds;
        let late = self.tally.late as f64
            > POOL_LATE * self.tally.appends.max(planned) as f64;
        let short = (self.tally.sent as f64) < POOL_SENT * planned as f64;
        late || short
    }

    /// A driver thread over 80 % or a lag over 100 ms: the numbers show
    /// the driver, not the server.
    pub fn driver_limit(&self) -> bool {
        self.busiest > DRIVER_BUSY || self.lag_us > DRIVER_LAG_US
    }

    /// The stop rule: an append p99 over 1 s, or over 1 % refused.
    pub fn over(&self) -> Option<String> {
        if self.tally.appends == 0 {
            return Some("no appends".to_owned());
        }
        let share = self.tally.refused_share();
        if share > STOP_REFUSED {
            return Some(format!("{:.1} % refused", share * 100.0));
        }
        match spread(&self.tally.append_us()) {
            Some(s) if s.p99 > STOP_P99_US => {
                Some(format!("append p99 {} ms", ms(s.p99)))
            }
            Some(_) => None,
            None => Some("no answered appends".to_owned()),
        }
    }

    /// The marks of the step for the table.
    fn mark(&self) -> String {
        let mut marks = Vec::new();
        if self.slept {
            marks.push("invalid: the machine slept".to_owned());
        }
        if self.driver_limit() {
            marks.push("driver limit".to_owned());
        }
        if self.pool_limit() {
            marks.push(if self.dropped > 0 {
                format!("pool limit ({} dropped)", self.dropped)
            } else {
                "pool limit".to_owned()
            });
        }
        if let Some(over) = self.over() {
            marks.push(format!("over: {over}"));
        }
        if marks.is_empty() {
            "ok".to_owned()
        } else {
            marks.join("; ")
        }
    }

    fn label(&self) -> String {
        if self.long.is_some() {
            format!("long {}", self.rate)
        } else {
            self.rate.to_string()
        }
    }
}

/// The step with long requests: full reads of a large log, and the
/// writes of `stats.json` that `tnomd` makes each minute.
#[derive(Clone, Debug, Default)]
pub struct Long {
    /// The log that the full reads read: a fill before the step wrote
    /// it at the byte rate limit of a log.
    pub filled: Filled,
    pub fetches: Vec<FullFetch>,
    /// ms from the step start of each new `stats.json`.
    pub stats_writes: Vec<u64>,
}

/// One read of a full log, page by page.
#[derive(Clone, Copy, Debug, Default)]
pub struct FullFetch {
    /// ms from the step start.
    pub at: u64,
    pub us: u64,
    pub pages: u64,
    pub records: u64,
    pub bytes: u64,
    /// False when the end of the step or an error cut the read.
    pub complete: bool,
}

/// What run 2 found. A field that is `None` or empty was not reached.
#[derive(Debug, Default)]
pub struct Run2 {
    pub connections: usize,
    pub appenders: usize,
    pub seconds: u64,
    pub steps: Vec<u32>,
    pub error: Option<String>,
    pub plan: Option<String>,
    pub open_files: u64,
    /// The limit of open files that the run asked for.
    pub want_files: u64,
    pub setup_seconds: Option<f64>,
    /// Watch connections that opened, and the errors of the others.
    pub opened: usize,
    pub open_errors: BTreeMap<String, u64>,
    pub rows: Vec<Row>,
    pub stopped: Option<String>,
    pub sleeps: Vec<String>,
    /// The flags of `tnomd` that the run adds.
    pub server_flags: String,
}

/// The report of run 2 in markdown.
pub fn report(run: &Run2) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# run 2\n");
    if let Some(partial) = run.partial() {
        let _ = writeln!(
            out,
            "- partial run: {partial}; the capacity numbers are not valid"
        );
    }
    for sleep in &run.sleeps {
        let _ = writeln!(out, "- invalid run: {sleep}");
    }
    let steps: Vec<String> =
        run.steps.iter().map(u32::to_string).collect();
    let _ = writeln!(
        out,
        "- connections with a `watch`: {} planned, {} opened\n\
         - connections for appends: {}\n\
         - steps (appends a second): {}, each {} s",
        run.connections,
        run.opened,
        run.appenders,
        steps.join(", "),
        run.seconds
    );
    for (error, count) in &run.open_errors {
        let _ = writeln!(
            out,
            "- connections that did not open: {count}: \
                               {error}"
        );
    }
    if let Some(plan) = &run.plan {
        let _ = writeln!(out, "- logs: {plan}");
    }
    if !run.server_flags.is_empty() {
        let _ =
            writeln!(out, "- flags of `tnomd`: `{}`", run.server_flags);
    }
    if run.open_files > 0 {
        let _ = writeln!(out, "- limit of open files: {}", run.open_files);
    }
    if let Some(setup) = run.setup_seconds {
        let _ = writeln!(out, "- setup: {setup:.1} s");
    }
    if let Some(error) = &run.error {
        let _ = writeln!(out, "- error: {error}");
    }
    match &run.stopped {
        Some(why) => {
            let _ = writeln!(out, "- stopped: {why}");
        }
        None => {
            let _ =
                writeln!(out, "- stopped: no step was over the limits");
        }
    }

    let _ = writeln!(out, "\n## steps\n");
    let _ = writeln!(
        out,
        "The append time is from the request to its answer, a refusal \
         too. The wake time is from the append reply to the `watch` \
         answer that names the log on another connection (0 when the \
         `watch` answer came first). \"over\": an append p99 over \
         {} ms or over {:.0} % of the appends refused (an append with \
         no answer is a refusal). \"driver limit\": a worker thread of \
         the driver busy over {:.0} % of the step, or its event loop \
         late over {} ms. \"late\": appends that started over 100 ms \
         after their planned time. \"pool limit\": over {:.0} % of the \
         appends late, or under {:.0} % of the planned appends sent in \
         the step: the pool of append connections fell behind, so the \
         step does not count. \"sent in window\" counts the appends \
         that started in the planned time; \"done\" counts each taken \
         append, also the ones that ended after it. A wake time uses the \
         last new record of a `watch` answer; \"skipped\": its reply \
         had left the ring of the last {RING} replies of the log.\n",
        ms(STOP_P99_US),
        STOP_REFUSED * 100.0,
        DRIVER_BUSY * 100.0,
        ms(DRIVER_LAG_US),
        POOL_LATE * 100.0,
        POOL_SENT * 100.0,
    );
    let _ = writeln!(
        out,
        "| rate (/s) | appends | sent in window (/s) | done (/s) | \
         append median (ms) | \
         append p99 (ms) | append max (ms) | wakes | wake median (ms) | \
         wake p99 (ms) | refused (%) | late | mark |\n\
         | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: \
         | ---: | ---: | ---: | --- |"
    );
    for row in &run.rows {
        let tally = &row.tally;
        let appends = spread(&tally.append_us());
        let wakes = spread(&tally.wake_us);
        let field = |value: Option<u64>| value.map_or(String::new(), ms);
        let done = tally.appended as f64 / row.seconds.max(1) as f64;
        let sent = tally.sent as f64 / row.seconds.max(1) as f64;
        let _ = writeln!(
            out,
            "| {} | {} | {sent:.1} | {done:.1} | {} | {} | {} | {} | {} | \
             {} | {:.2} | {} | {} |",
            row.label(),
            tally.appends,
            field(appends.map(|s| s.median)),
            field(appends.map(|s| s.p99)),
            field(appends.map(|s| s.max)),
            wake_count(tally),
            field(wakes.map(|s| s.median)),
            field(wakes.map(|s| s.p99)),
            tally.refused_share() * 100.0,
            late(tally),
            row.mark(),
        );
    }

    let _ = writeln!(out, "\n## processes and files\n");
    let _ = writeln!(
        out,
        "CPU is the CPU time of the process (user and system, from \
         `proc_pidinfo`) in each second between two samples (100 is \
         one core); \"n/a\": no sample. \"busiest thread\" \
         is the busy time of the busiest tokio worker of the driver. \
         \"connections\": open in the driver at the end of the step, \
         and active in `tnomd` (its SIGUSR1 counters).\n\n\
         | step | tnomd CPU mean | tnomd CPU peak | tnomd RSS peak \
         (MiB) | driver CPU mean | driver RSS peak (MiB) | busiest \
         thread (%) | lag (ms) | database (MiB) | WAL (MiB) | \
         connections |\n\
         | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: \
         | ---: | --- |"
    );
    for row in &run.rows {
        let samples = row.samples.clone().unwrap_or_default();
        let usage = |name: &str| samples.usage.get(name).cloned();
        let tnomd = usage("tnomd").unwrap_or_default();
        let driver = usage("driver").unwrap_or_default();
        let rss = |usage: &crate::sample::Usage| {
            mib_of_kib(usage.rss_peak_kib())
        };
        let server = row
            .server_active
            .map_or_else(|| "?".to_owned(), |n| n.to_string());
        let _ = writeln!(
            out,
            "| {}/s | {} | {} | {} | {} | {} | {:.0} | {} | {} | {} | \
             {} / {server} |",
            row.label(),
            one_decimal(tnomd.cpu_mean()),
            one_decimal(tnomd.cpu_peak()),
            rss(&tnomd),
            one_decimal(driver.cpu_mean()),
            rss(&driver),
            row.busiest * 100.0,
            ms(row.lag_us),
            mib(samples.db_last),
            mib(samples.wal_peak),
            row.open,
        );
    }
    for row in &run.rows {
        let Some(samples) = &row.samples else { continue };
        if samples.errors > 0 {
            let _ = writeln!(
                out,
                "\n- sampler errors in the step of {}/s: {}",
                row.label(),
                samples.errors_text()
            );
        }
    }

    let _ = writeln!(out, "\n## refusals and lost answers\n");
    let any = run.rows.iter().any(|row| !row.tally.refusals.is_empty());
    if any {
        let _ = writeln!(
            out,
            "| step | operation | code | count |\n\
             | --- | --- | --- | ---: |"
        );
        for row in &run.rows {
            for ((operation, code), count) in &row.tally.refusals {
                let _ = writeln!(
                    out,
                    "| {}/s | {operation} | {code} | {count} |",
                    row.label()
                );
            }
        }
    } else {
        let _ = writeln!(out, "none");
    }

    for row in &run.rows {
        if let Some(long) = &row.long {
            long_section(&mut out, row, long);
        }
    }
    out
}

/// The section of the step with long requests: the appends that ran
/// while a full read ran, or near a write of `stats.json`, and the
/// others.
fn long_section(out: &mut String, row: &Row, long: &Long) {
    let _ = writeln!(out, "\n## long requests\n");
    let _ = writeln!(
        out,
        "At {} appends a second: a loop reads one log from its start, \
         page by page, again and again on its own connection; `tnomd` \
         writes `stats.json` each minute. Each request waits for the one \
         lock of the service. Before the step a fill of {} s wrote the \
         log: {} records of {} KiB, {} MiB ({} refused).\n",
        row.rate,
        long.filled.seconds,
        long.filled.records,
        FILL_BYTES / 1024,
        mib(long.filled.bytes),
        long.filled.refused,
    );
    let reads: Vec<u64> =
        long.fetches.iter().filter(|f| f.complete).map(|f| f.us).collect();
    if let Some(cut) = long.fetches.iter().find(|f| !f.complete) {
        let _ = writeln!(
            out,
            "- a read that the end of the step or an error cut: {} ms, \
             pages {}, records {}",
            ms(cut.us),
            cut.pages,
            cut.records
        );
    }
    match spread(&reads) {
        Some(s) => {
            let first = long.fetches[0];
            let _ = writeln!(
                out,
                "- full reads: {}, median {} ms, max {} ms; the first \
                 read: pages {}, records {}, {} MiB",
                s.count,
                ms(s.median),
                ms(s.max),
                first.pages,
                first.records,
                mib(first.bytes)
            );
        }
        None => {
            let _ = writeln!(out, "- complete full reads: none");
        }
    }
    let writes: Vec<String> = long
        .stats_writes
        .iter()
        .map(|at| format!("{:.1} s", *at as f64 / 1000.0))
        .collect();
    let _ = writeln!(
        out,
        "- writes of `stats.json` in the step: {}",
        if writes.is_empty() {
            "none".to_owned()
        } else {
            writes.join(", ")
        }
    );
    let in_read = |at: u64| {
        long.fetches.iter().any(|f| f.at <= at && at <= f.at + f.us / 1000)
    };
    let near_stats = |at: u64| {
        long.stats_writes.iter().any(|w| at + 2000 >= *w && at <= w + 500)
    };
    let mut groups: [(&str, Vec<u64>); 3] = [
        ("while a full read runs", Vec::new()),
        ("from 2 s before to 0.5 s after a stats write", Vec::new()),
        ("other", Vec::new()),
    ];
    for &(at, us) in &row.tally.timed {
        let index = if near_stats(at) {
            1
        } else if in_read(at) {
            0
        } else {
            2
        };
        groups[index].1.push(us);
    }
    let _ = writeln!(
        out,
        "\n| appends | count | median (ms) | p99 (ms) | max (ms) |\n\
         | --- | ---: | ---: | ---: | ---: |"
    );
    for (name, values) in &groups {
        match spread(values) {
            Some(s) => {
                let _ = writeln!(
                    out,
                    "| {name} | {} | {} | {} | {} |",
                    s.count,
                    ms(s.median),
                    ms(s.p99),
                    ms(s.max)
                );
            }
            None => {
                let _ = writeln!(out, "| {name} | 0 | | | |");
            }
        }
    }
}

/// The wakes, and of them the ones before the append reply.
fn wake_count(tally: &Tally) -> String {
    let mut notes = Vec::new();
    if tally.early > 0 {
        notes.push(format!("{} first", tally.early));
    }
    if tally.skipped > 0 {
        notes.push(format!("{} skipped", tally.skipped));
    }
    match notes.is_empty() {
        true => tally.wake_us.len().to_string(),
        false => format!("{} ({})", tally.wake_us.len(), notes.join(", ")),
    }
}

/// The late appends and the latest one.
fn late(tally: &Tally) -> String {
    match tally.late {
        0 => "0".to_owned(),
        late => format!("{late} (max {} ms)", tally.late_max_ms),
    }
}

/// µs as ms with one decimal.
fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

impl Run2 {
    /// A run is valid when it ended with no error and the machine did
    /// not sleep. The verdict on the server is in the numbers.
    pub fn valid(&self) -> bool {
        self.error.is_none()
            && self.sleeps.is_empty()
            && self.partial().is_none()
    }

    /// Why the run has fewer connections than planned, or may get
    /// fewer: some did not open, or the limit of open files is lower
    /// than the run asked for.
    pub fn partial(&self) -> Option<String> {
        let mut why = Vec::new();
        if self.opened < self.connections {
            let errors: Vec<String> = self
                .open_errors
                .iter()
                .map(|(error, count)| format!("{count}: {error}"))
                .collect();
            why.push(format!(
                "{} of {} connections opened ({})",
                self.opened,
                self.connections,
                if errors.is_empty() {
                    "no error noted".to_owned()
                } else {
                    errors.join("; ")
                }
            ));
        }
        if self.open_files < self.want_files {
            why.push(format!(
                "the limit of open files is {}, the run asked for {}",
                self.open_files, self.want_files
            ));
        }
        (!why.is_empty()).then(|| why.join("; "))
    }
}

pub struct Args {
    pub connections: usize,
    pub steps: Vec<u32>,
    pub seconds: u64,
    pub dir: PathBuf,
    /// Connections for the appends, apart from the `watch` ones.
    pub appenders: usize,
    /// Worker threads of the driver.
    pub threads: usize,
}

/// The sizes of the shared logs: groups of 10, 100, and 1000 senders.
const GROUP_SIZES: [usize; 3] = [10, 100, 1000];
/// The most appends a minute that the driver plans for one log: under
/// the 300 of `tnomd`, with room for the jitter of the plan.
const LOG_RATE: u64 = 280;
/// A text and a group event (one append in ten).
const TEXT_BYTES: usize = 1024;
const EVENT_BYTES: usize = 16 * 1024;
const WATCH_WAIT: u32 = 30;
/// The `watch` deadline of `tnom`: the wait and time for the reply.
const WATCH_LIMIT: Duration = Duration::from_secs(70);
/// An append that starts this much after its planned time is late.
const LATE_MS: u64 = 100;
/// The records of the fill of the log of the long requests: 4 of 64 KiB
/// a second is 15 MiB a minute, under the 16 MiB of a log.
const FILL_BYTES: usize = 64 * 1024;
const FILL_RATE: u64 = 4;
/// The append replies that each log keeps for the wake times.
const RING: usize = 256;
/// TLS handshakes at one time while the connections open.
const OPENING: usize = 64;
/// Connections that make the logs.
const MAKERS: usize = 8;
/// The vouchers of the run: one registration is enough, the others
/// are spare.
const RIGHTS: u32 = 3;
/// The pause before a new connection after a lost one.
const RETRY: Duration = Duration::from_secs(1);
/// The lag probe of the event loop.
const LAG_EVERY: Duration = Duration::from_millis(10);
/// The wait for the appends of a step after its last planned one.
const DRAIN: Duration = Duration::from_secs(35);
/// The wait for the SIGUSR1 counters line of `tnomd`.
const COUNTERS_WAIT: Duration = Duration::from_secs(3);
/// No step is measured.
const NONE: usize = usize::MAX;

/// The logs of a run and who watches each.
#[derive(Clone, Debug)]
pub struct Plan {
    pub people: usize,
    /// (size, count) of the groups of each size.
    pub groups: Vec<(usize, usize)>,
    /// The logs that each person watches.
    pub watch: Vec<Vec<usize>>,
    /// Logs `0..people` are the own logs of the people; the group logs
    /// come after them.
    pub logs: usize,
}

impl Plan {
    /// Each person has an own log and watches the log of the next
    /// person, as in a chat of two. For each group size up to the
    /// count of people, the people make groups of that size in order;
    /// each member watches the log of its group.
    pub fn new(people: usize) -> Plan {
        let mut watch: Vec<Vec<usize>> = (0..people)
            .map(|person| vec![(person + 1) % people.max(1)])
            .collect();
        let mut logs = people;
        let mut groups = Vec::new();
        for size in GROUP_SIZES.into_iter().filter(|s| *s <= people) {
            let count = people / size;
            groups.push((size, count));
            for group in 0..count {
                for list in &mut watch[group * size..(group + 1) * size] {
                    list.push(logs);
                }
                logs += 1;
            }
        }
        Plan { people, groups, watch, logs }
    }

    /// The highest total rate that keeps each log under `LOG_RATE` a
    /// minute: the appends go to the logs in turn.
    pub fn max_rate(&self) -> u32 {
        (self.logs as u64 * LOG_RATE / 60) as u32
    }

    fn describe(&self) -> String {
        let groups: Vec<String> = self
            .groups
            .iter()
            .map(|(size, count)| format!("{count} of {size}"))
            .collect();
        format!(
            "{} ({} own logs, one for each person; group logs: {}); each \
             person watches the log of the next person and the log of \
             each of its groups; the appends go to the logs in turn, so \
             the highest step under {LOG_RATE} appends a minute for each \
             log is {} a second",
            self.logs,
            self.people,
            if groups.is_empty() {
                "none".into()
            } else {
                groups.join(", ")
            },
            self.max_rate()
        )
    }
}

/// One log with its tokens, and the replies of its last appends.
struct Track {
    keys: LogKeys,
    replies: Mutex<VecDeque<(u64, Instant)>>,
    appended: AtomicU64,
}

/// The state that each task of the driver shares.
struct Shared {
    address: SocketAddr,
    tls: TlsConnector,
    logs: Vec<Track>,
    tally: Mutex<Tally>,
    /// The index of the step that is measured, or `NONE`.
    step: AtomicUsize,
    begin: Mutex<Instant>,
    /// The planned time of the measured step, ms from its start.
    window_ms: AtomicU64,
    open: AtomicUsize,
    outstanding: AtomicU64,
    drained: Notify,
    lag_us: AtomicU64,
    slept: AtomicBool,
    sleeps: Mutex<Vec<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// Counts into the tally only while `step` is measured.
    fn record(&self, step: usize, count: impl FnOnce(&mut Tally)) {
        if step != NONE && self.step.load(Ordering::SeqCst) == step {
            count(&mut lock(&self.tally));
        }
    }

    fn offset_ms(&self, at: Instant) -> u64 {
        at.saturating_duration_since(*lock(&self.begin)).as_millis() as u64
    }

    fn finish_job(&self) {
        if self.outstanding.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.drained.notify_waiters();
        }
    }

    /// A new connection after a lost one; none when the run stops.
    async fn reopen(
        &self,
        stop: &mut watch::Receiver<bool>,
    ) -> Option<Conn> {
        loop {
            if stopping(stop) {
                return None;
            }
            if let Ok(conn) = Conn::open(self.address, &self.tls).await {
                self.open.fetch_add(1, Ordering::SeqCst);
                return Some(conn);
            }
            tokio::select! {
                () = tokio::time::sleep(RETRY) => {}
                _ = stop.changed() => return None,
            }
        }
    }

    /// The wake time of `seq`, the last new record of a `watch` answer
    /// at `woke`. A reply that left the ring gives no time.
    fn wake(&self, step: usize, log: usize, seq: u64, woke: Instant) {
        let replies = lock(&self.logs[log].replies);
        let reply = replies
            .iter()
            .find(|(known, _)| *known == seq)
            .map(|(_, at)| *at);
        let gone = reply.is_none()
            && replies.len() == RING
            && replies.iter().all(|(known, _)| *known > seq);
        drop(replies);
        self.record(step, |tally| match reply {
            Some(at) if woke >= at => {
                tally.wake_us.push((woke - at).as_micros() as u64);
            }
            None if gone => tally.skipped += 1,
            // the reader woke before the driver had the append reply
            _ => {
                tally.early += 1;
                tally.wake_us.push(0);
            }
        });
    }
}

fn stopping(stop: &watch::Receiver<bool>) -> bool {
    *stop.borrow() || STOP.load(Ordering::SeqCst)
}

/// One person: a `watch` on its logs; after each answer a fetch of the
/// new records of each log that it names, as a client does.
async fn watcher(
    shared: Arc<Shared>,
    logs: Vec<usize>,
    conn: Conn,
    mut stop: watch::Receiver<bool>,
) {
    let mut conn = Some(conn);
    let mut after = vec![0u64; logs.len()];
    loop {
        let Some(current) = conn.as_mut() else {
            conn = shared.reopen(&mut stop).await;
            if conn.is_none() {
                return;
            }
            continue;
        };
        let entries = logs
            .iter()
            .zip(&after)
            .map(|(&log, &after)| WatchLog {
                log: shared.logs[log].keys.id.clone(),
                read: shared.logs[log].keys.read.clone(),
                after,
            })
            .collect();
        let operation =
            Operation::Watch { logs: entries, wait: WATCH_WAIT };
        let result = tokio::select! {
            result = current.call(operation, WATCH_LIMIT) => result,
            _ = stop.changed() => return,
        };
        let woke = Instant::now();
        let step = shared.step.load(Ordering::SeqCst);
        let changed = match result {
            Ok(Outcome::Ok(Reply::Changed { logs })) => logs,
            Ok(outcome) => {
                shared.record(step, |tally| {
                    if tally.answer("watch", &outcome) {
                        tally.lost("watch", "unexpected reply");
                    }
                });
                tokio::select! {
                    () = tokio::time::sleep(RETRY) => {}
                    _ = stop.changed() => return,
                }
                continue;
            }
            Err(_) => {
                shared
                    .record(step, |tally| tally.lost("watch", "no reply"));
                shared.open.fetch_sub(1, Ordering::SeqCst);
                conn = None;
                continue;
            }
        };
        for (index, &log) in logs.iter().enumerate() {
            if !changed.contains(&shared.logs[log].keys.id) {
                continue;
            }
            let Some(current) = conn.as_mut() else { break };
            match fetch_new(current, &shared, log, &mut after[index], step)
                .await
            {
                Ok(Some(seq)) => shared.wake(step, log, seq, woke),
                Ok(None) => {}
                Err(_) => {
                    shared.record(step, |tally| {
                        tally.lost("fetch", "no reply")
                    });
                    shared.open.fetch_sub(1, Ordering::SeqCst);
                    conn = None;
                }
            }
        }
    }
}

/// A page may have more after it: it is full by count, or its records
/// fill over half a frame (the server ends a page at the frame size).
fn more_pages(records: &[im_wire::Record]) -> bool {
    let bytes: usize = records
        .iter()
        .map(|record| {
            record.payload.as_ref().map_or(0, |p| p.data().len())
        })
        .sum();
    records.len() >= MAX_FETCH as usize || bytes * 4 / 3 > MAX_FRAME / 2
}

/// Fetches the records of `log` after `after` and moves `after` to the
/// last one. Gives the last new `seq`. An error is a lost connection.
async fn fetch_new(
    conn: &mut Conn,
    shared: &Shared,
    log: usize,
    after: &mut u64,
    step: usize,
) -> Result<Option<u64>> {
    let mut last = None;
    loop {
        let keys = &shared.logs[log].keys;
        let operation = Operation::Fetch {
            log: keys.id.clone(),
            read: keys.read.clone(),
            after: *after,
            limit: MAX_FETCH,
        };
        let outcome = conn.call(operation, REQUEST_LIMIT).await?;
        let Outcome::Ok(Reply::Records { records, .. }) = outcome else {
            shared.record(step, |tally| {
                if tally.answer("fetch", &outcome) {
                    tally.lost("fetch", "unexpected reply");
                }
            });
            return Ok(last);
        };
        for record in &records {
            last = Some(record.seq);
            *after = (*after).max(record.seq);
        }
        if !more_pages(&records) {
            return Ok(last);
        }
    }
}

/// One planned append.
struct Job {
    step: usize,
    log: usize,
    size: usize,
    planned: Instant,
}

/// The queue of the pool of appends. No task holds its lock across an
/// `.await`: a task with no job waits for `ready`, not in the lock.
#[derive(Default)]
struct JobQueue {
    jobs: Mutex<VecDeque<Job>>,
    ready: Notify,
    closed: AtomicBool,
}

impl JobQueue {
    fn push(&self, job: Job) {
        lock(&self.jobs).push_back(job);
        self.ready.notify_one();
    }

    /// The next job; none when the queue is closed and empty.
    async fn take(&self) -> Option<Job> {
        loop {
            let ready = self.ready.notified();
            tokio::pin!(ready);
            // in place before the check, so that a push between the
            // check and the wait wakes it
            ready.as_mut().enable();
            if let Some(job) = lock(&self.jobs).pop_front() {
                return Some(job);
            }
            if self.closed.load(Ordering::SeqCst) {
                return None;
            }
            ready.await;
        }
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.ready.notify_waiters();
    }
}

type Jobs = Arc<JobQueue>;

/// One connection of the pool: it takes the next job and appends it.
async fn appender(
    shared: Arc<Shared>,
    jobs: Jobs,
    conn: Conn,
    mut stop: watch::Receiver<bool>,
) {
    let mut conn = Some(conn);
    loop {
        let job = jobs.take().await;
        let Some(job) = job else { return };
        let mut bytes = vec![0u8; job.size];
        rand::thread_rng().fill_bytes(&mut bytes);
        let track = &shared.logs[job.log];
        let record = Blob::new(bytes);
        let started = Instant::now();
        let late = started.saturating_duration_since(job.planned);
        let result = match (conn.as_mut(), record) {
            (Some(current), Ok(record)) => {
                let operation = Operation::Append {
                    log: track.keys.id.clone(),
                    write: track.keys.write.clone(),
                    record,
                    record_hash: None,
                };
                current
                    .call(operation, REQUEST_LIMIT)
                    .await
                    .map_err(|_| "no reply")
            }
            (None, _) => Err("closed"),
            (_, Err(_)) => Err("record too large"),
        };
        let replied = Instant::now();
        if let Ok(Outcome::Ok(Reply::Appended { seq })) = &result {
            let mut replies = lock(&track.replies);
            if replies.len() == RING {
                replies.pop_front();
            }
            replies.push_back((*seq, replied));
            drop(replies);
            track.appended.fetch_add(1, Ordering::Relaxed);
        }
        let at = shared.offset_ms(started);
        let in_window = at <= shared.window_ms.load(Ordering::SeqCst);
        let spent = (replied - started).as_micros() as u64;
        shared.record(job.step, |tally| {
            tally.sent += u64::from(in_window);
            let late = late.as_millis() as u64;
            if late > LATE_MS {
                tally.late += 1;
            }
            tally.late_max_ms = tally.late_max_ms.max(late);
            match &result {
                Ok(outcome) => {
                    tally.answer("append", outcome);
                    tally.timed.push((at, spent));
                }
                Err(why) => tally.lost("append", why),
            }
        });
        if matches!(result, Err("no reply")) {
            shared.open.fetch_sub(1, Ordering::SeqCst);
            conn = None;
        }
        if conn.is_none() {
            conn = shared.reopen(&mut stop).await;
        }
        shared.finish_job();
    }
}

/// Probes the lag of the event loop: a sleep that ends late.
async fn lag_probe(shared: Arc<Shared>) {
    loop {
        let before = Instant::now();
        tokio::time::sleep(LAG_EVERY).await;
        let lag = before.elapsed().saturating_sub(LAG_EVERY);
        shared.lag_us.fetch_max(lag.as_micros() as u64, Ordering::SeqCst);
    }
}

/// Notes each sleep of the machine: the wall clock runs ahead of the
/// monotonic one.
async fn sleep_probe(shared: Arc<Shared>, start: u64) {
    let mut last = (Instant::now(), run1::now_ms());
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let now = (Instant::now(), run1::now_ms());
        let wall = now.1.saturating_sub(last.1);
        if let Some(gap) = run1::slept(wall, now.0 - last.0) {
            let at = last.1.saturating_sub(start) as f64 / 1000.0;
            lock(&shared.sleeps).push(format!(
                "the machine slept for {:.0} s at {at:.1} s",
                gap as f64 / 1000.0
            ));
            shared.slept.store(true, Ordering::SeqCst);
        }
        last = now;
    }
}

/// What the fill wrote to the log of the long requests.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filled {
    pub seconds: u64,
    pub records: u64,
    pub bytes: u64,
    pub refused: u64,
}

/// Appends records of `FILL_BYTES` to `log` for `seconds` at `FILL_RATE`
/// a second, the byte rate limit of a log, on its own connection.
async fn fill(shared: &Arc<Shared>, log: usize, seconds: u64) -> Filled {
    let mut filled = Filled { seconds, ..Filled::default() };
    let (_keep, mut stop) = watch::channel(false);
    let Some(mut conn) = shared.reopen(&mut stop).await else {
        return filled;
    };
    let keys = &shared.logs[log].keys;
    let begin = Instant::now();
    for k in 0..seconds * FILL_RATE {
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let planned = begin + Duration::from_secs(k) / FILL_RATE as u32;
        tokio::time::sleep_until(planned.into()).await;
        let mut bytes = vec![0u8; FILL_BYTES];
        rand::thread_rng().fill_bytes(&mut bytes);
        let Ok(record) = Blob::new(bytes) else { break };
        let operation = Operation::Append {
            log: keys.id.clone(),
            write: keys.write.clone(),
            record,
            record_hash: None,
        };
        match conn.call(operation, REQUEST_LIMIT).await {
            Ok(Outcome::Ok(_)) => {
                filled.records += 1;
                filled.bytes += FILL_BYTES as u64;
            }
            Ok(Outcome::Error(_)) => filled.refused += 1,
            Err(_) => {
                filled.refused += 1;
                match shared.reopen(&mut stop).await {
                    Some(new) => conn = new,
                    None => break,
                }
            }
        }
    }
    shared.open.fetch_sub(1, Ordering::SeqCst);
    filled
}

/// Reads one log from its start, page by page, again and again until
/// `stop`.
async fn full_reads(
    shared: Arc<Shared>,
    log: usize,
    mut stop: watch::Receiver<bool>,
) -> Vec<FullFetch> {
    let mut found = Vec::new();
    let Some(mut conn) = shared.reopen(&mut stop).await else {
        return found;
    };
    let keys = &shared.logs[log].keys;
    while !stopping(&stop) {
        let started = Instant::now();
        let mut fetch = FullFetch {
            at: shared.offset_ms(started),
            ..FullFetch::default()
        };
        let mut after = 0;
        // a read that the stop or an error cut is kept as not complete
        let ended = loop {
            let operation = Operation::Fetch {
                log: keys.id.clone(),
                read: keys.read.clone(),
                after,
                limit: MAX_FETCH,
            };
            let result = tokio::select! {
                result = conn.call(operation, REQUEST_LIMIT) => result,
                _ = stop.changed() => break true,
            };
            let Ok(Outcome::Ok(Reply::Records { records, .. })) = result
            else {
                break true;
            };
            fetch.pages += 1;
            fetch.records += records.len() as u64;
            for record in &records {
                after = after.max(record.seq);
                let size =
                    record.payload.as_ref().map_or(0, |p| p.data().len());
                fetch.bytes += size as u64;
            }
            if !more_pages(&records) {
                fetch.complete = true;
                break false;
            }
        };
        fetch.us = started.elapsed().as_micros() as u64;
        found.push(fetch);
        if ended {
            break;
        }
    }
    shared.open.fetch_sub(1, Ordering::SeqCst);
    found
}

/// The times of the new `stats.json` files, by their change time.
async fn stats_writes(
    shared: Arc<Shared>,
    path: PathBuf,
    mut stop: watch::Receiver<bool>,
) -> Vec<u64> {
    let modified = |meta: std::io::Result<std::fs::Metadata>| {
        meta.and_then(|meta| meta.modified()).ok()
    };
    let mut last = modified(tokio::fs::metadata(&path).await);
    let mut found = Vec::new();
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(100)) => {}
            _ = stop.changed() => return found,
        }
        let now = modified(tokio::fs::metadata(&path).await);
        if now.is_some() && now != last {
            found.push(shared.offset_ms(Instant::now()));
            last = now;
        }
    }
}

/// The active connections in `tnomd`: SIGUSR1 makes it log its
/// counters. None when the line does not come in time.
async fn server_active(log: &Path, pid: u32) -> Option<u64> {
    let count = |text: &str| text.matches(" counters").count();
    let before = count(&tokio::fs::read_to_string(log).await.ok()?);
    // SAFETY: the pid is of our own running child.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGUSR1) };
    let deadline = Instant::now() + COUNTERS_WAIT;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let text = tokio::fs::read_to_string(log).await.ok()?;
        if count(&text) > before {
            return parse_active(&text);
        }
    }
    None
}

/// The `active=` value of the last counters line of a `tnomd` log.
fn parse_active(text: &str) -> Option<u64> {
    let line =
        text.lines().rev().find(|line| line.contains(" counters"))?;
    let rest = line.split_once("active=")?.1;
    let digits: String =
        rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// What the steps need besides the shared state.
struct Context {
    shared: Arc<Shared>,
    jobs: Jobs,
    plan: Plan,
    seconds: u64,
    profile: PathBuf,
    log: PathBuf,
    pid: u32,
    /// The appends planned so far; it picks the log and the size.
    next: u64,
}

fn busy_times() -> Vec<Duration> {
    let metrics = tokio::runtime::Handle::current().metrics();
    (0..metrics.num_workers())
        .map(|worker| metrics.worker_total_busy_duration(worker))
        .collect()
}

/// Runs one step at `rate` appends a second; `long` adds the full reads
/// of the filled log and the watch of `stats.json`.
async fn step(
    context: &mut Context,
    index: usize,
    rate: u32,
    long: Option<Filled>,
) -> Result<Row> {
    let shared = context.shared.clone();
    let sampler = Sampler::start(context.profile.clone());
    sampler.watch("tnomd", context.pid);
    sampler.watch("driver", std::process::id());
    *lock(&shared.tally) = Tally::default();
    let begin = Instant::now();
    *lock(&shared.begin) = begin;
    shared.lag_us.store(0, Ordering::SeqCst);
    shared.slept.store(false, Ordering::SeqCst);
    shared.window_ms.store(context.seconds * 1000, Ordering::SeqCst);
    let busy = busy_times();
    shared.step.store(index, Ordering::SeqCst);

    let (stop_long, long_stop) = watch::channel(false);
    let extra = long.map(|filled| {
        let reads = tokio::spawn(full_reads(
            shared.clone(),
            context.plan.logs,
            long_stop.clone(),
        ));
        let stats = context.profile.join("stats.json");
        let writes =
            tokio::spawn(stats_writes(shared.clone(), stats, long_stop));
        (filled, reads, writes)
    });

    let total = u64::from(rate) * context.seconds;
    let logs = context.plan.logs as u64;
    for k in 0..total {
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let planned =
            begin + Duration::from_secs_f64(k as f64 / f64::from(rate));
        tokio::time::sleep_until(planned.into()).await;
        let n = context.next;
        context.next += 1;
        let size = if n % 10 == 9 { EVENT_BYTES } else { TEXT_BYTES };
        let job =
            Job { step: index, log: (n % logs) as usize, size, planned };
        shared.outstanding.fetch_add(1, Ordering::SeqCst);
        context.jobs.push(job);
    }
    // the share of the busiest thread is of the planned time only
    let window = begin.elapsed();
    let busiest = busy_times()
        .iter()
        .zip(busy.iter().chain(std::iter::repeat(&Duration::ZERO)))
        .map(|(now, before)| {
            (*now - *before).as_secs_f64() / window.as_secs_f64()
        })
        .fold(0.0, f64::max);
    let _ = stop_long.send(true);
    let long = match extra {
        Some((filled, reads, writes)) => Some(Long {
            filled,
            fetches: reads.await.unwrap_or_default(),
            stats_writes: writes.await.unwrap_or_default(),
        }),
        None => None,
    };
    // the answers of the last appends
    let deadline = tokio::time::Instant::now() + DRAIN;
    let mut dropped = 0;
    loop {
        let drained = shared.drained.notified();
        tokio::pin!(drained);
        drained.as_mut().enable();
        if shared.outstanding.load(Ordering::SeqCst) == 0 {
            break;
        }
        tokio::select! {
            () = drained => {}
            () = tokio::time::sleep_until(deadline) => {
                dropped =
                    drop_queued(&context.jobs, || shared.finish_job());
                break;
            }
        }
    }
    shared.step.store(NONE, Ordering::SeqCst);
    let tally = std::mem::take(&mut *lock(&shared.tally));
    let samples =
        tokio::task::spawn_blocking(move || sampler.stop()).await.ok();
    Ok(Row {
        rate,
        seconds: context.seconds,
        tally,
        busiest,
        lag_us: shared.lag_us.load(Ordering::SeqCst),
        samples,
        open: shared.open.load(Ordering::SeqCst),
        server_active: server_active(&context.log, context.pid).await,
        slept: shared.slept.load(Ordering::SeqCst),
        long,
        dropped,
    })
}

/// Takes each job that still waits in the queue, so that the next step
/// does not send it. The jobs in flight end by themselves.
/// `finish` runs once for each dropped job.
fn drop_queued(queue: &JobQueue, finish: impl Fn()) -> u64 {
    let dropped = std::mem::take(&mut *lock(&queue.jobs));
    for _ in &dropped {
        finish();
    }
    dropped.len() as u64
}

/// The open of many connections, `OPENING` at a time. Gives the
/// connections that opened, in order, and the errors of the others.
async fn open_many(
    address: SocketAddr,
    tls: &TlsConnector,
    count: usize,
) -> (Vec<Option<Conn>>, BTreeMap<String, u64>) {
    let gate = Arc::new(tokio::sync::Semaphore::new(OPENING));
    let mut tasks = Vec::with_capacity(count);
    for _ in 0..count {
        let gate = gate.clone();
        let tls = tls.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = gate.acquire_owned().await;
            Conn::open(address, &tls).await
        }));
    }
    let mut conns = Vec::with_capacity(count);
    let mut errors = BTreeMap::new();
    for task in tasks {
        match task.await {
            Ok(Ok(conn)) => conns.push(Some(conn)),
            Ok(Err(error)) => {
                *errors
                    .entry(format!("{:#}", error.root_cause()))
                    .or_default() += 1;
                conns.push(None);
            }
            Err(error) => {
                *errors.entry(format!("task: {error}")).or_default() += 1;
                conns.push(None);
            }
        }
    }
    (conns, errors)
}

/// Makes the logs of the plan on `MAKERS` connections at a time.
async fn make_logs(
    address: SocketAddr,
    tls: &TlsConnector,
    tokens: Vec<AccessToken>,
) -> Result<Vec<LogKeys>> {
    let count = tokens.len();
    let chunk = count.div_ceil(MAKERS).max(1);
    let mut tasks = Vec::new();
    let mut tokens = tokens.into_iter();
    loop {
        let part: Vec<AccessToken> = tokens.by_ref().take(chunk).collect();
        if part.is_empty() {
            break;
        }
        let tls = tls.clone();
        tasks.push(tokio::spawn(async move {
            let mut conn = Conn::open(address, &tls).await?;
            let mut made = Vec::with_capacity(part.len());
            for token in part {
                made.push(conn::create_log(&mut conn, token).await?);
            }
            Ok::<_, anyhow::Error>(made)
        }));
    }
    let mut logs = Vec::with_capacity(count);
    for task in tasks {
        logs.extend(task.await??);
    }
    Ok(logs)
}

/// The setup in the runtime: tokens, logs, connections; then the steps
/// and the step with long requests.
async fn drive_async(
    args: &Args,
    server: &ServerInfo,
    found: &mut Run2,
) -> Result<()> {
    let began = Instant::now();
    let plan = Plan::new(args.connections);
    found.plan = Some(plan.describe());
    let tls = conn::connector(&server.pin)?;
    let mut setup = Conn::open(server.address, &tls).await?;
    let tokens =
        conn::chat_tokens(&mut setup, &server.rights, plan.logs + 1)
            .await?;
    drop(setup);
    ensure!(
        tokens.len() == plan.logs + 1,
        "the vouchers gave {} chat tokens, the plan needs {}: raise \
         --chat-budget",
        tokens.len(),
        plan.logs + 1
    );
    let keys = make_logs(server.address, &tls, tokens).await?;
    let logs: Vec<Track> = keys
        .into_iter()
        .map(|keys| Track {
            keys,
            replies: Mutex::new(VecDeque::with_capacity(RING)),
            appended: AtomicU64::new(0),
        })
        .collect();
    let shared = Arc::new(Shared {
        address: server.address,
        tls: tls.clone(),
        logs,
        tally: Mutex::new(Tally::default()),
        step: AtomicUsize::new(NONE),
        begin: Mutex::new(Instant::now()),
        window_ms: AtomicU64::new(0),
        open: AtomicUsize::new(0),
        outstanding: AtomicU64::new(0),
        drained: Notify::new(),
        lag_us: AtomicU64::new(0),
        slept: AtomicBool::new(false),
        sleeps: Mutex::new(Vec::new()),
    });
    let (stop, stopped) = watch::channel(false);
    let (watchers, errors) =
        open_many(server.address, &tls, args.connections).await;
    found.open_errors = errors;
    for (person, conn) in watchers.into_iter().enumerate() {
        if let Some(conn) = conn {
            found.opened += 1;
            shared.open.fetch_add(1, Ordering::SeqCst);
            let logs = plan.watch[person].clone();
            tokio::spawn(watcher(
                shared.clone(),
                logs,
                conn,
                stopped.clone(),
            ));
        }
    }
    ensure!(found.opened > 0, "no watch connection opened");
    let (pool, errors) =
        open_many(server.address, &tls, args.appenders).await;
    for (error, count) in errors {
        *found
            .open_errors
            .entry(format!("append pool: {error}"))
            .or_default() += count;
    }
    let queue: Jobs = Arc::new(JobQueue::default());
    let mut appenders = 0;
    for conn in pool.into_iter().flatten() {
        appenders += 1;
        shared.open.fetch_add(1, Ordering::SeqCst);
        tokio::spawn(appender(
            shared.clone(),
            queue.clone(),
            conn,
            stopped.clone(),
        ));
    }
    ensure!(appenders > 0, "no append connection opened");
    found.setup_seconds = Some(began.elapsed().as_secs_f64());
    let probes = [
        tokio::spawn(lag_probe(shared.clone())),
        tokio::spawn(sleep_probe(shared.clone(), run1::now_ms())),
    ];
    let mut context = Context {
        shared: shared.clone(),
        jobs: queue.clone(),
        plan: plan.clone(),
        seconds: args.seconds,
        profile: server.profile.clone(),
        log: server.log.clone(),
        pid: server.pid,
        next: 0,
    };
    let result = steps(args, &mut context, found).await;
    let _ = stop.send(true);
    queue.close();
    for probe in probes {
        probe.abort();
    }
    found.sleeps = lock(&shared.sleeps).clone();
    result
}

/// The steps in order until the stop rule, then the step with long
/// requests at the rate of the last good step.
async fn steps(
    args: &Args,
    context: &mut Context,
    found: &mut Run2,
) -> Result<()> {
    let most = context.plan.max_rate();
    for (index, &rate) in args.steps.iter().enumerate() {
        if rate > most {
            found.stopped = Some(format!(
                "the step of {rate} a second needs more logs: {most} a \
                 second at most with {} logs",
                context.plan.logs
            ));
            break;
        }
        let row = step(context, index, rate, None).await?;
        if STOP.load(Ordering::SeqCst) {
            // the cut step stays in the report with its numbers
            found.rows.push(row);
            bail!("the run was stopped by a signal");
        }
        let why = if row.slept {
            Some("the machine slept".to_owned())
        } else if row.driver_limit() {
            Some("driver limit".to_owned())
        } else if row.pool_limit() {
            Some("pool limit: the appends fell behind the plan".to_owned())
        } else {
            row.over()
        };
        println!("Run 2: {rate}/s: {}", why.as_deref().unwrap_or("ok"));
        found.rows.push(row);
        if let Some(why) = why {
            found.stopped =
                Some(format!("after the step of {rate} a second: {why}"));
            break;
        }
    }
    let good = found
        .rows
        .iter()
        .rev()
        .find(|row| {
            !row.slept
                && !row.driver_limit()
                && !row.pool_limit()
                && row.over().is_none()
        })
        .map(|row| row.rate);
    let first =
        args.steps.iter().copied().filter(|rate| *rate <= most).min();
    if let Some(rate) = good.or(first) {
        println!("Run 2: a fill of one log for {} s", context.seconds);
        let filled =
            fill(&context.shared, context.plan.logs, context.seconds)
                .await;
        ensure!(
            !STOP.load(Ordering::SeqCst),
            "the run was stopped by a signal"
        );
        let row =
            step(context, args.steps.len(), rate, Some(filled)).await?;
        found.rows.push(row);
        ensure!(
            !STOP.load(Ordering::SeqCst),
            "the run was stopped by a signal"
        );
        println!("Run 2: long requests at {rate}/s: done");
    }
    Ok(())
}

/// What the driver needs of the running server.
struct ServerInfo {
    address: SocketAddr,
    pin: Token,
    rights: Vec<Token>,
    profile: PathBuf,
    log: PathBuf,
    pid: u32,
}

fn drive(args: &Args, dir: &Path, found: &mut Run2) -> Result<()> {
    let any: SocketAddr = "127.0.0.1:0".parse()?;
    let plan = Plan::new(args.connections);
    // one registration gives each token of the plan
    let budget = (plan.logs + 1).div_ceil(BATCH as usize) as u32 * BATCH;
    let flags: Vec<String> = [
        "--max-connections".to_owned(),
        MAX_CONNECTIONS.to_string(),
        "--token-batch".to_owned(),
        BATCH.to_string(),
        "--chat-budget".to_owned(),
        budget.max(1000).to_string(),
    ]
    .to_vec();
    found.server_flags = flags.join(" ");
    let mut tnomd = Tnomd::start(&dir.join("tnomd"), any, any, &flags)?;
    let address = tnomd.listen();
    tnomd.set_public(address);
    let codes = tnomd.vouchers(RIGHTS, address)?;
    let mut rights = Vec::new();
    let mut pin = None;
    for code in &codes {
        let code =
            VoucherCode::decode(code).context("a voucher of tnomd")?;
        pin = Some(code.pin.clone());
        rights.push(code.right.clone());
    }
    let server = ServerInfo {
        address,
        pin: pin.context("no voucher")?,
        rights,
        profile: tnomd.profile(),
        log: dir.join("tnomd").join("tnomd.log"),
        pid: tnomd.pid(),
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(args.threads.max(1))
        .enable_all()
        .build()?;
    let result = runtime.block_on(drive_async(args, &server, found));
    runtime.shutdown_timeout(Duration::from_secs(5));
    tnomd.stop();
    result
}

/// Runs run 2 and writes `D/report.md`. Only a directory that is not
/// empty, or a report that cannot be written, gives an error.
pub fn run(args: &Args) -> Result<Run2> {
    ensure!(args.connections >= 2, "a run needs at least 2 connections");
    ensure!(!args.steps.is_empty(), "a run needs at least one step");
    ensure!(args.steps.iter().all(|rate| *rate > 0), "a step of 0");
    ensure!(args.seconds >= 1, "a step needs at least 1 second");
    ensure!(args.appenders >= 1, "a run needs an append connection");
    let dir = run1::prepare(&args.dir)?;
    let mut found = Run2 {
        connections: args.connections,
        appenders: args.appenders,
        seconds: args.seconds,
        steps: args.steps.clone(),
        ..Run2::default()
    };
    // the driver and tnomd each hold one descriptor for each connection
    let want = (args.connections + args.appenders + 1024) as u64;
    found.want_files = want;
    found.open_files = run1::raise_open_files(want);
    run1::catch_stop();
    let result =
        catch_unwind(AssertUnwindSafe(|| drive(args, &dir, &mut found)));
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => found.error = Some(format!("{error:#}")),
        Err(panic) => {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    panic.downcast_ref::<&str>().map(|s| s.to_string())
                })
                .unwrap_or_default();
            found.error = Some(format!("panic: {text}"));
        }
    }
    let path = dir.join("report.md");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    std::io::Write::write_all(&mut file, report(&found).as_bytes())?;
    let verdict = if found.valid() { "done" } else { "invalid" };
    println!("Run 2: {verdict}; report: {}", path.display());
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use im_wire::{Code, Reply};

    fn refused(code: Code) -> Outcome {
        Outcome::Error(code)
    }

    #[test]
    fn refusals_are_counted_by_code() {
        let mut tally = Tally::default();
        let ok = Outcome::Ok(Reply::Appended { seq: 1 });
        assert!(tally.answer("append", &ok));
        assert!(!tally.answer("append", &refused(Code::Quota)));
        assert!(!tally.answer("append", &refused(Code::Quota)));
        assert!(!tally.answer("append", &refused(Code::Unauthorized)));
        tally.lost("append", "no reply");
        assert!(!tally.answer("fetch", &refused(Code::Conflict)));
        tally.lost("watch", "closed");
        let key = |o: &str, c: &str| (o.to_owned(), c.to_owned());
        assert_eq!(tally.refusals.get(&key("append", "quota")), Some(&2));
        assert_eq!(
            tally.refusals.get(&key("append", "unauthorized")),
            Some(&1)
        );
        assert_eq!(
            tally.refusals.get(&key("append", "no reply")),
            Some(&1)
        );
        assert_eq!(
            tally.refusals.get(&key("fetch", "conflict")),
            Some(&1)
        );
        assert_eq!(tally.refusals.get(&key("watch", "closed")), Some(&1));
        assert_eq!(tally.refusals.len(), 5);
        // each append is counted: 1 taken, 3 refused, 1 with no answer
        assert_eq!((tally.appends, tally.appended), (5, 1));
        assert_eq!(tally.refused_appends(), 4);
        assert!((tally.refused_share() - 0.8).abs() < 1e-9);
        // the report names each code
        let run = Run2 {
            rows: vec![Row { rate: 50, tally, ..Row::default() }],
            ..Run2::default()
        };
        let text = report(&run);
        for code in ["quota", "unauthorized", "no reply", "conflict"] {
            assert!(text.contains(code), "{code}: {text}");
        }
    }

    fn row(append_ms: &[u64], appends: u64, refused: u64) -> Row {
        let mut tally = Tally {
            appends,
            appended: appends - refused,
            timed: append_ms.iter().map(|ms| (0, ms * 1000)).collect(),
            ..Tally::default()
        };
        if refused > 0 {
            tally
                .refusals
                .insert(("append".into(), "quota".into()), refused);
        }
        Row { rate: 100, seconds: 60, tally, ..Row::default() }
    }

    #[test]
    fn the_stop_rule_stops_at_p99_or_refusals() {
        // 100 appends, the slowest one 2 s: p99 is the 99th, 50 ms
        let mut times = vec![50; 99];
        times.push(2000);
        assert_eq!(row(&times, 100, 0).over(), None);
        // two slow ones: p99 is 2 s
        times[0] = 2000;
        let over = row(&times, 100, 0).over().expect("p99 over 1 s");
        assert!(over.contains("p99"), "{over}");
        // exactly 1 s is not over
        assert_eq!(row(&[1000; 10], 10, 0).over(), None);
        // 1 of 100 refused is not over, 2 of 100 is
        assert_eq!(row(&[5; 100], 100, 1).over(), None);
        let over = row(&[5; 100], 100, 2).over().expect("refusals");
        assert!(over.contains("refus"), "{over}");
        // an append with no answer is a refusal too
        let mut lost = row(&[5; 98], 100, 0);
        lost.tally.lost("append", "no reply");
        lost.tally.lost("append", "no reply");
        assert!(lost.over().is_some());
        // a step with no appends is over: it measured nothing
        assert!(row(&[], 0, 0).over().is_some());
    }

    #[test]
    fn a_driver_limit_step_is_marked() {
        let calm = Row { busiest: 0.5, lag_us: 20_000, ..row(&[5], 1, 0) };
        assert!(!calm.driver_limit());
        let busy = Row { busiest: 0.85, ..calm.clone() };
        assert!(busy.driver_limit());
        let lagging = Row { lag_us: 150_000, ..calm.clone() };
        assert!(lagging.driver_limit());
        let run = Run2 {
            rows: vec![calm, Row { rate: 200, ..busy }],
            ..Run2::default()
        };
        let text = report(&run);
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| {
                line.starts_with("| 100 ") || line.starts_with("| 200 ")
            })
            .collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(!lines[0].contains("driver limit"), "{text}");
        assert!(lines[1].contains("driver limit"), "{text}");
    }

    #[test]
    fn a_step_whose_pool_falls_behind_is_a_pool_limit() {
        // 100 a second for 60 s: 6000 planned, each sent in the window
        let mut good = row(&[5; 100], 6000, 0);
        good.tally.sent = 6000;
        assert!(!good.pool_limit());
        assert!(good.mark().starts_with("ok"), "{}", good.mark());
        // 1 % late is not over, 61 of 6000 is
        let late = |count| {
            let mut row = good.clone();
            row.tally.late = count;
            row
        };
        assert!(!late(60).pool_limit());
        assert!(late(61).pool_limit());
        // fewer than 99 % of the planned appends left in the window
        let mut short = good.clone();
        short.tally.sent = 5939;
        assert!(short.pool_limit());
        short.tally.sent = 5940;
        assert!(!short.pool_limit());
        // jobs dropped after the drain are short too
        let mut dropped = good.clone();
        dropped.tally.sent = 5000;
        dropped.dropped = 1000;
        assert!(dropped.pool_limit());
        assert!(
            dropped.mark().contains("pool limit"),
            "{}",
            dropped.mark()
        );
        let run = Run2 { rows: vec![dropped], ..Run2::default() };
        let text = report(&run);
        assert!(text.contains("sent in window (/s)"), "{text}");
        assert!(text.contains("| 100 | 6000 | 83.3 |"), "{text}");
    }

    #[test]
    fn a_step_with_no_process_samples_shows_n_a() {
        let run = Run2 { rows: vec![row(&[5], 1, 0)], ..Run2::default() };
        let text = report(&run);
        let line = text
            .lines()
            .find(|line| line.starts_with("| 100/s |"))
            .expect("a row of processes");
        // CPU mean, CPU peak, RSS of tnomd; CPU, RSS of the driver
        assert!(
            line.starts_with("| 100/s | n/a | n/a | n/a | n/a | n/a |")
        );
        assert!(!text.contains("sampler errors"), "{text}");
    }

    #[test]
    fn a_partial_open_is_warned_and_not_valid() {
        let full = Run2 {
            connections: 10,
            opened: 10,
            open_files: 2000,
            want_files: 2000,
            ..Run2::default()
        };
        assert_eq!(full.partial(), None);
        assert!(full.valid());
        let mut part = Run2 { opened: 7, ..full };
        part.open_errors.insert("connect: no answer".into(), 3);
        let why = part.partial().expect("a partial run");
        assert!(why.contains("7 of 10"), "{why}");
        assert!(why.contains("connect: no answer"), "{why}");
        assert!(!part.valid());
        let text = report(&part);
        let warning = text.lines().nth(2).unwrap_or_default();
        assert!(warning.starts_with("- partial run: 7 of 10"), "{text}");
        let files =
            Run2 { open_files: 1000, ..Run2 { opened: 10, ..part } };
        let why = files.partial().expect("too few open files");
        assert!(why.contains("1000"), "{why}");
    }

    fn job(step: usize) -> Job {
        Job { step, log: 0, size: 1, planned: Instant::now() }
    }

    #[tokio::test]
    async fn a_drop_with_an_idle_appender_ends() {
        let queue: Jobs = Arc::new(JobQueue::default());
        // an idle appender waits for a job on an empty queue
        let idle = {
            let queue = queue.clone();
            tokio::spawn(async move { queue.take().await.map(|j| j.step) })
        };
        tokio::task::yield_now().await;
        let limit = Duration::from_secs(5);
        let finished = AtomicU64::new(0);
        let count = tokio::time::timeout(limit, async {
            drop_queued(&queue, || {
                finished.fetch_add(1, Ordering::SeqCst);
            })
        })
        .await
        .expect("the drop ends with an idle appender");
        assert_eq!((count, finished.load(Ordering::SeqCst)), (0, 0));
        // the queued jobs of a step are dropped and counted
        queue.push(job(1));
        queue.push(job(1));
        let idle_step = tokio::time::timeout(limit, idle).await.unwrap();
        assert_eq!(idle_step.unwrap(), Some(1));
        queue.push(job(1));
        queue.push(job(1));
        let count = drop_queued(&queue, || {
            finished.fetch_add(1, Ordering::SeqCst);
        });
        // one left from before and two more
        assert_eq!(count, 3);
        assert_eq!(finished.load(Ordering::SeqCst), count);
        // the next step's job goes to a waiting appender; close ends it
        let waiting = {
            let queue = queue.clone();
            tokio::spawn(async move { queue.take().await.map(|j| j.step) })
        };
        queue.push(job(2));
        let next = tokio::time::timeout(limit, waiting).await.unwrap();
        assert_eq!(next.unwrap(), Some(2));
        queue.close();
        let after = tokio::time::timeout(limit, queue.take()).await;
        assert!(after.unwrap().is_none());
    }

    #[test]
    fn the_plan_has_own_and_group_logs() {
        let plan = Plan::new(1000);
        assert_eq!(plan.groups, [(10, 100), (100, 10), (1000, 1)]);
        assert_eq!(plan.logs, 1000 + 100 + 10 + 1);
        // the next person, a group of 10, of 100, and of 1000
        assert_eq!(plan.watch[0], [1, 1000, 1100, 1110]);
        assert_eq!(plan.watch[999], [0, 1099, 1109, 1110]);
        assert!(plan.max_rate() >= 2000);
        let small = Plan::new(10);
        assert_eq!(
            (small.logs, small.groups.clone()),
            (11, vec![(10, 1)])
        );
        assert_eq!(small.watch[9], [0, 10]);
        // a person in no full group watches only the next person
        assert_eq!(Plan::new(15).watch[12], [13]);
    }

    #[test]
    fn the_counters_line_gives_the_active_connections() {
        let log =
            "x WARN tnomd: counters accepted=5 rejected=0 active=3\n\
                   y WARN tnomd: accepted=9 active=12 counters\n\
                   z WARN tnomd: other\n";
        assert_eq!(parse_active(log), Some(12));
        assert_eq!(parse_active("nothing\n"), None);
    }

    #[test]
    fn a_page_of_large_records_has_more_after_it() {
        let record = |size: usize| im_wire::Record {
            seq: 1,
            stored_at: 0,
            payload: Some(Blob::new(vec![0; size]).unwrap()),
            digest: im_wire::Fixed([0; 32]),
        };
        assert!(!more_pages(&[]));
        assert!(!more_pages(&vec![record(1024); 31]));
        assert!(more_pages(&vec![record(10); 32]));
        // two records of a quarter frame each fill the frame of a page
        let quarter = MAX_FRAME / 4;
        assert!(more_pages(&[record(quarter), record(quarter)]));
    }

    #[test]
    #[ignore = "starts tnomd and 10 connections for a minute; release"]
    fn a_short_run2() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run");
        let args = Args {
            connections: 10,
            steps: vec![20],
            seconds: 10,
            dir: path.clone(),
            appenders: 4,
            threads: 2,
        };
        let found = run(&args).unwrap();
        let text =
            std::fs::read_to_string(path.join("report.md")).unwrap();
        println!("{text}");
        assert!(found.valid(), "{text}");
        assert_eq!(found.opened, 10, "{text}");
        // the step and the step with long requests
        assert_eq!(found.rows.len(), 2, "{text}");
        let first = &found.rows[0];
        assert_eq!(first.tally.appends, 200, "{text}");
        assert!(first.over().is_none(), "{text}");
        assert!(!first.pool_limit(), "{text}");
        assert_eq!(first.tally.sent, 200, "{text}");
        assert!(!first.tally.wake_us.is_empty(), "{text}");
        let long = found.rows[1].long.as_ref().expect("long requests");
        assert!(!long.fetches.is_empty(), "{text}");
        assert!(text.contains("| 20 | 200 |"), "{text}");
        assert!(path.join("tnomd").join("tnomd.log").is_file());
        // a second run in the same directory is refused
        assert!(run(&args).is_err());
    }
}
