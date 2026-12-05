//! Statistics of the gateway: daily counters and totals, in
//! `stats.json` in the data folder. The file has no per-person data.

use serde::{Deserialize, Serialize};
use std::{
    fmt::Write as _,
    fs::OpenOptions,
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub const STATS_FILE: &str = "stats.json";

/// Days of daily rows in the file.
pub const STATS_DAYS: u64 = 30;

const MIB: u64 = 1024 * 1024;

/// The counters of one day. `date` is `YYYY-MM-DD`. A file of before
/// the date form has `day`, a day count from 1970-01-01; it reads as
/// a date.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayRow {
    #[serde(alias = "day", deserialize_with = "date_or_day")]
    pub date: String,
    pub registrations: u64,
    pub issued_chat: u64,
    pub issued_invite: u64,
    pub spent_chat: u64,
    pub spent_invite: u64,
    pub exchanged: u64,
    pub refunds: u64,
    pub quota_refusals: u64,
    /// Logs made on the day (chat and transfer logs).
    #[serde(default)]
    pub new_logs: u64,
    /// Records appended on the day.
    #[serde(default)]
    pub appends: u64,
}

// A date string, or the day count of an old file.
fn date_or_day<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Form {
        Date(String),
        Day(u64),
    }
    Ok(match Form::deserialize(deserializer)? {
        Form::Date(date) => date,
        Form::Day(day) => date(day),
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    /// Seconds since 1970-01-01 when the server wrote the file.
    pub written_at: u64,
    pub live_logs: u64,
    pub stored_bytes: u64,
    pub total_limit: u64,
    /// Logs of kind chat: chats, own device logs, saved messages.
    #[serde(default)]
    pub chat_logs: u64,
    #[serde(default)]
    pub transfer_logs: u64,
    /// Records in all logs.
    #[serde(default)]
    pub stored_records: u64,
    /// Logs that a client read or wrote in the last 7 and 30 days.
    #[serde(default)]
    pub active_logs_7d: u64,
    #[serde(default)]
    pub active_logs_30d: u64,
    pub daily: Vec<DayRow>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Missing,
    Damaged,
}

/// Writes the file with mode 0600: a temporary file, then a rename, so
/// a reader never sees half a file.
pub fn write(dir: &Path, stats: &Stats) -> io::Result<()> {
    let temp = dir.join(format!("{STATS_FILE}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(&serde_json::to_vec(stats).map_err(io::Error::other)?)?;
    file.sync_all()?;
    std::fs::rename(&temp, dir.join(STATS_FILE))
}

pub fn read(dir: &Path) -> Result<Stats, ReadError> {
    let bytes = match std::fs::read(dir.join(STATS_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ReadError::Missing);
        }
        Err(_) => return Err(ReadError::Damaged),
    };
    serde_json::from_slice(&bytes).map_err(|_| ReadError::Damaged)
}

/// The civil date of a day count (proleptic Gregorian calendar).
pub fn date(day: u64) -> String {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The table that `tnomd --stats` prints.
pub fn render(stats: &Stats) -> String {
    let heads = [
        "registrations",
        "issued chat",
        "issued invite",
        "spent chat",
        "spent invite",
        "exchanged",
        "refunds",
        "refusals",
        "new logs",
        "appends",
    ];
    let mut out = format!("{:<10}", "date");
    for head in heads {
        let _ = write!(out, "  {head:>width$}", width = head.len());
    }
    out.push('\n');
    for row in &stats.daily {
        let cells = [
            row.registrations,
            row.issued_chat,
            row.issued_invite,
            row.spent_chat,
            row.spent_invite,
            row.exchanged,
            row.refunds,
            row.quota_refusals,
            row.new_logs,
            row.appends,
        ];
        let _ = write!(out, "{:<10}", row.date);
        for (head, cell) in heads.iter().zip(cells) {
            let _ = write!(out, "  {cell:>width$}", width = head.len());
        }
        out.push('\n');
    }
    let used = stats.stored_bytes as f64 / MIB as f64;
    let percent = if stats.total_limit == 0 {
        0.0
    } else {
        stats.stored_bytes as f64 * 100.0 / stats.total_limit as f64
    };
    let _ = write!(
        out,
        "\nlive logs: {}\n\
         chat logs (chats, own device logs, saved messages): {}\n\
         transfer logs: {}\n\
         records (messages, receipts, group events): {}\n\
         logs used (read or written): {} in 7 days, {} in 30 days\n\
         storage: {used:.1} MiB of {} MiB ({percent:.1} %)\n\
         written: {} {:02}:{:02} UTC\n",
        stats.live_logs,
        stats.chat_logs,
        stats.transfer_logs,
        stats.stored_records,
        stats.active_logs_7d,
        stats.active_logs_30d,
        stats.total_limit / MIB,
        date(stats.written_at / 86_400),
        stats.written_at % 86_400 / 3600,
        stats.written_at % 3600 / 60,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_become_dates() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(20_000), "2024-10-04");
        assert_eq!(date(19_783), "2024-03-01");
        assert_eq!(date(19_782), "2024-02-29");
    }

    #[test]
    fn an_old_stats_file_reads() {
        let old = r#"{"written_at":1,"live_logs":2,"stored_bytes":3,
            "total_limit":4,"daily":[{"day":20789,"registrations":1,
            "issued_chat":0,"issued_invite":0,"spent_chat":0,
            "spent_invite":0,"exchanged":0,"refunds":0,
            "quota_refusals":0}]}"#;
        let stats: Stats = serde_json::from_str(old).unwrap();
        assert_eq!(stats.daily[0].date, "2026-12-02");
        assert_eq!((stats.daily[0].new_logs, stats.chat_logs), (0, 0));
    }

    #[test]
    fn the_print_has_labels() {
        let stats = Stats {
            chat_logs: 5,
            transfer_logs: 1,
            stored_records: 9,
            daily: vec![DayRow {
                date: "2026-12-02".into(),
                new_logs: 2,
                appends: 7,
                ..Default::default()
            }],
            ..Default::default()
        };
        let text = render(&stats);
        assert!(text.contains("2026-12-02"), "{text}");
        assert!(
            text.contains("records (messages, receipts, group events): 9"),
            "{text}"
        );
        assert!(
            text.contains(
                "chat logs (chats, own device logs, saved messages): 5"
            ),
            "{text}"
        );
        assert!(text.contains("logs used (read or written): "), "{text}");
        assert!(text.contains("new logs"), "{text}");
        assert!(text.contains("appends"), "{text}");
    }

    #[test]
    fn a_file_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), Err(ReadError::Missing));
        let stats = Stats { live_logs: 3, ..Default::default() };
        write(dir.path(), &stats).unwrap();
        assert_eq!(read(dir.path()), Ok(stats));
        std::fs::write(dir.path().join(STATS_FILE), "{").unwrap();
        assert_eq!(read(dir.path()), Err(ReadError::Damaged));
    }
}
