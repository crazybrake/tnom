//! Large objects: a transfer log, a one-time log for a large object
//! such as the history of a person for a new own device. It drops no
//! record, refuses an append when it is full, and goes 7 days after
//! its creation. Files can use this module later.

use anyhow::Result;
use im_wire::{Blob, Code, Hash, LogId, Reply};
use rusqlite::{params, Connection, OptionalExtension};

/// The life of a transfer log from its creation.
pub const TRANSFER_LIFE: u64 = 7 * 24 * 60 * 60;
/// The bytes that each record of a transfer log counts at least, so
/// that empty records cannot pass the limits.
pub const RECORD_CHARGE: u64 = 1024;
/// The length of the window of the byte rate.
const RATE_WINDOW: u64 = 60;
/// The value of `logs.kind` for a transfer log; a chat log has 0.
pub(crate) const TRANSFER: i64 = 1;

/// The limits of large objects, and the place of this module.
#[derive(Clone, Debug)]
pub struct StoreSettings {
    /// The most bytes of one transfer log.
    pub transfer_log_bytes: u64,
    /// The most bytes that one transfer log takes in each minute.
    pub transfer_rate_bytes: u64,
    /// The most bytes of all records of the server, of each kind.
    pub total_bytes: u64,
    /// The most bytes of all transfer logs together, so that the rest of
    /// `total_bytes` stays for the chat logs.
    pub transfer_total_bytes: u64,
    /// The endpoint of this module; none is the endpoint of the request.
    pub endpoint: Option<String>,
}

impl Default for StoreSettings {
    fn default() -> Self {
        Self {
            transfer_log_bytes: 2 << 30,
            transfer_rate_bytes: 64 << 20,
            total_bytes: 8 << 30,
            transfer_total_bytes: 4 << 30,
            endpoint: None,
        }
    }
}

/// Whether a log is a transfer log.
pub(crate) fn is_transfer(conn: &Connection, log: &LogId) -> Result<bool> {
    let kind: Option<i64> = conn
        .query_row(
            "SELECT kind FROM logs WHERE id=?1",
            [log.0.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(kind == Some(TRANSFER))
}

/// Appends to a transfer log. It drops nothing: an append that would
/// pass the size of the log, the total of the server, or the byte rate
/// gets `Quota`, and the sender tries again later.
pub(crate) fn append(
    conn: &Connection,
    log: &LogId,
    record: &Blob,
    record_hash: Option<&Hash>,
    now: u64,
    settings: &StoreSettings,
) -> Result<Reply> {
    let size = record.data().len() as u64 + RECORD_CHARGE;
    let (stored, recent): (i64, i64) = conn.query_row(
        "SELECT coalesce(sum(length(payload)+?3),0),
                coalesce(sum(CASE WHEN stored_at>?2
                    THEN length(payload)+?3 ELSE 0 END),0)
         FROM records WHERE log_id=?1",
        params![
            log.0.as_slice(),
            now.saturating_sub(RATE_WINDOW) as i64,
            RECORD_CHARGE as i64
        ],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if stored as u64 + size > settings.transfer_log_bytes
        || recent as u64 + size > settings.transfer_rate_bytes
        || transfer_total(conn)? + size > settings.transfer_total_bytes
        || crate::stored_total(conn)? + size > settings.total_bytes
    {
        return crate::reject(Code::Quota);
    }
    let seq: i64 = conn.query_row(
        "SELECT next_seq FROM logs WHERE id=?1",
        [log.0.as_slice()],
        |row| row.get(0),
    )?;
    conn.execute(
        "INSERT INTO records(log_id,seq,stored_at,payload,record_hash)
         VALUES (?1,?2,?3,?4,?5)",
        params![
            log.0.as_slice(),
            seq,
            now as i64,
            record.data(),
            record_hash.map(|hash| hash.0.to_vec())
        ],
    )?;
    conn.execute(
        "UPDATE logs SET next_seq=next_seq+1 WHERE id=?1",
        [log.0.as_slice()],
    )?;
    crate::access::count(conn, now, crate::access::Counter::Appends, 1)?;
    Ok(Reply::Appended { seq: seq as u64 })
}

// The bytes of all transfer logs, each record with its charge.
fn transfer_total(conn: &Connection) -> Result<u64> {
    let bytes: i64 = conn.query_row(
        "SELECT coalesce(sum(length(r.payload)+?2),0)
         FROM records r JOIN logs l ON r.log_id=l.id WHERE l.kind=?1",
        params![TRANSFER, RECORD_CHARGE as i64],
        |row| row.get(0),
    )?;
    Ok(bytes as u64)
}

/// Removes each transfer log, with its records, that was made more than
/// `TRANSFER_LIFE` ago, also when nobody read it.
pub(crate) fn remove_expired(conn: &Connection, now: u64) -> Result<()> {
    let cutoff = now.saturating_sub(TRANSFER_LIFE) as i64;
    let gone = "SELECT id FROM logs WHERE kind=?1 AND created<?2";
    conn.execute(
        &format!("DELETE FROM records WHERE log_id IN ({gone})"),
        params![TRANSFER, cutoff],
    )?;
    // A transfer log takes no join box; this removes old ones too.
    conn.execute(
        &format!(
            "DELETE FROM join_requests WHERE box_id IN
                (SELECT id FROM join_boxes WHERE log_id IN ({gone}))"
        ),
        params![TRANSFER, cutoff],
    )?;
    conn.execute(
        &format!("DELETE FROM join_boxes WHERE log_id IN ({gone})"),
        params![TRANSFER, cutoff],
    )?;
    conn.execute(
        "DELETE FROM logs WHERE kind=?1 AND created<?2",
        params![TRANSFER, cutoff],
    )?;
    Ok(())
}
