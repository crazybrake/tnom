//! The numbers of a run, and the report in markdown.
//!
//! The times of run 1 come from the JSON lines of the clients
//! (`p{N}.jsonl`); the truth of the check comes from the histories.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

use crate::sample::Samples;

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

/// The time in ms from the send of a text to each receipt of it at
/// another member. The send is the first "sent" line of the text; a
/// receipt with no "sent" line (a kill before the line) is not counted.
pub fn latencies(lines: &[Line]) -> Vec<u64> {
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
            let (sender, at) = sent.get(line.text.as_str())?;
            (*sender != line.person).then(|| line.at.saturating_sub(*at))
        })
        .collect()
}

/// The time in ms from `after` to the first line after it: of `person`
/// ("sent" or "got"), or with no person, the first "got" line of any
/// client.
pub fn recovery(
    lines: &[Line],
    after: u64,
    person: Option<usize>,
) -> Option<u64> {
    lines
        .iter()
        .filter(|line| line.at > after)
        .filter(|line| match person {
            Some(person) => line.person == person,
            None => !line.sent,
        })
        .map(|line| line.at - after)
        .min()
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

/// What run 1 found. A field that is `None` was not reached: the run
/// ended with `error` before it.
#[derive(Debug, Default)]
pub struct Run1 {
    pub people: usize,
    pub minutes: u64,
    pub seed: u64,
    pub error: Option<String>,
    pub setup_seconds: Option<f64>,
    /// ms from the start of the sends, and what was done.
    pub events: Vec<(u64, String)>,
    /// A client that ended when it should not, or quit late.
    pub client_problems: Vec<String>,
    pub check: Option<String>,
    /// The first findings of the check, one for each line.
    pub findings: Vec<String>,
    pub check_passed: bool,
    pub integrity: Option<Vec<String>>,
    pub logs_with_text: Option<Vec<String>>,
    pub latencies: Vec<u64>,
    /// The own texts in the histories of the senders.
    pub texts: Option<u64>,
    pub load_seconds: u64,
    pub samples: Option<Samples>,
    pub refusals: BTreeMap<(String, String), u64>,
    pub recoveries: Vec<Recovery>,
}

impl Run1 {
    pub fn passed(&self) -> bool {
        self.error.is_none()
            && self.check_passed
            && self.client_problems.is_empty()
            && self.integrity.as_ref().is_some_and(Vec::is_empty)
            && self.logs_with_text.as_ref().is_some_and(Vec::is_empty)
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
    let _ = writeln!(out, "- verdict: {verdict}");
    let _ = writeln!(
        out,
        "- people: {}, minutes of sends: {}, seed: {}",
        run.people, run.minutes, run.seed
    );
    if let Some(setup) = run.setup_seconds {
        let _ = writeln!(out, "- setup: {setup:.1} s");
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

    let _ = writeln!(out, "\n## timetable\n");
    let _ = writeln!(out, "| at (s) | event |\n| ---: | --- |");
    for (at, event) in &run.events {
        let _ = writeln!(out, "| {} | {event} |", seconds(*at));
    }

    let _ = writeln!(out, "\n## latency, from a send to each receipt\n");
    match spread(&run.latencies) {
        Some(s) => {
            let _ = writeln!(
                out,
                "| receipts | median (ms) | p99 (ms) | max (ms) |\n\
                 | ---: | ---: | ---: | ---: |\n\
                 | {} | {} | {} | {} |",
                s.count, s.median, s.p99, s.max
            );
        }
        None => {
            let _ = writeln!(out, "no receipts");
        }
    }

    let _ = writeln!(out, "\n## throughput\n");
    match run.texts {
        Some(texts) => {
            let rate = texts as f64 / run.load_seconds.max(1) as f64;
            let _ = writeln!(
                out,
                "- texts sent (in the histories of the senders): \
                 {texts}\n- texts a second: {rate:.2}"
            );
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
                "CPU is the `%cpu` of `ps` (100 is one core), sampled \
                 each second.\n\n\
                 | process | samples | CPU peak | CPU mean | RSS peak \
                 (MiB) | RSS mean (MiB) |\n\
                 | --- | ---: | ---: | ---: | ---: | ---: |"
            );
            for (name, usage) in &samples.usage {
                let _ = writeln!(
                    out,
                    "| {name} | {} | {:.1} | {:.1} | {} | {} |",
                    usage.count,
                    usage.cpu_peak,
                    usage.cpu_mean(),
                    mib(usage.rss_peak_kib),
                    mib(usage.rss_mean_kib()),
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
        }
        _ => {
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
         client (\"sent\" or \"got\"), or for `tnomd`, to the first \
         \"got\" line of any client: a \"sent\" line needs no server.\n"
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
        let mut found = latencies(&lines);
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
        ];
        assert_eq!(recovery(&lines, 200, Some(0)), Some(300));
        // a server restart counts only a receipt
        assert_eq!(recovery(&lines, 400, None), Some(300));
        assert_eq!(recovery(&lines, 700, None), None);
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

    #[test]
    fn a_run_with_an_error_fails() {
        let mut run = Run1 {
            check_passed: true,
            integrity: Some(Vec::new()),
            logs_with_text: Some(Vec::new()),
            ..Run1::default()
        };
        assert!(run.passed());
        assert!(run1(&run).contains("- verdict: pass"));
        run.error = Some("setup failed".into());
        let text = run1(&run);
        assert!(text.contains("- verdict: fail"), "{text}");
        assert!(text.contains("setup failed"));
    }
}
