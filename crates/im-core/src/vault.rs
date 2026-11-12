use crate::mls::JsonCodec;
use crate::profile_lock::ProfileLock;
use anyhow::{anyhow, bail, ensure, Context, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use openmls_sqlite_storage::SqliteStorageProvider;
use rand::{rngs::OsRng, RngCore};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"IMKEY001";

pub struct Vault {
    connection: Connection,
    path: PathBuf,
    _lock: Option<ProfileLock>,
}

fn private_file(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

/// The key wrapper does not decrypt with the given password.
#[derive(Debug)]
pub struct WrongPassword;

impl std::fmt::Display for WrongPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unlock failed")
    }
}

impl std::error::Error for WrongPassword {}

fn derive(password: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    ensure!(password.len() <= 1024, "unlock failed");
    let params = Params::new(65536, 3, 1, Some(32))
        .map_err(|_| anyhow!("key derivation configuration failed"))?;
    let algorithm =
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    algorithm
        .hash_password_into(password, salt, key.as_mut())
        .map_err(|_| anyhow!("unlock failed"))?;
    Ok(key)
}

fn keyed_connection(path: &Path, key: &[u8; 32]) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let conn = Connection::open_with_flags(path, flags)?;
    apply_key(&conn, key)?;
    configure_connection(conn)
}

fn read_only_connection(
    path: &Path,
    key: &[u8; 32],
) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let conn = Connection::open_with_flags(path, flags)?;
    apply_key(&conn, key)?;
    let version: String =
        conn.pragma_query_value(None, "cipher_version", |row| row.get(0))?;
    ensure!(!version.is_empty(), "SQLCipher is required");
    conn.execute_batch(
        "PRAGMA cipher_memory_security=ON;
         PRAGMA temp_store=MEMORY;
         PRAGMA trusted_schema=OFF;",
    )?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
    Ok(conn)
}

fn apply_key(conn: &Connection, key: &[u8; 32]) -> Result<()> {
    let mut raw = Zeroizing::new([0u8; 67]);
    raw[..2].copy_from_slice(b"x'");
    hex::encode_to_slice(key, &mut raw[2..66])?;
    raw[66] = b'\'';
    // Both pointers are valid for this synchronous SQLCipher call.
    // SQL text never contains the borrowed key material.
    let status = unsafe {
        rusqlite::ffi::sqlite3_key(
            conn.handle(),
            raw.as_ptr().cast(),
            raw.len() as i32,
        )
    };
    ensure!(status == rusqlite::ffi::SQLITE_OK, "database key failed");
    Ok(())
}

fn configure_connection(conn: Connection) -> Result<Connection> {
    let version: String =
        conn.pragma_query_value(None, "cipher_version", |row| row.get(0))?;
    ensure!(!version.is_empty(), "SQLCipher is required");
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
    conn.execute_batch(
        "PRAGMA cipher_memory_security=ON;
         PRAGMA temp_store=MEMORY;
         PRAGMA foreign_keys=ON;
         PRAGMA trusted_schema=OFF;
         PRAGMA journal_mode=WAL;
         PRAGMA synchronous=FULL;
         PRAGMA secure_delete=ON;",
    )?;
    Ok(conn)
}

/// Decrypts the database key of a profile with its password.
fn unwrap_key(path: &Path, password: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut wrapper = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.join("key.bin"))?;
    let meta = wrapper.metadata()?;
    ensure!(meta.is_file() && meta.len() == 96, "invalid key wrapper");
    ensure!(meta.permissions().mode() & 0o077 == 0, "unsafe key mode");
    let mut header = [0u8; 96];
    wrapper.read_exact(&mut header)?;
    ensure!(&header[..8] == MAGIC, "invalid key wrapper");
    let wrapping = derive(password, &header[8..24])?;
    let cipher = XChaCha20Poly1305::new_from_slice(wrapping.as_ref())
        .map_err(|_| anyhow!("unlock failed"))?;
    Ok(Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(&header[24..48]),
                Payload { msg: &header[48..], aad: &header[..24] },
            )
            .map_err(|_| WrongPassword)?,
    ))
}

