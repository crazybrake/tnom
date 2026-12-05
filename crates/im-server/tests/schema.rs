//! The schema version of the server database: the steps from each
//! earlier version, and the refusal of a newer one.
use im_core::vault::Vault;
use im_server::schema::{NewerDatabase, SERVER_SCHEMA};
use im_server::QueueService;
use im_wire::{Fixed, Token};
use std::path::Path;
use tempfile::TempDir;

const PASSWORD: &[u8] = b"schema test password";
const ENROLLMENT: Token = Fixed([1; 32]);

fn version(path: &Path) -> u32 {
    let mut vault = Vault::open(path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            Ok(conn
                .query_row("PRAGMA user_version", [], |row| row.get(0))?)
        })
        .unwrap()
}

fn columns(path: &Path, table: &str) -> Vec<String> {
    let mut vault = Vault::open(path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            let mut statement = conn.prepare(&format!(
                "SELECT name FROM pragma_table_info('{table}')"
            ))?;
            let names = statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()?;
            Ok(names)
        })
        .unwrap()
}

fn fresh() -> (TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server");
    drop(Vault::create(&path, PASSWORD).unwrap());
    (dir, path)
}

fn start(path: &Path) -> anyhow::Result<QueueService> {
    QueueService::new(Vault::open(path, PASSWORD)?, Some(ENROLLMENT))
}

#[test]
fn a_new_database_gets_the_current_version() {
    let (_dir, path) = fresh();
    drop(start(&path).unwrap());
    assert_eq!(version(&path), SERVER_SCHEMA);
}

// A database of before the version: the tables of an older tnomd, with
// the column `epoch` and with no `digest`.
#[test]
fn a_database_with_no_version_steps_to_the_schema() {
    let (_dir, path) = fresh();
    let mut vault = Vault::open(&path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            conn.execute_batch(
                "CREATE TABLE logs (
                    id BLOB PRIMARY KEY NOT NULL,
                    read_hash BLOB NOT NULL,
                    write_hash BLOB NOT NULL,
                    manage_hash BLOB NOT NULL,
                    next_seq INTEGER NOT NULL DEFAULT 1,
                    touched INTEGER NOT NULL DEFAULT 0,
                    epoch INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE records (
                    log_id BLOB NOT NULL,
                    seq INTEGER NOT NULL,
                    stored_at INTEGER NOT NULL,
                    payload BLOB NOT NULL,
                    PRIMARY KEY(log_id, seq)
                );
                INSERT INTO logs (id, read_hash, write_hash, manage_hash)
                VALUES (x'01', x'02', x'03', x'04');",
            )?;
            Ok(())
        })
        .unwrap();
    drop(vault);
    drop(start(&path).unwrap());
    assert_eq!(version(&path), SERVER_SCHEMA);
    let logs = columns(&path, "logs");
    assert!(!logs.contains(&"epoch".to_owned()), "{logs:?}");
    assert!(logs.contains(&"kind".to_owned()), "{logs:?}");
    assert!(columns(&path, "records").contains(&"digest".to_owned()));
    let mut vault = Vault::open(&path, PASSWORD).unwrap();
    let rows: i64 = vault
        .transaction(|conn| {
            Ok(conn.query_row("SELECT count(*) FROM logs", [], |r| {
                r.get(0)
            })?)
        })
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn a_newer_database_is_refused_and_unchanged() {
    let (_dir, path) = fresh();
    drop(start(&path).unwrap());
    let mut vault = Vault::open(&path, PASSWORD).unwrap();
    vault
        .transaction(|conn| {
            conn.pragma_update(None, "user_version", SERVER_SCHEMA + 1)?;
            conn.execute_batch("DROP TABLE join_requests;")?;
            Ok(())
        })
        .unwrap();
    drop(vault);
    let error = start(&path).err().expect("a newer database opened");
    assert!(error.is::<NewerDatabase>(), "{error:#}");
    assert_eq!(version(&path), SERVER_SCHEMA + 1);
    // no step ran: the dropped table is still gone
    assert!(columns(&path, "join_requests").is_empty());
}

#[test]
fn migrate_twice_is_a_no_op() {
    let (_dir, path) = fresh();
    drop(start(&path).unwrap());
    let before = columns(&path, "logs");
    drop(start(&path).unwrap());
    assert_eq!(version(&path), SERVER_SCHEMA);
    assert_eq!(columns(&path, "logs"), before);
}
