use anyhow::{anyhow, Result};
use im_core::vault::{random_bytes, record_get, record_put, Vault};
use im_wire::{
    Blob, Code, Entry, Fixed, Operation, Outcome, QueueId, Reply, Request,
    Response, Token, MAX_FRAME,
};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    fmt,
    time::{SystemTime, UNIX_EPOCH},
};

const RETENTION: u64 = 7 * 24 * 60 * 60;
const MAX_QUEUES: i64 = 64;
const MAX_PENDING: i64 = 1000;
const MAX_BYTES: i64 = 16 * 1024 * 1024;
const ENROLLMENT: &str = "server.enrollment.hash";

pub struct QueueService {
    vault: Vault,
}

#[derive(Debug)]
struct Rejected(Code);

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("queue request rejected")
    }
}

impl std::error::Error for Rejected {}

fn reject<T>(code: Code) -> Result<T> {
    Err(anyhow::Error::new(Rejected(code)))
}

fn hash(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn timestamp() -> Result<u64> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    i64::try_from(seconds.saturating_add(RETENTION))?;
    Ok(seconds)
}

impl QueueService {
    pub fn new(
        mut vault: Vault,
        enrollment: Option<Token>,
    ) -> Result<Self> {
        let _: [u8; 32] = vault
            .transaction(|conn| {
                conn.execute_batch(
                    "CREATE TABLE IF NOT EXISTS queue_queues (
                    id BLOB PRIMARY KEY NOT NULL,
                    read_hash BLOB NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS queue_grants (
                    id BLOB PRIMARY KEY NOT NULL,
                    queue_id BLOB NOT NULL,
                    write_hash BLOB NOT NULL,
                    expires_at INTEGER NOT NULL,
                    revoked INTEGER NOT NULL DEFAULT 0,
                    FOREIGN KEY(queue_id) REFERENCES queue_queues(id),
                    UNIQUE(queue_id, write_hash)
                 );
                 CREATE TABLE IF NOT EXISTS queue_envelopes (
                    position INTEGER PRIMARY KEY AUTOINCREMENT,
                    queue_id BLOB NOT NULL,
                    id BLOB NOT NULL,
                    payload_hash BLOB NOT NULL,
                    payload BLOB,
                    stored_at INTEGER NOT NULL,
                    expires_at INTEGER NOT NULL,
                    FOREIGN KEY(queue_id) REFERENCES queue_queues(id),
                    UNIQUE(queue_id, id)
                 );
                 CREATE INDEX IF NOT EXISTS queue_expiry
                    ON queue_envelopes(queue_id, expires_at);
                 CREATE INDEX IF NOT EXISTS grant_expiry
                    ON queue_grants(queue_id, expires_at);",
                )?;
                match enrollment {
                    Some(token) => {
                        let digest = hash(&token.0);
                        record_put(conn, ENROLLMENT, &digest)?;
                        Ok(digest)
                    }
                    None => record_get(conn, ENROLLMENT)?
                        .ok_or_else(|| anyhow!("enrollment is required")),
                }
            })
            .map_err(|_| anyhow!("queue initialization failed"))?;
        Ok(Self { vault })
    }

    pub fn handle(&mut self, request: Request) -> Response {
        let Request { version, request_id, operation } = request;
        let kind = operation.kind();
        let started = std::time::Instant::now();
        let outcome = if version != 1 {
            Outcome::Error(Code::Invalid)
        } else {
            let result = self.vault.transaction(|conn| {
                let now = timestamp()?;
                dispatch(conn, operation, now, request_id)
            });
            match result {
                Ok(reply) => Outcome::Ok(reply),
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
        Response { version: 1, request_id, outcome }
    }
}

fn owner(conn: &Connection, queue: &QueueId, read: &Token) -> Result<()> {
    let allowed: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM queue_queues
         WHERE id=?1 AND read_hash=?2)",
        params![queue.0.as_slice(), hash(&read.0).as_slice()],
        |row| row.get(0),
    )?;
    if !allowed {
        return reject(Code::Unauthorized);
    }
    Ok(())
}

fn writer(
    conn: &Connection,
    queue: &QueueId,
    write: &Token,
    now: u64,
) -> Result<()> {
    let allowed: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM queue_grants
         WHERE queue_id=?1 AND write_hash=?2
         AND revoked=0 AND expires_at>?3)",
        params![queue.0.as_slice(), hash(&write.0).as_slice(), now],
        |row| row.get(0),
    )?;
    if !allowed {
        return reject(Code::Unauthorized);
    }
    Ok(())
}

fn cleanup(conn: &Connection, queue: &QueueId, now: u64) -> Result<()> {
    conn.execute(
        "DELETE FROM queue_envelopes WHERE position IN (
         SELECT position FROM queue_envelopes
         WHERE queue_id=?1 AND expires_at<=?2 LIMIT 64)",
        params![queue.0.as_slice(), now],
    )?;
    conn.execute(
        "DELETE FROM queue_grants WHERE id IN (
         SELECT id FROM queue_grants
         WHERE queue_id=?1 AND expires_at<=?2 LIMIT 64)",
        params![queue.0.as_slice(), now],
    )?;
    Ok(())
}