impl Vault {
    pub fn create(path: &Path, password: &[u8]) -> Result<Self> {
        ensure!((12..=1024).contains(&password.len()), "invalid password");
        ensure!(!path.try_exists()?, "profile already exists");
        ensure!(
            fs::symlink_metadata(path).is_err(),
            "unsafe profile path"
        );
        let parent = path.parent().context("profile needs a parent")?;
        let parent = fs::canonicalize(parent)?;
        let name = path.file_name().context("profile needs a name")?;
        let destination = parent.join(name);
        let random: [u8; 16] = random_bytes()?;
        let staging =
            parent.join(format!(".im-stage-{}", hex::encode(random)));
        fs::DirBuilder::new().mode(0o700).create(&staging)?;
        let result = Self::create_staged(&staging, password);
        match result {
            Ok(()) => {
                fs::rename(&staging, &destination)?;
                File::open(&parent)?.sync_all()?;
                Self::open(&destination, password)
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                Err(error)
            }
        }
    }

    fn create_staged(path: &Path, password: &[u8]) -> Result<()> {
        let key = Zeroizing::new(random_bytes::<32>()?);
        let mut header = Vec::with_capacity(96);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&random_bytes::<16>()?);
        header.extend_from_slice(&random_bytes::<24>()?);
        let wrapping = derive(password, &header[8..24])?;
        let cipher = XChaCha20Poly1305::new_from_slice(wrapping.as_ref())
            .map_err(|_| anyhow!("key wrapper initialization failed"))?;
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&header[24..48]),
                Payload { msg: key.as_ref(), aad: &header[..24] },
            )
            .map_err(|_| anyhow!("key wrapping failed"))?;
        header.extend_from_slice(&ciphertext);
        let mut wrapper = private_file(&path.join("key.bin"))?;
        wrapper.write_all(&header)?;
        wrapper.sync_all()?;
        drop(private_file(&path.join("vault.db"))?);
        let mut conn = keyed_connection(&path.join("vault.db"), &key)?;
        SqliteStorageProvider::<JsonCodec, _>::new(&mut conn)
            .run_migrations()
            .map_err(|_| anyhow!("MLS storage initialization failed"))?;
        conn.execute_batch(
            "CREATE TABLE im_records (
                k TEXT PRIMARY KEY NOT NULL,
                v BLOB NOT NULL
             );",
        )?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        drop(conn);
        File::open(path.join("vault.db"))?.sync_all()?;
        File::open(path)?.sync_all()?;
        Ok(())
    }

    pub fn open(path: &Path, password: &[u8]) -> Result<Self> {
        Self::open_with(path, password, false)
    }

    /// Opens a profile for reading only. It takes no profile lock, so
    /// it works while another client has the profile open. Writes fail.
    pub fn open_read_only(path: &Path, password: &[u8]) -> Result<Self> {
        Self::open_with(path, password, true)
    }

    fn open_with(
        path: &Path,
        password: &[u8],
        read_only: bool,
    ) -> Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        ensure!(meta.is_dir(), "unsafe profile path");
        ensure!(
            meta.permissions().mode() & 0o077 == 0,
            "unsafe profile mode"
        );
        let path = fs::canonicalize(path)?;
        let lock = if read_only {
            None
        } else {
            Some(ProfileLock::acquire(&path)?)
        };
        let key = unwrap_key(&path, password)?;
        let db = path.join("vault.db");
        let meta = fs::symlink_metadata(&db)?;
        ensure!(meta.is_file(), "unsafe database path");
        ensure!(meta.permissions().mode() & 0o077 == 0, "unsafe DB mode");
        let key: &[u8; 32] = key.as_slice().try_into()?;
        let connection = if read_only {
            read_only_connection(&db, key)?
        } else {
            keyed_connection(&db, key)?
        };
        Ok(Self { connection, path: path.to_path_buf(), _lock: lock })
    }

    /// Checks the profile password again, for an act that needs it.
    /// A bad one gives `WrongPassword`.
    pub fn check_password(&self, password: &[u8]) -> Result<()> {
        unwrap_key(&self.path, password).map(|_| ())
    }

    pub fn transaction<T>(
        &mut self,
        operation: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let tx = self.connection.transaction_with_behavior(
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let result = operation(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn get<T: DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>> {
        record_get(&self.connection, key)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

pub fn record_get<T: DeserializeOwned>(
    conn: &Connection,
    key: &str,
) -> Result<Option<T>> {
    let data: Option<Vec<u8>> = conn
        .query_row("SELECT v FROM im_records WHERE k=?1", [key], |r| {
            r.get(0)
        })
        .optional()?;
    data.map(|bytes| {
        serde_json::from_slice(&Zeroizing::new(bytes))
            .map_err(|_| anyhow!("invalid stored record"))
    })
    .transpose()
}

pub fn record_put<T: Serialize>(
    conn: &Connection,
    key: &str,
    value: &T,
) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(value)?);
    conn.execute(
        "INSERT INTO im_records(k,v) VALUES (?1,?2)
         ON CONFLICT(k) DO UPDATE SET v=excluded.v",
        params![key, bytes.as_slice()],
    )?;
    Ok(())
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| anyhow!("system randomness unavailable"))?;
    Ok(bytes)
}

pub fn harden_process() -> Result<()> {
    let limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // The pointer refers to a live rlimit with the required ABI.
    let result = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) };
    if result != 0 {
        bail!("cannot disable core dumps");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::sync::atomic::{AtomicBool, Ordering};

    static KEY_IN_SQL: AtomicBool = AtomicBool::new(false);
    static SQL_OBSERVED: AtomicBool = AtomicBool::new(false);

    fn observe_sql(event: TraceEvent<'_>) {
        if let TraceEvent::Stmt(_, sql) = event {
            SQL_OBSERVED.store(true, Ordering::SeqCst);
            if sql.contains("424242424242") {
                KEY_IN_SQL.store(true, Ordering::SeqCst);
            }
        }
    }

    const PASSWORD: &[u8] = b"synthetic test password";

    #[test]
    fn read_only_open_works_while_the_profile_is_locked() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        let mut writer = Vault::create(&path, PASSWORD)?;
        writer.transaction(|c| record_put(c, "k", &"v".to_owned()))?;
        assert!(Vault::open(&path, PASSWORD).is_err());
        let reader = Vault::open_read_only(&path, PASSWORD)?;
        assert_eq!(reader.get::<String>("k")?.as_deref(), Some("v"));
        writer.transaction(|c| record_put(c, "k", &"w".to_owned()))?;
        assert_eq!(reader.get::<String>("k")?.as_deref(), Some("w"));
        Ok(())
    }

    #[test]
    fn read_only_open_works_on_a_closed_profile() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        let mut v = Vault::create(&path, PASSWORD)?;
        v.transaction(|c| record_put(c, "k", &"v".to_owned()))?;
        drop(v);
        let reader = Vault::open_read_only(&path, PASSWORD)?;
        assert_eq!(reader.get::<String>("k")?.as_deref(), Some("v"));
        Ok(())
    }

    #[test]
    fn a_read_only_vault_refuses_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        drop(Vault::create(&path, PASSWORD)?);
        let mut reader = Vault::open_read_only(&path, PASSWORD)?;
        let put =
            reader.transaction(|c| record_put(c, "k", &"v".to_owned()));
        assert!(put.is_err());
        Ok(())
    }

    #[test]
    fn a_read_only_open_with_a_bad_password_is_wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p");
        drop(Vault::create(&path, PASSWORD).unwrap());
        let error = Vault::open_read_only(&path, b"another test password")
            .err()
            .unwrap();
        assert!(error.is::<WrongPassword>());
    }

    #[test]
    fn key_setup_never_exposes_raw_key_in_sql_trace() -> Result<()> {
        let conn = Connection::open_in_memory()?;
        KEY_IN_SQL.store(false, Ordering::SeqCst);
        SQL_OBSERVED.store(false, Ordering::SeqCst);
        conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_STMT,
            Some(observe_sql),
        );
        apply_key(&conn, &[0x42; 32])?;
        conn.execute_batch("CREATE TABLE probe (id INTEGER);")?;
        assert!(SQL_OBSERVED.load(Ordering::SeqCst));
        assert!(!KEY_IN_SQL.load(Ordering::SeqCst));
        Ok(())
    }
}
