pub mod access;
pub mod net;
pub mod objects;
pub mod stats;
pub mod voucher;

pub use access::sign_key_list;
use access::{AccessSettings, Identity, RightKind};
use anyhow::{anyhow, Result};
use im_core::vault::{random_bytes, record_get, record_put, Vault};
use im_wire::{
    Blob, Code, Fixed, Hash, JoinEntry, LogId, Operation, Outcome, Record,
    Reply, Request, RequestHead, Response, Token, TokenKind, WatchLog,
    MAX_ANSWER, MAX_FETCH, MAX_FRAME, MAX_JOIN_REQUEST, MAX_WATCH_LOGS,
    MAX_WATCH_WAIT, MIN_VERSION, PROTOCOL_VERSION,
};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

/// The names of the features of this server, sorted.
pub const FEATURES: &[&str] = &[
    "answers",
    "balance",
    "invite_state",
    "make_right",
    "transfer-v1",
    "watch-v1",
];

const RETENTION: u64 = 14 * 24 * 60 * 60;
const MAX_LOGS: i64 = 100_000;
const LOG_BYTES: u64 = 64 * 1024 * 1024;
const MAX_JOIN_REQUESTS: i64 = 64;
const RATE_WINDOW: u64 = 60;
const RATE_APPENDS: i64 = 300;
const RATE_BYTES: i64 = 16 * 1024 * 1024;
const MAX_JOIN_BOXES: i64 = 16;
const IDLE_LOG: u64 = 4 * RETENTION;
/// How often a read moves the mark of a used log.
const TOUCH_EVERY: u64 = 86_400;
// Room for the JSON around the entries of one reply.
const REPLY_OVERHEAD: usize = 1024;
// The JSON fields of one record, with its digest.
const ENTRY_OVERHEAD: usize = 160;
const ENROLLMENT: &str = "server.enrollment.hash";

pub struct QueueService {
    vault: Vault,
    clock: fn() -> u64,
    log_limit: u64,
    store: objects::StoreSettings,
    access: AccessSettings,
    identity: Option<Identity>,
    warned: Warned,
    /// The logs that requests wrote since the last `take_written`: the
    /// connection layer wakes the `watch` requests of these logs.
    written: Vec<LogId>,
}

// What the service has warned about, so that it warns once.
#[derive(Default)]
struct Warned {
    ceiling_day: Option<u64>,
    streak_day: Option<u64>,
    storage: bool,
}

#[derive(Debug)]
struct Rejected(Code);

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("log request rejected")
    }
}

impl std::error::Error for Rejected {}

pub(crate) fn reject<T>(code: Code) -> Result<T> {
    Err(anyhow::Error::new(Rejected(code)))
}

// A budget or the daily ceiling refused the request. The request
// rolls back; `handle` counts the refusal in a transaction of its own.
#[derive(Debug)]
struct Refused;

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("budget exceeded")
    }
}

impl std::error::Error for Refused {}

pub(crate) fn refuse<T>() -> Result<T> {
    Err(anyhow::Error::new(Refused))
}

pub(crate) fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn system_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

struct Limits {
    now: u64,
    log_bytes: u64,
    total_bytes: u64,
}

// The size of a binary field in a frame, as base64 with its entry fields.
fn encoded_size(bytes: usize) -> usize {
    bytes.div_ceil(3) * 4 + ENTRY_OVERHEAD
}