fn dispatch(
    conn: &Connection,
    operation: Operation,
    now: u64,
    request_id: u64,
) -> Result<Reply> {
    match operation {
        Operation::CreateQueue { enrollment: token } => {
            let enrollment: [u8; 32] = record_get(conn, ENROLLMENT)?
                .ok_or_else(|| anyhow!("enrollment is required"))?;
            if hash(&token.0) != enrollment {
                return reject(Code::Unauthorized);
            }
            let count: i64 = conn.query_row(
                "SELECT count(*) FROM queue_queues",
                [],
                |row| row.get(0),
            )?;
            if count >= MAX_QUEUES {
                return reject(Code::Quota);
            }
            let queue = Fixed(random_bytes()?);
            let read = Fixed(random_bytes()?);
            conn.execute(
                "INSERT INTO queue_queues(id,read_hash) VALUES (?1,?2)",
                params![queue.0.as_slice(), hash(&read.0).as_slice()],
            )?;
            Ok(Reply::Queue { queue, read })
        }
        Operation::CreateGrant { queue, read, expires_at } => {
            owner(conn, &queue, &read)?;
            if expires_at <= now || expires_at > now + RETENTION {
                return reject(Code::Invalid);
            }
            cleanup(conn, &queue, now)?;
            let grant_id = Fixed(random_bytes()?);
            let write = Fixed(random_bytes()?);
            conn.execute(
                "INSERT INTO queue_grants(
                    id,queue_id,write_hash,expires_at)
                 VALUES (?1,?2,?3,?4)",
                params![
                    grant_id.0.as_slice(),
                    queue.0.as_slice(),
                    hash(&write.0).as_slice(),
                    expires_at,
                ],
            )?;
            Ok(Reply::Grant { grant_id, write, expires_at })
        }
        Operation::RevokeGrant { queue, read, grant_id } => {
            owner(conn, &queue, &read)?;
            cleanup(conn, &queue, now)?;
            conn.execute(
                "UPDATE queue_grants SET revoked=1
                 WHERE queue_id=?1 AND id=?2",
                params![queue.0.as_slice(), grant_id.0.as_slice()],
            )?;
            Ok(Reply::Done)
        }
        Operation::Put { queue, write, envelope_id, payload } => {
            writer(conn, &queue, &write, now)?;
            store(conn, &queue, &envelope_id, &payload, now)
        }
        Operation::Fetch { queue, read, limit, after_position } => {
            owner(conn, &queue, &read)?;
            if !(1..=32).contains(&limit)
                || after_position > i64::MAX as u64
            {
                return reject(Code::Invalid);
            }
            cleanup(conn, &queue, now)?;
            fetch(conn, &queue, limit, after_position, now, request_id)
        }
        Operation::Ack { queue, read, envelope_id } => {
            owner(conn, &queue, &read)?;
            cleanup(conn, &queue, now)?;
            conn.execute(
                "UPDATE queue_envelopes SET payload=NULL
                 WHERE queue_id=?1 AND id=?2",
                params![queue.0.as_slice(), envelope_id.0.as_slice()],
            )?;
            Ok(Reply::Done)
        }
    }
}

fn store(
    conn: &Connection,
    queue: &QueueId,
    id: &Token,
    payload: &Blob,
    now: u64,
) -> Result<Reply> {
    let digest = hash(payload.data());
    let previous: Option<(u64, Vec<u8>)> = conn
        .query_row(
            "SELECT position,payload_hash FROM queue_envelopes
         WHERE queue_id=?1 AND id=?2 AND expires_at>?3",
            params![queue.0.as_slice(), id.0.as_slice(), now],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((position, previous_hash)) = previous {
        if previous_hash != digest {
            return reject(Code::Conflict);
        }
        return Ok(Reply::Accepted { position });
    }
    let (count, bytes): (i64, i64) = conn.query_row(
        "SELECT count(*),coalesce(sum(length(payload)),0)
         FROM queue_envelopes
         WHERE queue_id=?1 AND payload IS NOT NULL AND expires_at>?2",
        params![queue.0.as_slice(), now],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if count >= MAX_PENDING
        || bytes + payload.data().len() as i64 > MAX_BYTES
    {
        return reject(Code::Quota);
    }
    cleanup(conn, queue, now)?;
    // Reusing an expired ID must work even beyond the cleanup batch.
    conn.execute(
        "DELETE FROM queue_envelopes
         WHERE queue_id=?1 AND id=?2 AND expires_at<=?3",
        params![queue.0.as_slice(), id.0.as_slice(), now],
    )?;
    conn.execute(
        "INSERT INTO queue_envelopes(
            queue_id,id,payload_hash,payload,stored_at,expires_at)
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            queue.0.as_slice(),
            id.0.as_slice(),
            digest.as_slice(),
            payload.data(),
            now,
            now + RETENTION
        ],
    )?;
    Ok(Reply::Accepted { position: conn.last_insert_rowid() as u64 })
}

fn fetch(
    conn: &Connection,
    queue: &QueueId,
    limit: u32,
    after_position: u64,
    now: u64,
    request_id: u64,
) -> Result<Reply> {
    let mut statement = conn.prepare(
        "SELECT id,position,stored_at,payload FROM queue_envelopes
         WHERE queue_id=?1 AND payload IS NOT NULL AND expires_at>?2
         AND position>?3 ORDER BY position LIMIT ?4",
    )?;
    let mut rows = statement.query(params![
        queue.0.as_slice(),
        now,
        after_position,
        limit
    ])?;
    let mut entries = Vec::new();
    let empty = Response {
        version: 1,
        request_id,
        outcome: Outcome::Ok(Reply::Items { entries: vec![] }),
    };
    let mut size = serde_json::to_vec(&empty)?.len();
    while let Some(row) = rows.next()? {
        let id: Vec<u8> = row.get(0)?;
        let bytes: Vec<u8> = row.get(3)?;
        let entry = Entry {
            envelope_id: Fixed(id.as_slice().try_into()?),
            position: row.get(1)?,
            stored_at: row.get(2)?,
            payload: Blob::new(bytes)?,
        };
        let addition = serde_json::to_vec(&entry)?.len()
            + usize::from(!entries.is_empty());
        if size + addition >= MAX_FRAME {
            break;
        }
        size += addition;
        entries.push(entry);
    }
    Ok(Reply::Items { entries })
}
