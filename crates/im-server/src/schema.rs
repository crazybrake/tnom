//! The schema version of the server database (`PRAGMA user_version`)
//! and the steps from each earlier version. A database of before the
//! version is version 0. Each step runs once, in order, inside one
//! savepoint, so a failed step changes nothing (docs/storage.md).

use crate::access;
use anyhow::Result;
use rusqlite::Connection;

/// The schema version that this build writes.
pub const SERVER_SCHEMA: u32 = 2;

/// The database was made by a newer `tnomd`; nothing was changed.
#[derive(Debug)]
pub struct NewerDatabase;

impl std::fmt::Display for NewerDatabase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The database was made by a newer version of tnomd")
    }
}

impl std::error::Error for NewerDatabase {}

type Step = fn(&Connection) -> Result<()>;

/// Step `n` takes a database from version `n - 1` to `n`.
const STEPS: [Step; SERVER_SCHEMA as usize] = [step_1, step_2];

/// Takes the database to `SERVER_SCHEMA`, or refuses a newer one.
pub fn migrate(conn: &Connection) -> Result<()> {
    migrate_with(conn, &STEPS)
}

fn migrate_with(conn: &Connection, steps: &[Step]) -> Result<()> {
    let version: u32 =
        conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let target = steps.len() as u32;
    if version > target {
        return Err(NewerDatabase.into());
    }
    if version == target {
        return Ok(());
    }
    conn.execute_batch("SAVEPOINT migrate;")?;
    let done = steps[version as usize..]
        .iter()
        .try_for_each(|step| step(conn))
        .and_then(|()| {
            conn.pragma_update(None, "user_version", target)?;
            Ok(())
        });
    match done {
        Ok(()) => conn.execute_batch("RELEASE migrate;")?,
        Err(error) => {
            conn.execute_batch("ROLLBACK TO migrate; RELEASE migrate;")?;
            return Err(error);
        }
    }
    Ok(())
}

/// From a database of before the version: each table of today, and the
/// column changes of the stages before it.
fn step_1(conn: &Connection) -> Result<()> {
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
        conn.execute_batch("ALTER TABLE logs DROP COLUMN epoch;")?;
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
    Ok(())
}

/// The daily counters of new logs and appended records.
fn step_2(conn: &Connection) -> Result<()> {
    for column in ["new_logs", "appends"] {
        let found: i64 = conn.query_row(
            "SELECT count(*) FROM pragma_table_info('daily')
             WHERE name = ?1",
            [column],
            |row| row.get(0),
        )?;
        if found == 0 {
            conn.execute_batch(&format!(
                "ALTER TABLE daily ADD COLUMN {column} INTEGER
                 NOT NULL DEFAULT 0;"
            ))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_1_gets_the_traffic_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE daily (day INTEGER PRIMARY KEY NOT NULL,
             registrations INTEGER NOT NULL DEFAULT 0);
             INSERT INTO daily (day, registrations) VALUES (5, 2);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        migrate_with(&conn, &STEPS).unwrap();
        assert_eq!(version(&conn), 2);
        let row: (i64, i64, i64) = conn
            .query_row(
                "SELECT registrations, new_logs, appends FROM daily",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, (2, 0, 0));
    }

    fn version(conn: &Connection) -> u32 {
        conn.query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    fn make(conn: &Connection) -> Result<()> {
        conn.execute_batch("CREATE TABLE made (id INTEGER);")?;
        Ok(())
    }

    fn fail(_: &Connection) -> Result<()> {
        anyhow::bail!("step failed")
    }

    #[test]
    fn a_failing_step_changes_nothing() {
        let conn = Connection::open_in_memory().unwrap();
        assert!(migrate_with(&conn, &[make, fail]).is_err());
        assert_eq!(version(&conn), 0);
        let made: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'made'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(made, 0);
    }

    #[test]
    fn the_steps_after_the_version_run() {
        let conn = Connection::open_in_memory().unwrap();
        migrate_with(&conn, &[make]).unwrap();
        assert_eq!(version(&conn), 1);
        // again: nothing runs, so the table is not made twice
        migrate_with(&conn, &[make]).unwrap();
        assert_eq!(version(&conn), 1);
    }
}
