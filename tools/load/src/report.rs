//! The numbers of a run, and the report in markdown.
//!
//! The times of run 1 come from the JSON lines of the clients
//! (`p{N}.jsonl`); the truth of the check comes from the histories.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use crate::sample::{mib_of_kib, one_decimal, Samples};

/// One line of a client file that the numbers use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub person: usize,
    pub text: String,
    /// UNIX ms.
    pub at: u64,
    /// True for a "sent" line, false for a "got" line.
    pub sent: bool,
}

/// The "sent" and "got" lines of one client file. A line that a kill cut
/// and a "skip" line are not in the result.
pub fn parse_lines(person: usize, content: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for line in content.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
        else {
            continue;
        };
        let Some(at) = value["at"].as_u64() else { continue };
        let (text, sent) = if let Some(text) = value["sent"].as_str() {
            (text, true)
        } else if let Some(text) = value["got"].as_str() {
            (text, false)
        } else {
            continue;
        };
        lines.push(Line { person, text: text.to_owned(), at, sent });
    }
    lines
}

/// The lines of each client file `p{N}.jsonl` in `dir`.
pub fn read_lines(dir: &Path, people: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    for person in 0..people {
        let path = dir.join(format!("p{person}.jsonl"));
        if let Ok(content) = std::fs::read_to_string(path) {
            lines.extend(parse_lines(person, &content));
        }
    }
    lines
}

/// The "skip" lines of one client file: texts that failed more than 5
/// times. A line that a kill cut does not count.
pub fn count_skips(content: &str) -> u64 {
    content
        .lines()
        .filter_map(|line| {
            serde_json::from_str::<serde_json::Value>(line).ok()
        })
        .filter(|value| value["skip"].is_string())
        .count() as u64
}

/// The "skip" lines of each client file `p{N}.jsonl` in `dir`.
pub fn read_skips(dir: &Path, people: usize) -> u64 {
    (0..people)
        .filter_map(|person| {
            let path = dir.join(format!("p{person}.jsonl"));
            std::fs::read_to_string(path).ok()
        })
        .map(|content| count_skips(&content))
        .sum()
}

/// One receipt of a text at another member, in UNIX ms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub sender: usize,
    pub receiver: usize,
    pub sent: u64,
    pub got: u64,
}

impl Receipt {
    pub fn latency(&self) -> u64 {
        self.got.saturating_sub(self.sent)
    }
}

/// Each receipt of a text at another member. The send is the first
/// "sent" line of the text; a receipt with no "sent" line (a kill before
/// the line) is not counted.
pub fn receipts(lines: &[Line]) -> Vec<Receipt> {
    let mut sent: HashMap<&str, (usize, u64)> = HashMap::new();
    for line in lines.iter().filter(|line| line.sent) {
        let entry = sent
            .entry(line.text.as_str())
            .or_insert((line.person, line.at));
        entry.1 = entry.1.min(line.at);
    }
    lines
        .iter()
        .filter(|line| !line.sent)
        .filter_map(|line| {
            let &(sender, at) = sent.get(line.text.as_str())?;
            (sender != line.person).then_some(Receipt {
                sender,
                receiver: line.person,
                sent: at,
                got: line.at,
            })
        })
        .collect()
}

/// A time of a crash, in UNIX ms: from the kill or the cut to its end
/// (the restart and the recovery after it). `person` is `None` for a
/// crash of `tnomd`, which touches each person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub from: u64,
    pub to: u64,
    pub person: Option<usize>,
}

/// The latencies of the receipts that no crash touched: a receipt is
/// out when the time from its send to its receipt overlaps a window of
/// `tnomd`, of its sender, or of its receiver.
pub fn outside(receipts: &[Receipt], windows: &[Window]) -> Vec<u64> {
    receipts
        .iter()
        .filter(|receipt| {
            !windows.iter().any(|window| {
                let touches = window.person.is_none_or(|person| {
                    person == receipt.sender || person == receipt.receiver
                });
                touches
                    && receipt.sent <= window.to
                    && window.from <= receipt.got
            })
        })
        .map(Receipt::latency)
        .collect()
}