impl QueueService {
    pub fn new(
        mut vault: Vault,
        enrollment: Option<Token>,
    ) -> Result<Self> {
        vault
            .transaction(|conn| {
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS logs (
                        id BLOB PRIMARY KEY NOT NULL,
                        read_hash BLOB NOT NULL,
                        write_hash BLOB NOT NULL,
                        manage_hash BLOB NOT NULL,
                        next_seq INTEGER NOT NULL DEFAULT 1,
                        touched INTEGER NOT NULL DEFAULT 0,
                        paid INTEGER NOT NULL DEFAULT 0,
                        kind INTEGER NOT NULL DEFAULT 0,
                        created INTEGER NOT NULL DEFAULT 0
                    );
                    CREATE TABLE IF NOT EXISTS records (
                        log_id BLOB NOT NULL,
                        seq INTEGER NOT NULL,
                        stored_at INTEGER NOT NULL,
                        payload BLOB NOT NULL,
                        record_hash BLOB,
                        digest BLOB,
                        PRIMARY KEY(log_id, seq)
                    );
                    CREATE TABLE IF NOT EXISTS join_boxes (
                        id BLOB PRIMARY KEY NOT NULL,
                        log_id BLOB NOT NULL,
                        write_hash BLOB NOT NULL,
                        open INTEGER NOT NULL DEFAULT 1,
                        next_number INTEGER NOT NULL DEFAULT 1
                    );
                    CREATE TABLE IF NOT EXISTS join_requests (
                        box_id BLOB NOT NULL,
                        number INTEGER NOT NULL,
                        stored_at INTEGER NOT NULL,
                        payload BLOB NOT NULL,
                        answer_hash BLOB NOT NULL,
                        answer BLOB,
                        answered_at INTEGER,
                        PRIMARY KEY(box_id, number)
                    );",
                )?;
                // A database from before groups has an epoch column that
                // this version does not write. Without this, each new log
                // fails.
                let epoch: i64 = conn.query_row(
                    "SELECT count(*) FROM pragma_table_info('logs')
                     WHERE name = 'epoch'",
                    [],
                    |row| row.get(0),
                )?;
                if epoch > 0 {
                    conn.execute_batch(
                        "ALTER TABLE logs DROP COLUMN epoch;",
                    )?;
                }
                // A database from before deletion has no record token
                // and no digest of a deleted record.
                let deletion: i64 = conn.query_row(
                    "SELECT count(*) FROM pragma_table_info('records')
                     WHERE name = 'digest'",
                    [],
                    |row| row.get(0),
                )?;
                if deletion == 0 {
                    conn.execute_batch(
                        "ALTER TABLE records ADD COLUMN record_hash BLOB;
                         ALTER TABLE records ADD COLUMN digest BLOB;",
                    )?;
                }
                // A log from before tokens was made with the enrollment.
                let paid: i64 = conn.query_row(
                    "SELECT count(*) FROM pragma_table_info('logs')
                     WHERE name = 'paid'",
                    [],
                    |row| row.get(0),
                )?;
                if paid == 0 {
                    conn.execute_batch(
                        "ALTER TABLE logs ADD COLUMN paid INTEGER
                         NOT NULL DEFAULT 0;",
                    )?;
                }
                // A log from before transfer logs is a chat log.
                let kind: i64 = conn.query_row(
                    "SELECT count(*) FROM pragma_table_info('logs')
                     WHERE name = 'kind'",
                    [],
                    |row| row.get(0),
                )?;
                if kind == 0 {
                    conn.execute_batch(
                        "ALTER TABLE logs ADD COLUMN kind INTEGER
                         NOT NULL DEFAULT 0;
                         ALTER TABLE logs ADD COLUMN created INTEGER
                         NOT NULL DEFAULT 0;",
                    )?;
                }
                // Each request looks for expired transfer logs.
                conn.execute_batch(
                    "CREATE INDEX IF NOT EXISTS logs_kind_created
                     ON logs(kind, created);",
                )?;
                access::create_tables(conn)?;
                match enrollment {
                    Some(token) => {
                        record_put(conn, ENROLLMENT, &hash(&token.0))
                    }
                    None => record_get::<[u8; 32]>(conn, ENROLLMENT)?
                        .map(|_| ())
                        .ok_or_else(|| anyhow!("enrollment is required")),
                }
            })
            .map_err(|_| anyhow!("log initialization failed"))?;
        Ok(Self {
            vault,
            clock: system_time,
            log_limit: LOG_BYTES,
            store: objects::StoreSettings::default(),
            access: AccessSettings::default(),
            identity: None,
            warned: Warned::default(),
            written: Vec::new(),
        })
    }

    /// Replaces the clock. Only tests call this.
    pub fn set_clock(&mut self, clock: fn() -> u64) {
        self.clock = clock;
    }

    /// Replaces the size limit of each log. Only tests call this.
    pub fn set_log_limit(&mut self, bytes: u64) {
        self.log_limit = bytes;
    }

    /// Replaces the size limit of all records. Only tests call this.
    pub fn set_total_limit(&mut self, bytes: u64) {
        self.store.total_bytes = bytes;
    }

    /// Replaces the limits of large objects and the total limit.
    /// `tnomd` sets them at start.
    pub fn set_store_settings(
        &mut self,
        settings: objects::StoreSettings,
    ) {
        self.store = settings;
    }

    /// Replaces the settings of access. `tnomd` sets them at start.
    pub fn set_access_settings(&mut self, settings: AccessSettings) {
        self.access = settings;
    }

    /// Gives the TLS identity that signs the list of token keys. `tnomd`
    /// sets it at start. A key that is not the ECDSA P-256 key of the
    /// certificate is an error.
    pub fn set_identity(
        &mut self,
        certificate: Vec<u8>,
        private_key: Zeroizing<Vec<u8>>,
    ) -> Result<()> {
        sign_key_list(&certificate, &private_key, 0, Vec::new())?;
        self.identity = Some(Identity { certificate, private_key });
        Ok(())
    }

    /// Ends the current token keys now and makes old tokens invalid.
    pub fn rotate_token_keys(&mut self) -> Result<()> {
        let now = (self.clock)();
        self.vault.transaction(|conn| access::rotate_keys(conn, now))
    }

    /// Makes one voucher right. The server keeps its hash; only the
    /// caller gets the right.
    pub fn add_voucher(&mut self) -> Result<Token> {
        let right: Token = Fixed(random_bytes()?);
        let digest = hash(&right.0);
        self.vault.transaction(|conn| {
            access::add_right(conn, &digest, RightKind::Voucher, None)
        })?;
        Ok(right)
    }

    /// Makes `count` voucher rights in one transaction.
    pub fn add_vouchers(&mut self, count: u32) -> Result<Vec<Token>> {
        let mut rights = Vec::with_capacity(count as usize);
        for _ in 0..count {
            rights.push(Fixed(random_bytes()?));
        }
        self.vault.transaction(|conn| {
            for right in &rights {
                let digest = hash(&right.0);
                access::add_right(
                    conn,
                    &digest,
                    RightKind::Voucher,
                    None,
                )?;
            }
            Ok(())
        })?;
        Ok(rights)
    }

    /// The daily rows of the last 30 days and the totals of live logs
    /// and storage. It has no per-person data.
    pub fn stats(&mut self) -> Result<stats::Stats> {
        let now = (self.clock)();
        let today = (now / access::DAY) as i64;
        let (total_limit, access_days) = (self.store.total_bytes, today);
        self.vault.transaction(|conn| {
            let mut rows = conn.prepare(
                "SELECT day, registrations, issued_chat, issued_invite,
                        spent_chat, spent_invite, exchanged, refunds,
                        quota_refusals
                 FROM daily WHERE day > ?1 - ?2 AND day <= ?1
                 ORDER BY day",
            )?;
            let daily = rows
                .query_map(
                    params![access_days, stats::STATS_DAYS as i64],
                    |row| {
                        let n = |i| row.get::<_, i64>(i).map(|v| v as u64);
                        Ok(stats::DayRow {
                            day: n(0)?,
                            registrations: n(1)?,
                            issued_chat: n(2)?,
                            issued_invite: n(3)?,
                            spent_chat: n(4)?,
                            spent_invite: n(5)?,
                            exchanged: n(6)?,
                            refunds: n(7)?,
                            quota_refusals: n(8)?,
                        })
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let live_logs: i64 =
                conn.query_row("SELECT count(*) FROM logs", [], |row| {
                    row.get(0)
                })?;
            let stored = stored_total(conn)? as i64;
            Ok(stats::Stats {
                written_at: now,
                live_logs: live_logs as u64,
                stored_bytes: stored as u64,
                total_limit,
                daily,
            })
        })
    }

    /// Writes `stats.json` in `dir` and logs the warnings: the daily
    /// ceiling reached, reached on 3 days in a row, and storage over
    /// 90 % of the total limit. Each warning comes once for a day or
    /// a crossing.
    pub fn publish_stats(&mut self, dir: &Path) -> Result<()> {
        let stats = self.stats()?;
        stats::write(dir, &stats)?;
        let today = stats.written_at / access::DAY;
        let ceiling = u64::from(self.access.daily_registrations);
        let full = |day: u64| {
            stats
                .daily
                .iter()
                .any(|row| row.day == day && row.registrations >= ceiling)
        };
        if full(today) && self.warned.ceiling_day != Some(today) {
            self.warned.ceiling_day = Some(today);
            tracing::warn!(ceiling, "daily registration ceiling reached");
        }
        if today >= 2
            && (0..3).all(|back| full(today - back))
            && self.warned.streak_day != Some(today)
        {
            self.warned.streak_day = Some(today);
            tracing::warn!(
                ceiling,
                "daily registration ceiling reached on 3 days in a row"
            );
        }
        let over = u128::from(stats.stored_bytes) * 10
            > u128::from(stats.total_limit) * 9;
        if over && !self.warned.storage {
            tracing::warn!(
                stored_bytes = stats.stored_bytes,
                total_limit = stats.total_limit,
                "storage is over 90 percent of the total limit"
            );
        }
        self.warned.storage = over;
        Ok(())
    }

    /// Makes one invite right: a registration from it invites only
    /// after the delay. Only tests call this.
    pub fn add_invite(&mut self) -> Result<Token> {
        let right: Token = Fixed(random_bytes()?);
        let digest = hash(&right.0);
        self.vault.transaction(|conn| {
            access::add_right(conn, &digest, RightKind::Invite, None)
        })?;
        Ok(right)
    }

    /// Replaces the enrollment secret, as `tnomd --setup` does on a new
    /// start. Only tests call this.
    pub fn set_enrollment(&mut self, token: &Token) -> Result<()> {
        self.vault.transaction(|conn| {
            record_put(conn, ENROLLMENT, &hash(&token.0))
        })
    }

    /// Handles the body of one frame. It reads the version before the
    /// strict parse of the operation: a version under `MIN_VERSION`
    /// gets `Code::Upgrade`, a version over `PROTOCOL_VERSION` gets
    /// `Code::Invalid`. A body with no readable head is an error.
    pub fn handle_frame(&mut self, body: &[u8]) -> Result<Response> {
        let head: RequestHead = serde_json::from_slice(body)
            .map_err(|_| anyhow!("invalid frame"))?;
        let refuse = |code| Response {
            version: PROTOCOL_VERSION,
            request_id: head.request_id,
            outcome: Outcome::Error(code),
        };
        if head.version < MIN_VERSION {
            return Ok(refuse(Code::Upgrade));
        }
        if head.version > PROTOCOL_VERSION {
            return Ok(refuse(Code::Invalid));
        }
        // an operation of a newer client that this server does not know:
        // a reply, not a closed connection (docs/protocol.md)
        let Ok(request) = serde_json::from_slice::<Request>(body) else {
            return Ok(refuse(Code::Invalid));
        };
        Ok(self.handle(request))
    }

    /// The logs that requests wrote since the last call, each once.
    pub fn take_written(&mut self) -> Vec<LogId> {
        std::mem::take(&mut self.written)
    }

    pub fn handle(&mut self, request: Request) -> Response {
        let Request { version, request_id, operation } = request;
        let kind = operation.kind();
        let started = std::time::Instant::now();
        let limits = Limits {
            now: (self.clock)(),
            log_bytes: self.log_limit,
            total_bytes: self.store.total_bytes,
        };
        let outcome = if version < MIN_VERSION {
            Outcome::Error(Code::Upgrade)
        } else if version > PROTOCOL_VERSION {
            Outcome::Error(Code::Invalid)
        } else {
            let settings = &self.access;
            let identity = self.identity.as_ref();
            let store = &self.store;
            let touch = touched(&operation);
            let result = self.vault.transaction(|conn| {
                let parts = (settings, store, identity);
                let reply = dispatch(conn, operation, &limits, parts)?;
                Ok((reply, written_log(conn, touch)?))
            });
            match result {
                Ok((reply, written)) => {
                    if let Some(log) = written {
                        if !self.written.contains(&log) {
                            self.written.push(log);
                        }
                    }
                    Outcome::Ok(reply)
                }
                Err(error) if error.is::<Refused>() => {
                    let _ = self.vault.transaction(|conn| {
                        access::count(
                            conn,
                            limits.now,
                            access::Counter::QuotaRefusals,
                            1,
                        )
                    });
                    Outcome::Error(Code::Quota)
                }
                Err(error) => {
                    let code = error
                        .downcast_ref::<Rejected>()
                        .map_or(Code::Unavailable, |error| error.0);
                    Outcome::Error(code)
                }
            }
        };
        let code = match &outcome {
            Outcome::Ok(_) => None,
            Outcome::Error(code) => Some(*code),
        };
        tracing::debug!(
            operation = kind,
            spent_us = started.elapsed().as_micros() as u64,
            error = ?code,
            "request"
        );
        Response { version: PROTOCOL_VERSION, request_id, outcome }
    }
}

fn enrolled(conn: &Connection, token: &Token) -> Result<()> {
    let stored: [u8; 32] = record_get(conn, ENROLLMENT)?
        .ok_or_else(|| anyhow!("enrollment is required"))?;
    if hash(&token.0) != stored {
        return reject(Code::Unauthorized);
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Access {
    Read,
    Write,
    Manage,
}

// Checks a token against the stored hash of one log.
fn authorize(
    conn: &Connection,
    log: &LogId,
    token: &Token,
    access: Access,
) -> Result<()> {
    let column = match access {
        Access::Read => "read_hash",
        Access::Write => "write_hash",
        Access::Manage => "manage_hash",
    };
    let stored: Option<Vec<u8>> = conn
        .query_row(
            &format!("SELECT {column} FROM logs WHERE id=?1"),
            [log.0.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    match stored {
        Some(stored) if stored == hash(&token.0) => Ok(()),
        _ => reject(Code::Unauthorized),
    }
}

// Marks a log as used. The mark only keeps a log from the removal of
// idle logs (eight weeks), so a day is fine enough: a read of a log that
// was used today writes nothing, and its transaction needs no fsync.
fn touch(conn: &Connection, log: &LogId, limits: &Limits) -> Result<()> {
    conn.execute(
        "UPDATE logs SET touched=?2 WHERE id=?1 AND touched<=?3",
        params![
            log.0.as_slice(),
            limits.now as i64,
            limits.now.saturating_sub(TOUCH_EVERY) as i64
        ],
    )?;
    Ok(())
}

// Removes logs that nobody used for eight weeks, with their records and
// join boxes. Their messages are already past retention.
fn remove_idle_logs(conn: &Connection, limits: &Limits) -> Result<()> {
    let cutoff = limits.now.saturating_sub(IDLE_LOG) as i64;
    // A transfer log has its own life (`objects::remove_expired`).
    let idle = format!("touched<{cutoff} AND kind=0");
    conn.execute_batch(&format!(
        "DELETE FROM records WHERE log_id IN
            (SELECT id FROM logs WHERE {idle});
         DELETE FROM join_requests WHERE box_id IN
            (SELECT b.id FROM join_boxes b JOIN logs l ON b.log_id=l.id
             WHERE l.{idle});
         DELETE FROM join_boxes WHERE log_id IN
            (SELECT id FROM logs WHERE {idle});
         DELETE FROM logs WHERE {idle};"
    ))?;
    objects::remove_expired(conn, limits.now)
}

// Removes the requests and answers of all join boxes that are past
// retention, open or closed: 14 days after the answer, or after the post
// when there is no answer.
fn sweep_requests(conn: &Connection, limits: &Limits) -> Result<()> {
    let cutoff = limits.now.saturating_sub(RETENTION) as i64;
    conn.execute(
        "DELETE FROM join_requests
         WHERE coalesce(answered_at,stored_at)<?1",
        [cutoff],
    )?;
    Ok(())
}

// The same sweep for the join boxes of one log. It runs before a payload
// sum, so that stale rows never count.
fn purge_log_requests(
    conn: &Connection,
    log: &LogId,
    limits: &Limits,
) -> Result<()> {
    let cutoff = limits.now.saturating_sub(RETENTION) as i64;
    conn.execute(
        "DELETE FROM join_requests
         WHERE coalesce(answered_at,stored_at)<?2 AND box_id IN
            (SELECT id FROM join_boxes WHERE log_id=?1)",
        params![log.0.as_slice(), cutoff],
    )?;
    Ok(())
}

// The request payloads and the answers of the join boxes of a log.
fn request_payload(conn: &Connection, log: &LogId) -> Result<u64> {
    let bytes: i64 = conn.query_row(
        "SELECT coalesce(sum(length(r.payload)+length(coalesce(r.answer,x''))),0)
         FROM join_requests r JOIN join_boxes b ON r.box_id=b.id
         WHERE b.log_id=?1",
        [log.0.as_slice()],
        |row| row.get(0),
    )?;
    Ok(bytes as u64)
}

// The payload of a log: its records, the requests of its join boxes,
// and their answers. The log limit counts all three.
fn log_payload(conn: &Connection, log: &LogId) -> Result<u64> {
    let records: i64 = conn.query_row(
        "SELECT coalesce(sum(length(payload)),0) FROM records
         WHERE log_id=?1",
        [log.0.as_slice()],
        |row| row.get(0),
    )?;
    Ok(records as u64 + request_payload(conn, log)?)
}

// The payload of all logs, for the total limit and the statistics.
pub(crate) fn stored_total(conn: &Connection) -> Result<u64> {
    let bytes: i64 = conn.query_row(
        "SELECT
           (SELECT coalesce(sum(length(payload)),0) FROM records)
         + (SELECT coalesce(sum(length(payload)
              +length(coalesce(answer,x''))),0) FROM join_requests)",
        [],
        |row| row.get(0),
    )?;
    Ok(bytes as u64)
}

// Removes records past retention, then the oldest records until `extra`
// more bytes fit under the size limit of the log. Only records go;
// requests and answers stay for their retention.
fn evict_for(
    conn: &Connection,
    log: &LogId,
    extra: u64,
    limits: &Limits,
) -> Result<()> {
    let cutoff = limits.now.saturating_sub(RETENTION) as i64;
    conn.execute(
        "DELETE FROM records WHERE log_id=?1 AND stored_at<?2",
        params![log.0.as_slice(), cutoff],
    )?;
    while log_payload(conn, log)? + extra > limits.log_bytes {
        let removed = conn.execute(
            "DELETE FROM records WHERE log_id=?1 AND seq=(SELECT min(seq)
             FROM records WHERE log_id=?1)",
            [log.0.as_slice()],
        )?;
        if removed == 0 {
            break;
        }
    }
    Ok(())
}

// Makes room for `extra` bytes of a request or an answer: the oldest
// records go first, as for an append. It refuses when the requests and
// answers alone would pass the limit, or when the server is over its
// total limit.
fn check_room(
    conn: &Connection,
    log: &LogId,
    extra: usize,
    limits: &Limits,
) -> Result<()> {
    let extra = extra as u64;
    purge_log_requests(conn, log, limits)?;
    if request_payload(conn, log)? + extra > limits.log_bytes
        || stored_total(conn)? + extra > limits.total_bytes
    {
        return reject(Code::Quota);
    }
    evict_for(conn, log, extra, limits)
}

// Removes records past retention, then the oldest records over the size
// limit of the log.
fn trim(conn: &Connection, log: &LogId, limits: &Limits) -> Result<()> {
    // A transfer log drops no record.
    if objects::is_transfer(conn, log)? {
        return Ok(());
    }
    evict_for(conn, log, 0, limits)
}

fn append(
    conn: &Connection,
    log: &LogId,
    record: &Blob,
    record_hash: Option<&Hash>,
    limits: &Limits,
) -> Result<Reply> {
    let seq: i64 = conn.query_row(
        "SELECT next_seq FROM logs WHERE id=?1",
        [log.0.as_slice()],
        |row| row.get(0),
    )?;
    // the requests and answers of the log do not give way to a record,
    // so they bound the room of the records
    purge_log_requests(conn, log, limits)?;
    if request_payload(conn, log)? + record.data().len() as u64
        > limits.log_bytes
        || stored_total(conn)? + record.data().len() as u64
            > limits.total_bytes
    {
        return reject(Code::Quota);
    }
    // A member who floods the log slows down, so that real records are
    // not pushed out before offline members read them.
    let since = limits.now.saturating_sub(RATE_WINDOW) as i64;
    let (count, bytes): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(length(payload)),0) FROM records
         WHERE log_id=?1 AND stored_at>?2",
        params![log.0.as_slice(), since],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= RATE_APPENDS
        || bytes + record.data().len() as i64 > RATE_BYTES
    {
        return reject(Code::Quota);
    }
    conn.execute(
        "INSERT INTO records(log_id,seq,stored_at,payload,record_hash)
         VALUES (?1,?2,?3,?4,?5)",
        params![
            log.0.as_slice(),
            seq,
            limits.now as i64,
            record.data(),
            record_hash.map(|hash| hash.0.to_vec())
        ],
    )?;
    conn.execute(
        "UPDATE logs SET next_seq=next_seq+1 WHERE id=?1",
        [log.0.as_slice()],
    )?;
    trim(conn, log, limits)?;
    Ok(Reply::Appended { seq: seq as u64 })
}

fn fetch(
    conn: &Connection,
    log: &LogId,
    after: u64,
    limit: u32,
    limits: &Limits,
) -> Result<Reply> {
    trim(conn, log, limits)?;
    let limit = limit.clamp(1, MAX_FETCH);
    let mut budget = MAX_FRAME - REPLY_OVERHEAD;
    let mut statement = conn.prepare(
        "SELECT seq, stored_at, payload, digest FROM records
         WHERE log_id=?1 AND seq>?2 ORDER BY seq LIMIT ?3",
    )?;
    let records = statement
        .query_map(
            params![log.0.as_slice(), after as i64, limit as i64],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // A reply must fit in one frame, or the client could never read past
    // a large record.
    let mut kept = Vec::new();
    for (seq, stored_at, payload, deleted) in records {
        let size = encoded_size(payload.len());
        if size > budget && !kept.is_empty() {
            break;
        }
        budget = budget.saturating_sub(size);
        // A deleted record keeps the digest of its old payload.
        let (payload, digest) = match deleted {
            Some(digest) => (
                None,
                Fixed(
                    digest
                        .try_into()
                        .map_err(|_| anyhow!("invalid digest"))?,
                ),
            ),
            None => {
                let digest = Fixed(hash(&payload));
                (Some(Blob::new(payload)?), digest)
            }
        };
        kept.push(Record {
            seq: seq as u64,
            stored_at: stored_at as u64,
            payload,
            digest,
        });
    }
    let records = kept;
    let oldest: i64 = conn.query_row(
        "SELECT coalesce(min(seq), (SELECT next_seq FROM logs WHERE id=?1))
         FROM records WHERE log_id=?1",
        [log.0.as_slice()],
        |row| row.get(0),
    )?;
    Ok(Reply::Records { records, oldest: oldest as u64 })
}

// The payload, record token hash, and deletion digest of one record.
type StoredRecord = (Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>);

// Removes the payload of one record and keeps its digest. A record that
// is already gone gets `Done`, so that a retry never blocks a client.
fn delete_record(
    conn: &Connection,
    log: &LogId,
    seq: u64,
    token: &Token,
) -> Result<Reply> {
    let manage = authorize(conn, log, token, Access::Manage).is_ok();
    let row: Option<StoredRecord> = conn
        .query_row(
            "SELECT payload, record_hash, digest FROM records
             WHERE log_id=?1 AND seq=?2",
            params![log.0.as_slice(), seq as i64],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((payload, record_hash, digest)) = row else {
        // A trimmed record: the log must still exist.
        let known: i64 = conn.query_row(
            "SELECT count(*) FROM logs WHERE id=?1",
            [log.0.as_slice()],
            |row| row.get(0),
        )?;
        if known == 0 {
            return reject(Code::Unauthorized);
        }
        return Ok(Reply::Done);
    };
    if digest.is_some() {
        return Ok(Reply::Done);
    }
    let own = record_hash.is_some_and(|stored| stored == hash(&token.0));
    if !manage && !own {
        return reject(Code::Unauthorized);
    }
    conn.execute(
        "UPDATE records SET payload=X'', record_hash=NULL, digest=?3
         WHERE log_id=?1 AND seq=?2",
        params![log.0.as_slice(), seq as i64, hash(&payload).to_vec()],
    )?;
    Ok(Reply::Done)
}

// Finds an open or closed join box that belongs to a log.
fn join_box(
    conn: &Connection,
    log: &LogId,
    join_box: &LogId,
) -> Result<bool> {
    let found: Option<bool> = conn
        .query_row(
            "SELECT open FROM join_boxes WHERE id=?1 AND log_id=?2",
            params![join_box.0.as_slice(), log.0.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    found.map_or_else(|| reject(Code::Unauthorized), Ok)
}

// Whether a token paid for a log. A box of such a log needs no token.
fn paid(conn: &Connection, log: &LogId) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT paid FROM logs WHERE id=?1",
            [log.0.as_slice()],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(false))
}

// Removes the requests of a join box that are past retention: 14 days
// after the answer, or after the post when there is no answer.
fn purge_requests(
    conn: &Connection,
    box_id: &LogId,
    limits: &Limits,
) -> Result<()> {
    let cutoff = limits.now.saturating_sub(RETENTION) as i64;
    conn.execute(
        "DELETE FROM join_requests
         WHERE box_id=?1 AND coalesce(answered_at,stored_at)<?2",
        params![box_id.0.as_slice(), cutoff],
    )?;
    Ok(())
}

// Removes a log with its records, join boxes, and join requests.
// What a request writes: a log, or a join box whose log it is.
enum Touch {
    Log(LogId),
    JoinBox(LogId),
}

fn touched(operation: &Operation) -> Option<Touch> {
    match operation {
        Operation::Append { log, .. }
        | Operation::DeleteRecord { log, .. }
        | Operation::Answer { log, .. }
        | Operation::DeleteLog { log, .. } => {
            Some(Touch::Log(log.clone()))
        }
        Operation::PostJoin { join_box, .. } => {
            Some(Touch::JoinBox(join_box.clone()))
        }
        _ => None,
    }
}

fn written_log(
    conn: &Connection,
    touch: Option<Touch>,
) -> Result<Option<LogId>> {
    match touch {
        None => Ok(None),
        Some(Touch::Log(log)) => Ok(Some(log)),
        Some(Touch::JoinBox(id)) => {
            let log: Option<Vec<u8>> = conn
                .query_row(
                    "SELECT log_id FROM join_boxes WHERE id=?1",
                    [id.0.as_slice()],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(log.and_then(|bytes| bytes.try_into().ok()).map(Fixed))
        }
    }
}

/// Checks the logs of a `watch`: each one with a record after its
/// cursor, or that is gone. It never waits; the connection layer waits.
fn watch(
    conn: &Connection,
    logs: &[WatchLog],
    wait: u32,
) -> Result<Reply> {
    if logs.len() > MAX_WATCH_LOGS || wait > MAX_WATCH_WAIT {
        return reject(Code::Invalid);
    }
    let mut changed = Vec::new();
    for entry in logs {
        let next: Option<i64> = conn
            .query_row(
                "SELECT next_seq FROM logs WHERE id=?1",
                [entry.log.0.as_slice()],
                |row| row.get(0),
            )
            .optional()?;
        let Some(next) = next else {
            changed.push(entry.log.clone());
            continue;
        };
        authorize(conn, &entry.log, &entry.read, Access::Read)?;
        if (next as u64).saturating_sub(1) > entry.after {
            changed.push(entry.log.clone());
        }
    }
    Ok(Reply::Changed { logs: changed })
}

fn delete_log(conn: &Connection, log: &LogId) -> Result<()> {
    let id = log.0.as_slice();
    conn.execute(
        "DELETE FROM join_requests WHERE box_id IN
         (SELECT id FROM join_boxes WHERE log_id=?1)",
        [id],
    )?;
    conn.execute("DELETE FROM join_boxes WHERE log_id=?1", [id])?;
    conn.execute("DELETE FROM records WHERE log_id=?1", [id])?;
    conn.execute("DELETE FROM logs WHERE id=?1", [id])?;
    Ok(())
}

// Each check that spends a token runs in the transaction of the
// operation: the order is verify, spend, then the operation. A failed
// operation rolls the spend back.
fn dispatch(
    conn: &Connection,
    operation: Operation,
    limits: &Limits,
    (settings, store, identity): (
        &AccessSettings,
        &objects::StoreSettings,
        Option<&Identity>,
    ),
) -> Result<Reply> {
    let now = limits.now;
    // A transfer log past its life is gone for each operation, and its
    // bytes do not count in the total any more.
    objects::remove_expired(conn, now)?;
    match operation {
        Operation::Hello {} => Ok(Reply::Hello {
            min: MIN_VERSION,
            max: PROTOCOL_VERSION,
            features: FEATURES
                .iter()
                .map(|name| name.to_string())
                .collect(),
        }),
        Operation::Watch { logs, wait } => watch(conn, &logs, wait),
        Operation::Objects {} => {
            Ok(Reply::Objects { endpoint: store.endpoint.clone() })
        }
        Operation::CheckEnrollment { enrollment } => {
            enrolled(conn, &enrollment)?;
            Ok(Reply::Done)
        }
        Operation::CreateLog {
            enrollment,
            token,
            read_hash,
            write_hash,
            manage_hash,
            kind,
        } => {
            let kind = match kind {
                Some(im_wire::LogKind::Transfer) => objects::TRANSFER,
                Some(im_wire::LogKind::Chat) | None => 0,
            };
            let paid = match (enrollment, token) {
                (Some(enrollment), None) => {
                    enrolled(conn, &enrollment)?;
                    false
                }
                (None, Some(token)) => {
                    access::pay(
                        conn,
                        settings,
                        TokenKind::Chat,
                        &token,
                        now,
                    )?;
                    true
                }
                _ => return reject(Code::Invalid),
            };
            remove_idle_logs(conn, limits)?;
            sweep_requests(conn, limits)?;
            access::sweep_rights(conn, now)?;
            let count: i64 =
                conn.query_row("SELECT count(*) FROM logs", [], |row| {
                    row.get(0)
                })?;
            if count >= MAX_LOGS {
                return reject(Code::Quota);
            }
            let log: LogId = Fixed(random_bytes()?);
            let hashes: [&Hash; 3] =
                [&read_hash, &write_hash, &manage_hash];
            conn.execute(
                "INSERT INTO logs(id,read_hash,write_hash,manage_hash,
                 touched,paid,kind,created)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?5)",
                params![
                    log.0.as_slice(),
                    hashes[0].0.as_slice(),
                    hashes[1].0.as_slice(),
                    hashes[2].0.as_slice(),
                    limits.now as i64,
                    paid,
                    kind
                ],
            )?;
            Ok(Reply::Log { log })
        }
        Operation::Append { log, write, record, record_hash } => {
            authorize(conn, &log, &write, Access::Write)?;
            touch(conn, &log, limits)?;
            let hash = record_hash.as_ref();
            if objects::is_transfer(conn, &log)? {
                return objects::append(
                    conn, &log, &record, hash, now, store,
                );
            }
            append(conn, &log, &record, hash, limits)
        }
        Operation::DeleteRecord { log, seq, token } => {
            delete_record(conn, &log, seq, &token)
        }
        Operation::Fetch { log, read, after, limit } => {
            authorize(conn, &log, &read, Access::Read)?;
            touch(conn, &log, limits)?;
            fetch(conn, &log, after, limit, limits)
        }
        Operation::CreateJoinBox { log, .. }
            if objects::is_transfer(conn, &log)? =>
        {
            // A join box makes room by the drop of old records.
            reject(Code::Invalid)
        }
        Operation::CreateJoinBox { enrollment, token, log, manage } => {
            let free = match (enrollment, token) {
                (Some(enrollment), None) => {
                    enrolled(conn, &enrollment)?;
                    false
                }
                (None, Some(token)) => {
                    // a paid log takes boxes with no token; refuse
                    // before the token burns
                    authorize(conn, &log, &manage, Access::Manage)?;
                    if paid(conn, &log)? {
                        return reject(Code::Invalid);
                    }
                    access::pay(
                        conn,
                        settings,
                        TokenKind::Chat,
                        &token,
                        now,
                    )?;
                    false
                }
                (None, None) => true,
                (Some(_), Some(_)) => return reject(Code::Invalid),
            };
            authorize(conn, &log, &manage, Access::Manage)?;
            // the token of the log paid for its boxes
            if free && !paid(conn, &log)? {
                return reject(Code::Unauthorized);
            }
            let boxes: i64 = conn.query_row(
                // a closed box takes no more requests, so only the
                // open ones count to the limit.
                "SELECT count(*) FROM join_boxes
                 WHERE log_id=?1 AND open=1",
                [log.0.as_slice()],
                |row| row.get(0),
            )?;
            if boxes >= MAX_JOIN_BOXES {
                return reject(Code::Quota);
            }
            let id: LogId = Fixed(random_bytes()?);
            let write: Token = Fixed(random_bytes()?);
            conn.execute(
                "INSERT INTO join_boxes(id,log_id,write_hash) VALUES (?1,?2,?3)",
                params![
                    id.0.as_slice(),
                    log.0.as_slice(),
                    hash(&write.0).as_slice()
                ],
            )?;
            Ok(Reply::JoinBox { join_box: id, write })
        }
        Operation::PostJoin {
            join_box: id,
            write,
            request,
            answer_hash,
        } => {
            if request.data().len() > MAX_JOIN_REQUEST {
                return reject(Code::Invalid);
            }
            let found: Option<(Vec<u8>, bool, i64, Vec<u8>)> = conn
                .query_row(
                    "SELECT write_hash, open, next_number, log_id
                     FROM join_boxes WHERE id=?1",
                    [id.0.as_slice()],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((stored, open, number, owner)) = found else {
                return reject(Code::Unauthorized);
            };
            if stored != hash(&write.0) {
                return reject(Code::Unauthorized);
            }
            let owner: LogId = Fixed(
                owner
                    .try_into()
                    .map_err(|_| anyhow!("stored log ID is malformed"))?,
            );
            purge_log_requests(conn, &owner, limits)?;
            // A client that lost the reply posts the same bytes again;
            // it gets the first number, and nothing is stored twice.
            // The same bytes with another answer hash are a conflict.
            // This holds also in a closed box, so that a joiner whose
            // request was answered and closed can find its number.
            let stored: Option<(i64, Vec<u8>)> = conn
                .query_row(
                    "SELECT number, answer_hash FROM join_requests
                     WHERE box_id=?1 AND payload=?2",
                    params![id.0.as_slice(), request.data()],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((number, stored_hash)) = stored {
                if stored_hash != answer_hash.0.as_slice() {
                    return reject(Code::Conflict);
                }
                return Ok(Reply::Posted { number: number as u64 });
            }
            // A closed box takes no new row.
            if !open {
                return reject(Code::Closed);
            }
            // Only open rows count: an answered row is bounded by the
            // payload limit of the log, and it goes after 14 days.
            let count: i64 = conn.query_row(
                "SELECT count(*) FROM join_requests
                 WHERE box_id=?1 AND answer IS NULL",
                [id.0.as_slice()],
                |row| row.get(0),
            )?;
            if count >= MAX_JOIN_REQUESTS {
                return reject(Code::Quota);
            }
            check_room(conn, &owner, request.data().len(), limits)?;
            conn.execute(
                "INSERT INTO join_requests
                 (box_id,number,stored_at,payload,answer_hash)
                 VALUES (?1,?2,?3,?4,?5)",
                params![
                    id.0.as_slice(),
                    number,
                    limits.now as i64,
                    request.data(),
                    answer_hash.0.as_slice()
                ],
            )?;
            conn.execute(
                "UPDATE join_boxes SET next_number=next_number+1 WHERE id=?1",
                [id.0.as_slice()],
            )?;
            Ok(Reply::Posted { number: number as u64 })
        }
        Operation::Answer {
            log,
            manage,
            join_box: id,
            number,
            answer,
        } => {
            if answer.data().len() > MAX_ANSWER {
                return reject(Code::Invalid);
            }
            authorize(conn, &log, &manage, Access::Manage)?;
            touch(conn, &log, limits)?;
            join_box(conn, &log, &id)?;
            purge_log_requests(conn, &log, limits)?;
            let found: Option<bool> = conn
                .query_row(
                    "SELECT answer IS NOT NULL FROM join_requests
                     WHERE box_id=?1 AND number=?2",
                    params![id.0.as_slice(), number as i64],
                    |row| row.get(0),
                )
                .optional()?;
            match found {
                None => return reject(Code::Invalid),
                Some(true) => return reject(Code::Conflict),
                Some(false) => {}
            }
            // an answer counts in the payload of its log, as a record
            check_room(conn, &log, answer.data().len(), limits)?;
            conn.execute(
                "UPDATE join_requests SET answer=?3, answered_at=?4
                 WHERE box_id=?1 AND number=?2",
                params![
                    id.0.as_slice(),
                    number as i64,
                    answer.data(),
                    limits.now as i64
                ],
            )?;
            Ok(Reply::Done)
        }
        Operation::FetchAnswer { join_box: id, number, read } => {
            purge_requests(conn, &id, limits)?;
            let found: Option<(Vec<u8>, Option<Vec<u8>>)> = conn
                .query_row(
                    "SELECT answer_hash, answer FROM join_requests
                     WHERE box_id=?1 AND number=?2",
                    params![id.0.as_slice(), number as i64],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            // a missing request gets the same code as a wrong token
            let Some((stored, answer)) = found else {
                return reject(Code::Unauthorized);
            };
            if stored != hash(&read.0) {
                return reject(Code::Unauthorized);
            }
            let answer = match answer {
                Some(bytes) => Some(Blob::new(bytes)?),
                None => None,
            };
            Ok(Reply::Answer { answer })
        }
        Operation::FetchJoins { log, manage, join_box: id, after } => {
            authorize(conn, &log, &manage, Access::Manage)?;
            touch(conn, &log, limits)?;
            join_box(conn, &log, &id)?;
            let mut statement = conn.prepare(
                "SELECT number, payload FROM join_requests
                 WHERE box_id=?1 AND number>?2 ORDER BY number LIMIT ?3",
            )?;
            let requests = statement
                .query_map(
                    params![
                        id.0.as_slice(),
                        after as i64,
                        MAX_FETCH as i64
                    ],
                    |row| {
                        Ok((
                            row.get::<_, i64>(0)?,
                            row.get::<_, Vec<u8>>(1)?,
                        ))
                    },
                )?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut budget = MAX_FRAME - REPLY_OVERHEAD;
            let mut kept = Vec::new();
            for (number, payload) in requests {
                let size = encoded_size(payload.len());
                if size > budget {
                    break;
                }
                budget -= size;
                kept.push(JoinEntry {
                    number: number as u64,
                    request: Blob::new(payload)?,
                });
            }
            Ok(Reply::Joins { requests: kept })
        }
        Operation::RotateTokens {
            log,
            manage,
            read_hash,
            write_hash,
            manage_hash,
        } => {
            authorize(conn, &log, &manage, Access::Manage)?;
            touch(conn, &log, limits)?;
            conn.execute(
                "UPDATE logs SET read_hash=?2, write_hash=?3, manage_hash=?4
                 WHERE id=?1",
                params![
                    log.0.as_slice(),
                    read_hash.0.as_slice(),
                    write_hash.0.as_slice(),
                    manage_hash.0.as_slice()
                ],
            )?;
            Ok(Reply::Done)
        }
        Operation::TokenKeys {} => {
            access::token_keys(conn, settings, identity, now)
        }
        Operation::Redeem { right, secret, blinded } => {
            access::redeem(conn, settings, now, &right, &secret, &blinded)
        }
        Operation::Issue { secret, kind, blinded } => {
            access::issue(conn, settings, now, &secret, kind, &blinded)
        }
        Operation::Exchange { kind, tokens, blinded } => {
            access::exchange(conn, settings, now, kind, &tokens, &blinded)
        }
        Operation::MakeRight { token, right_hash, expires_at } => {
            access::make_right(
                conn,
                settings,
                now,
                &token,
                &right_hash,
                expires_at,
            )
        }
        Operation::Balance { secret } => {
            access::balance(conn, settings, now, &secret)
        }
        Operation::InviteState { secret } => {
            access::invite_state(conn, settings, now, &secret)
        }
        Operation::DeleteLog { log, manage, blinded } => {
            authorize(conn, &log, &manage, Access::Manage)?;
            // a log of the enrollment was not paid for
            if !paid(conn, &log)? {
                return reject(Code::Invalid);
            }
            delete_log(conn, &log)?;
            access::refund(conn, settings, now, &blinded)
        }
        Operation::CloseJoinBox { log, manage, join_box: id } => {
            authorize(conn, &log, &manage, Access::Manage)?;
            join_box(conn, &log, &id)?;
            conn.execute(
                "UPDATE join_boxes SET open=0 WHERE id=?1",
                [id.0.as_slice()],
            )?;
            // the requests and the answers stay: a joiner of a one-time
            // code reads its answer after the close. They go with the
            // log, and 14 days after the answer.
            Ok(Reply::Done)
        }
    }
}

#[cfg(test)]
mod touch_tests {
    use super::*;

    fn logs(touched: i64) -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE logs (id BLOB PRIMARY KEY, touched INTEGER);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO logs VALUES (?1, ?2)",
            params![[1u8; 32].as_slice(), touched],
        )
        .unwrap();
        conn
    }

    fn touched(conn: &Connection) -> i64 {
        conn.query_row("SELECT touched FROM logs", [], |row| row.get(0))
            .unwrap()
    }

    fn limits(now: u64) -> Limits {
        Limits { now, log_bytes: 0, total_bytes: 0 }
    }

    #[test]
    fn a_read_of_a_log_touched_today_writes_nothing() {
        let conn = logs(1000);
        let id: LogId = Fixed([1; 32]);
        touch(&conn, &id, &limits(1000 + 3600)).unwrap();
        assert_eq!(conn.changes(), 0);
        assert_eq!(touched(&conn), 1000);
        touch(&conn, &id, &limits(1000 + 2 * 86_400)).unwrap();
        assert_eq!(touched(&conn), 1000 + 2 * 86_400);
    }
}