/// The time in ms from `after` to the first line after it of `person`
/// ("sent" or "got").
pub fn recovery(lines: &[Line], after: u64, person: usize) -> Option<u64> {
    lines
        .iter()
        .filter(|line| line.at > after && line.person == person)
        .map(|line| line.at - after)
        .min()
}

/// The time in ms from a restart of `tnomd` at `after` until each client
/// has a "got" line again: the max over the clients of the first "got"
/// line after it. A client with no "got" line after it is not counted.
pub fn server_recovery(lines: &[Line], after: u64) -> Option<u64> {
    let mut first: HashMap<usize, u64> = HashMap::new();
    for line in lines.iter().filter(|line| !line.sent && line.at > after) {
        let entry = first.entry(line.person).or_insert(line.at);
        *entry = (*entry).min(line.at);
    }
    first.values().map(|at| at - after).max()
}

/// Median, p99, and max of a set of values (nearest rank).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spread {
    pub count: usize,
    pub median: u64,
    pub p99: u64,
    pub max: u64,
}

pub fn spread(values: &[u64]) -> Option<Spread> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = |share: f64| {
        let index = (share * sorted.len() as f64).ceil() as usize;
        sorted[index.clamp(1, sorted.len()) - 1]
    };
    Some(Spread {
        count: sorted.len(),
        median: rank(0.5),
        p99: rank(0.99),
        max: sorted[sorted.len() - 1],
    })
}

/// The refusals in a `tnomd` log at debug level, by code and operation.
/// Only the request lines count: `operation=... error=Some(Code)`.
pub fn refusals(log: &str) -> BTreeMap<(String, String), u64> {
    let mut counts = BTreeMap::new();
    for line in log.lines() {
        let Some(rest) = line.split_once("error=Some(").map(|(_, r)| r)
        else {
            continue;
        };
        let Some((code, _)) = rest.split_once(')') else { continue };
        let operation = line
            .split_once("operation=")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .map_or("?", |word| word.trim_matches('"'));
        *counts
            .entry((code.to_owned(), operation.to_owned()))
            .or_default() += 1;
    }
    counts
}

/// One restart of a process, and the time to its first new line.
#[derive(Clone, Debug)]
pub struct Recovery {
    /// "tnomd" or "client p{N}".
    pub what: String,
    /// ms from the start of the sends.
    pub at: u64,
    pub after: Option<u64>,
}

/// One kill of a client.
#[derive(Clone, Debug)]
pub struct Kill {
    pub person: usize,
    /// ms from the start of the sends.
    pub at: u64,
    /// The timetable put the kill 0 to 50 ms after a send of the person.
    pub at_send: bool,
    /// The client wrote a "sent" line in the `SENT_BEFORE_MS` before the
    /// kill: the send was in the worker when the kill came.
    pub sent_before: bool,
}

/// The time before a kill in which a "sent" line counts as "just sent".
pub const SENT_BEFORE_MS: u64 = 200;

/// What run 1 found. A field that is `None` was not reached: the run
/// ended with `error` before it.
#[derive(Debug, Default)]
pub struct Run1 {
    pub people: usize,
    pub minutes: u64,
    pub seed: u64,
    pub error: Option<String>,
    pub setup_seconds: Option<f64>,
    /// Pauses of setup for the rate of a group log.
    pub setup_waits: u32,
    /// Pauses of setup after a lost connection.
    pub setup_reconnects: u32,
    /// ms from the start of the sends, and what was done.
    pub events: Vec<(u64, String)>,
    /// A client that ended when it should not, or quit late.
    pub client_problems: Vec<String>,
    /// Each sleep of the machine in the run: the timetable fired late,
    /// so the run is invalid.
    pub sleeps: Vec<String>,
    pub check: Option<String>,
    /// The first findings of the check, one for each line.
    pub findings: Vec<String>,
    pub check_passed: bool,
    pub integrity: Option<Vec<String>>,
    pub logs_with_text: Option<Vec<String>>,
    pub latencies: Vec<u64>,
    /// The latencies of the receipts that no crash touched.
    pub calm_latencies: Vec<u64>,
    pub kills: Vec<Kill>,
    /// The own texts in the histories of the senders.
    pub texts: Option<u64>,
    /// The sends of the schedules of all people in the run.
    pub planned: u64,
    /// The "skip" lines of the clients: a skipped text fails the run.
    pub skips: u64,
    pub load_seconds: u64,
    pub samples: Option<Samples>,
    pub refusals: BTreeMap<(String, String), u64>,
    pub recoveries: Vec<Recovery>,
}

impl Run1 {
    pub fn passed(&self) -> bool {
        self.error.is_none()
            && self.sleeps.is_empty()
            && self.check_passed
            && self.client_problems.is_empty()
            && self.integrity.as_ref().is_some_and(Vec::is_empty)
            && self.logs_with_text.as_ref().is_some_and(Vec::is_empty)
            && self.skips == 0
            && self.enough_texts()
    }

    /// At least half of the planned texts were sent: a run with little
    /// or no traffic is not a pass.
    pub fn enough_texts(&self) -> bool {
        self.planned > 0
            && self.texts.is_some_and(|texts| texts * 2 >= self.planned)
    }
}

fn mib(kib: u64) -> String {
    format!("{:.1}", kib as f64 / 1024.0)
}

fn seconds(ms: u64) -> String {
    format!("{:.1}", ms as f64 / 1000.0)
}

/// The report of run 1 in markdown.
pub fn run1(run: &Run1) -> String {
    let mut out = String::new();
    let verdict = if run.passed() { "pass" } else { "fail" };
    let _ = writeln!(out, "# run 1\n");
    for sleep in &run.sleeps {
        let _ = writeln!(out, "- invalid run: {sleep}");
    }
    let _ = writeln!(out, "- verdict: {verdict}");
    let _ = writeln!(
        out,
        "- people: {}, minutes of sends: {}, seed: {}",
        run.people, run.minutes, run.seed
    );
    if let Some(setup) = run.setup_seconds {
        let _ = writeln!(
            out,
            "- setup: {setup:.1} s, {} waits on the log rate, \
             {} reconnects",
            run.setup_waits, run.setup_reconnects
        );
    }
    if let Some(error) = &run.error {
        let _ = writeln!(out, "- error: {error}");
    }
    let _ = writeln!(out, "\n## check\n");
    let reached = |value: Option<String>| {
        value.unwrap_or_else(|| "not reached".to_owned())
    };
    let _ = writeln!(out, "- texts: {}", reached(run.check.clone()));
    for finding in &run.findings {
        let _ = writeln!(out, "  - {finding}");
    }
    let list = |value: &Option<Vec<String>>, good: &str| match value {
        None => "not reached".to_owned(),
        Some(items) if items.is_empty() => good.to_owned(),
        Some(items) => items.join("; "),
    };
    let _ = writeln!(
        out,
        "- integrity of each vault: {}",
        list(&run.integrity, "ok")
    );
    let _ = writeln!(
        out,
        "- logs with a text of the run: {}",
        list(&run.logs_with_text, "none")
    );
    let clients = if run.client_problems.is_empty() {
        "each ended only when the run stopped it, and quit in time"
            .to_owned()
    } else {
        run.client_problems.join("; ")
    };
    let _ = writeln!(out, "- clients: {clients}");
    let skips = match run.skips {
        0 => "none".to_owned(),
        n => format!("{n} (a send failed 6 times)"),
    };
    let _ = writeln!(out, "- skipped texts: {skips}");

    let _ = writeln!(out, "\n## timetable\n");
    let _ = writeln!(out, "| at (s) | event |\n| ---: | --- |");
    for (at, event) in &run.events {
        let _ = writeln!(out, "| {} | {event} |", seconds(*at));
    }

    let _ = writeln!(out, "\n## latency, from a send to each receipt\n");
    let _ = writeln!(
        out,
        "\"outside crash windows\" leaves out each receipt whose time \
         from send to receipt overlaps a crash of `tnomd`, of its sender, \
         or of its receiver (from the kill to the restart and the \
         recovery), or a cut of its sender or receiver.\n\n\
         | receipts | count | median (ms) | p99 (ms) | max (ms) |\n\
         | --- | ---: | ---: | ---: | ---: |"
    );
    for (name, values) in [
        ("all, with crash delays", &run.latencies),
        ("outside crash windows", &run.calm_latencies),
    ] {
        match spread(values) {
            Some(s) => {
                let _ = writeln!(
                    out,
                    "| {name} | {} | {} | {} | {} |",
                    s.count, s.median, s.p99, s.max
                );
            }
            None => {
                let _ = writeln!(out, "| {name} | 0 | | | |");
            }
        }
    }

    let _ = writeln!(out, "\n## throughput\n");
    match run.texts {
        Some(texts) => {
            let rate = texts as f64 / run.load_seconds.max(1) as f64;
            let _ = writeln!(
                out,
                "- texts sent (in the histories of the senders): \
                 {texts}\n- texts planned: {}\n- texts a second: \
                 {rate:.2}",
                run.planned
            );
            if !run.enough_texts() {
                let _ = writeln!(
                    out,
                    "- under half of the planned texts were sent: \
                     the run fails"
                );
            }
        }
        None => {
            let _ = writeln!(out, "not reached");
        }
    }

    let _ = writeln!(out, "\n## processes\n");
    match &run.samples {
        Some(samples) if !samples.usage.is_empty() => {
            let _ = writeln!(
                out,
                "CPU is the CPU time of the process (user and system, \
                 from `proc_pidinfo`) in each second between two \
                 samples (100 is one core). \"n/a\": no sample.\n\n\
                 | process | samples | CPU peak | CPU mean | RSS peak \
                 (MiB) | RSS mean (MiB) |\n\
                 | --- | ---: | ---: | ---: | ---: | ---: |"
            );
            for (name, usage) in &samples.usage {
                let _ = writeln!(
                    out,
                    "| {name} | {} | {} | {} | {} | {} |",
                    usage.count,
                    one_decimal(usage.cpu_peak()),
                    one_decimal(usage.cpu_mean()),
                    mib_of_kib(usage.rss_peak_kib()),
                    mib_of_kib(usage.rss_mean_kib()),
                );
            }
            let _ = writeln!(
                out,
                "\n| server file | peak (MiB) | end (MiB) |\n\
                 | --- | ---: | ---: |\n\
                 | database | {} | {} |\n| WAL | {} | {} |",
                mib(samples.db_peak / 1024),
                mib(samples.db_last / 1024),
                mib(samples.wal_peak / 1024),
                mib(samples.wal_last / 1024),
            );
            let _ = writeln!(
                out,
                "\n- sampler errors: {}",
                samples.errors_text()
            );
        }
        Some(samples) => {
            let _ = writeln!(
                out,
                "no samples; sampler errors: {}",
                samples.errors_text()
            );
        }
        None => {
            let _ = writeln!(out, "no samples");
        }
    }

    let _ = writeln!(out, "\n## refusals in the server log\n");
    if run.refusals.is_empty() {
        let _ = writeln!(out, "none");
    } else {
        let _ = writeln!(
            out,
            "| code | operation | count |\n| --- | --- | ---: |"
        );
        for ((code, operation), count) in &run.refusals {
            let _ = writeln!(out, "| {code} | {operation} | {count} |");
        }
    }

    let _ = writeln!(out, "\n## recovery\n");
    let _ = writeln!(
        out,
        "The time from a restart to the first new line of the restarted \
         client (\"sent\" or \"got\"). For `tnomd`: the max over the \
         clients of the time to the first \"got\" line of each client; a \
         \"sent\" line needs no server.\n"
    );
    if run.recoveries.is_empty() {
        let _ = writeln!(out, "no restarts");
    } else {
        let _ = writeln!(
            out,
            "| restart | at (s) | to the first line (s) |\n\
             | --- | ---: | ---: |"
        );
        for recovery in &run.recoveries {
            let after =
                recovery.after.map_or_else(|| "none".to_owned(), seconds);
            let _ = writeln!(
                out,
                "| {} | {} | {after} |",
                recovery.what,
                seconds(recovery.at)
            );
        }
    }
    let _ = writeln!(out, "\n## client kills\n");
    if run.kills.is_empty() {
        let _ = writeln!(out, "no kills");
    } else {
        let _ = writeln!(
            out,
            "\"at a send\": the timetable put the kill 0 to 50 ms after a \
             send of the person. \"sent line before\": the client wrote a \
             \"sent\" line in the {SENT_BEFORE_MS} ms before the kill.\n\n\
             | client | at (s) | at a send | sent line before |\n\
             | --- | ---: | --- | --- |"
        );
        let yes = |value: bool| if value { "yes" } else { "no" };
        for kill in &run.kills {
            let _ = writeln!(
                out,
                "| p{} | {} | {} | {} |",
                kill.person,
                seconds(kill.at),
                yes(kill.at_send),
                yes(kill.sent_before)
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(person: usize, text: &str, at: u64, sent: bool) -> Line {
        Line { person, text: text.to_owned(), at, sent }
    }

    #[test]
    fn latency_is_from_send_to_each_receipt() {
        let content = "{\"sent\":\"p0-c0-n1\",\"chat\":0,\"at\":1000}\n\
            {\"skip\":\"p0-c0-n2\",\"chat\":0,\"reason\":\"x\",\"at\":1100}\n\
            {\"sent\":\"p0-c0-n3\",\"chat\":0,\"at\":2000}\n\
            {\"got\":\"p1-c0-n1\",\"chat\":0,\"from\":1,\"at\":15";
        let mut lines = parse_lines(0, content);
        assert_eq!(lines.len(), 2);
        lines.extend([
            line(1, "p0-c0-n1", 1250, false),
            line(2, "p0-c0-n1", 1900, false),
            line(1, "p0-c0-n3", 2100, false),
            // no "sent" line: the sender was killed before it
            line(2, "p0-c0-n9", 5000, false),
        ]);
        let mut found: Vec<u64> =
            receipts(&lines).iter().map(Receipt::latency).collect();
        found.sort();
        assert_eq!(found, [100, 250, 900]);
        let s = spread(&found).unwrap();
        assert_eq!((s.count, s.median, s.p99, s.max), (3, 250, 900, 900));
    }

    #[test]
    fn recovery_is_the_first_line_after_a_restart() {
        let lines = [
            line(0, "p0-c0-n1", 100, true),
            line(1, "p0-c0-n1", 300, false),
            line(0, "p0-c0-n2", 500, true),
            line(2, "p0-c0-n2", 700, false),
            line(1, "p0-c0-n2", 800, false),
        ];
        assert_eq!(recovery(&lines, 200, 0), Some(300));
        // a server restart: the slowest client to get a text again
        assert_eq!(server_recovery(&lines, 200), Some(500));
        assert_eq!(server_recovery(&lines, 800), None);
    }

    #[test]
    fn latency_outside_crash_windows_leaves_out_crashed_receipts() {
        let receipt = |sender, receiver, sent, got| Receipt {
            sender,
            receiver,
            sent,
            got,
        };
        let all = [
            receipt(0, 1, 100, 150),
            // the receiver 2 is down from 1000 to 5000
            receipt(0, 2, 900, 5100),
            // the sender 3 is down; the send is in the window
            receipt(3, 1, 2000, 2050),
            // person 4 is not touched by the window of 2 or 3
            receipt(4, 1, 2000, 2060),
            // tnomd is down from 8000 to 9000: each receipt is out
            receipt(4, 1, 8500, 9500),
            receipt(1, 4, 10_000, 10_070),
        ];
        let windows = [
            Window { from: 1000, to: 5000, person: Some(2) },
            Window { from: 1500, to: 3000, person: Some(3) },
            Window { from: 8000, to: 9000, person: None },
        ];
        assert_eq!(outside(&all, &windows), [50, 60, 70]);
        let mut lines = vec![
            line(0, "p0-c0-n1", 100, true),
            line(1, "p0-c0-n1", 150, false),
        ];
        lines.push(line(0, "p0-c0-n1", 120, false));
        assert_eq!(receipts(&lines), [receipt(0, 1, 100, 150)]);
    }

    #[test]
    fn refusals_are_counted_by_code() {
        let log = "2026 DEBUG im_server: request operation=\"append\" \
                   spent_us=5 error=Some(Quota)\n\
                   2026 DEBUG im_server: request operation=\"watch\" \
                   spent_us=5 error=None\n\
                   2026 DEBUG im_server: request operation=append \
                   spent_us=9 error=Some(Quota)\n\
                   2026 DEBUG im_server: request operation=fetch \
                   spent_us=9 error=Some(Conflict)\n";
        let counts = refusals(log);
        let key = |c: &str, o: &str| (c.to_owned(), o.to_owned());
        assert_eq!(counts.get(&key("Quota", "append")), Some(&2));
        assert_eq!(counts.get(&key("Conflict", "fetch")), Some(&1));
        assert_eq!(counts.len(), 2);
    }

    fn good_run() -> Run1 {
        Run1 {
            check_passed: true,
            integrity: Some(Vec::new()),
            logs_with_text: Some(Vec::new()),
            texts: Some(90),
            planned: 100,
            ..Run1::default()
        }
    }

    #[test]
    fn skip_lines_are_counted() {
        let content = "{\"sent\":\"p0-c0-n1\",\"chat\":0,\"at\":1}\n\
            {\"skip\":\"p0-c0-n2\",\"chat\":0,\"reason\":\"x\",\"at\":2}\n\
            {\"skip\":\"p0-c0-n3\",\"chat\":0,\"reason\":\"x\",\"at\":3}\n\
            {\"skip\":\"p0-c0-n4\",\"chat\":0,\"rea";
        // a line that a kill cut does not count
        assert_eq!(count_skips(content), 2);
        assert_eq!(count_skips(""), 0);
    }

    #[test]
    fn a_skipped_text_fails_the_run() {
        let mut run = good_run();
        assert!(run.passed());
        assert!(run1(&run).contains("- skipped texts: none"));
        run.skips = 1;
        assert!(!run.passed());
        let text = run1(&run);
        assert!(text.contains("- verdict: fail"), "{text}");
        assert!(text.contains("- skipped texts: 1"), "{text}");
    }

    #[test]
    fn under_half_the_planned_texts_fails_the_run() {
        let mut run = good_run();
        run.texts = Some(50);
        assert!(run.passed());
        assert!(run1(&run).contains("- texts planned: 100"));
        run.texts = Some(49);
        assert!(!run.passed());
        let text = run1(&run);
        assert!(text.contains("- verdict: fail"), "{text}");
        assert!(text.contains("under half of the planned"), "{text}");
        // no traffic is not a pass
        run.texts = Some(0);
        run.planned = 0;
        assert!(!run.passed());
        run.texts = None;
        assert!(!run.passed());
    }

    #[test]
    fn a_run_with_an_error_fails() {
        let mut run = good_run();
        assert!(run.passed());
        assert!(run1(&run).contains("- verdict: pass"));
        run.sleeps.push("the machine slept for 10 s at 5.0 s".into());
        let text = run1(&run);
        assert!(text.starts_with("# run 1\n\n- invalid run: the machine"));
        assert!(text.contains("- verdict: fail"), "{text}");
        run.sleeps.clear();
        run.error = Some("setup failed".into());
        let text = run1(&run);
        assert!(text.contains("- verdict: fail"), "{text}");
        assert!(text.contains("setup failed"));
    }
}
