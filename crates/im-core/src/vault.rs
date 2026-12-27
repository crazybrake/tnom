use crate::mls::JsonCodec;
use crate::profile_lock::{ProfileLock, LOCK_FILE};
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

/// The format version of a vault (a profile, and the vault of `tnomd`):
/// its records and the MLS storage. A vault of before it is version 0.
pub const PROFILE_SCHEMA: u32 = 1;
/// The record that holds the format version.
pub const SCHEMA_KEY: &str = "schema";

/// The vault was made by a newer version; nothing was changed.
#[derive(Debug)]
pub struct NewerProfile;

impl std::fmt::Display for NewerProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "This profile was made by a newer version of tnom. \
             Update the app.",
        )
    }
}

impl std::error::Error for NewerProfile {}

type Step = fn(&Connection) -> Result<()>;

/// Step `n` takes a vault from version `n - 1` to `n`.
const STEPS: [Step; PROFILE_SCHEMA as usize] = [step_1];

/// From a vault of before the version: the MLS storage migrations ran
/// just before it (as at each writable open); nothing more to do.
fn step_1(_: &Connection) -> Result<()> {
    Ok(())
}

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
    quiet_sqlcipher_log(&conn)?;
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
    quiet_sqlcipher_log(&conn)?;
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

// SQLCipher writes its own log to stderr on Linux and to the system log
// on Apple systems. Each failed mlock (a low `ulimit -l`) gives one line,
// and on stderr that text goes over the screen of the terminal client.
// The build flag in .cargo/config.toml removes the default target. This
// setting keeps the log off in a build without that flag; it is global to
// the process, and the first key sets the default target, so it runs
// after `apply_key`, on each connection.
fn quiet_sqlcipher_log(conn: &Connection) -> Result<()> {
    let status: String =
        conn.pragma_update_and_check(None, "cipher_log", "off", |row| {
            row.get(0)
        })?;
    ensure!(status == "0", "SQLCipher log setting failed");
    Ok(())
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

/// The directory holds files, and none of them is of a profile.
#[derive(Debug)]
pub struct NotAProfile;

impl std::fmt::Display for NotAProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "The profile directory holds other files; \
             choose an empty or a new directory",
        )
    }
}

impl std::error::Error for NotAProfile {}

/// Whether `path` holds a profile. An empty directory, or one with only
/// the lock file of a failed open, is a place for a new profile. A
/// directory with one part of a profile is a (damaged) profile, so that
/// nothing makes a new one over it.
pub fn profile_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        // `open` refuses a file and a link and names the reason
        Ok(meta) if !meta.is_dir() => return Ok(true),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    }
    let mut others = false;
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if name == "key.bin" || name == "vault.db" {
            return Ok(true);
        }
        others |= name != LOCK_FILE;
    }
    ensure!(!others, NotAProfile);
    Ok(false)
}

impl Vault {
    pub fn create(path: &Path, password: &[u8]) -> Result<Self> {
        ensure!((12..=1024).contains(&password.len()), "invalid password");
        ensure!(!profile_exists(path)?, "profile already exists");
        let parent = path.parent().context("profile needs a parent")?;
        let parent = fs::canonicalize(parent)?;
        let name = path.file_name().context("profile needs a name")?;
        let destination = parent.join(name);
        let random: [u8; 16] = random_bytes()?;
        let staging =
            parent.join(format!(".im-stage-{}", hex::encode(random)));
        // an empty directory: no other program may use it meanwhile
        let lock = match fs::symlink_metadata(&destination) {
            Ok(_) => Some(ProfileLock::acquire(&destination)?),
            Err(_) => None,
        };
        fs::DirBuilder::new().mode(0o700).create(&staging)?;
        let result = Self::create_staged(&staging, password);
        match result {
            Ok(()) => {
                if lock.is_some() {
                    fs::remove_file(destination.join(LOCK_FILE))?;
                }
                // a directory that is not empty now stops the rename
                if let Err(error) = fs::rename(&staging, &destination) {
                    let _ = fs::remove_dir_all(&staging);
                    return Err(error.into());
                }
                drop(lock);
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
        record_put(&conn, SCHEMA_KEY, &PROFILE_SCHEMA)?;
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
        let mut vault =
            Self { connection, path: path.to_path_buf(), _lock: lock };
        vault.upgrade(read_only)?;
        Ok(vault)
    }

    // Refuses a newer vault before any write. A writable open runs the
    // MLS storage migrations (they keep their own history, and run in
    // their own transactions), then the steps and the new version in one
    // transaction: a failed step leaves the old version, to retry.
    fn upgrade(&mut self, read_only: bool) -> Result<()> {
        let version: u32 =
            record_get(&self.connection, SCHEMA_KEY)?.unwrap_or(0);
        if version > PROFILE_SCHEMA {
            return Err(NewerProfile.into());
        }
        if read_only {
            return Ok(());
        }
        SqliteStorageProvider::<JsonCodec, _>::new(&mut self.connection)
            .run_migrations()
            .map_err(|_| anyhow!("MLS storage migration failed"))?;
        if version < PROFILE_SCHEMA {
            self.transaction(|conn| {
                for step in &STEPS[version as usize..] {
                    step(conn)?;
                }
                record_put(conn, SCHEMA_KEY, &PROFILE_SCHEMA)
            })?;
        }
        Ok(())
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
        let result = match operation(&tx) {
            Ok(result) => result,
            Err(error) => {
                cache::discard(&tx);
                return Err(error);
            }
        };
        if let Err(error) = tx.commit() {
            cache::discard(&self.connection);
            return Err(error.into());
        }
        cache::commit(&self.connection);
        Ok(result)
    }

    /// Several reads of records that no cache holds.
    pub(crate) fn read<T>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        operation(&self.connection)
    }

    /// A record through the cache of decoded records, shared and not
    /// copied; see [`cached_get`].
    pub fn get_shared<T>(
        &self,
        key: &str,
    ) -> Result<Option<std::sync::Arc<T>>>
    where
        T: DeserializeOwned + Clone + Send + Sync + 'static,
    {
        if let Some(value) = cache::shared::<T>(&self.connection, key) {
            return Ok(Some(value));
        }
        self.get_shared_with(key, |_, _| Ok(()))
    }

    /// As [`Vault::get_shared`], with the `fill` of [`cached_get_with`]
    /// on a miss.
    pub fn get_shared_with<T>(
        &self,
        key: &str,
        fill: impl FnOnce(&Connection, &mut T) -> Result<()>,
    ) -> Result<Option<std::sync::Arc<T>>>
    where
        T: DeserializeOwned + Clone + Send + Sync + 'static,
    {
        if let Some(value) = cache::shared::<T>(&self.connection, key) {
            return Ok(Some(value));
        }
        let Some(value) =
            cached_get_with::<T>(&self.connection, key, fill)?
        else {
            return Ok(None);
        };
        Ok(cache::shared::<T>(&self.connection, key)
            .or_else(|| Some(std::sync::Arc::new(value))))
    }

    /// A record through the cache of decoded records; see
    /// [`cached_get`].
    pub fn get_cached<T>(&self, key: &str) -> Result<Option<T>>
    where
        T: DeserializeOwned + Clone + Send + Sync + 'static,
    {
        cached_get(&self.connection, key)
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

    #[cfg(feature = "test-hooks")]
    pub fn record_io(&self, key: &str) -> RecordIo {
        cache::io(&self.connection, key)
    }
}

/// The decodes and the SQL writes of one record.
#[cfg(feature = "test-hooks")]
#[derive(Clone, Copy, Debug, Default)]
pub struct RecordIo {
    pub decodes: usize,
    pub writes: usize,
    /// The saves of the record, each one a full serialization, also
    /// when the bytes did not change.
    pub saves: usize,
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
    #[cfg(feature = "test-hooks")]
    cache::count(conn, key, data.is_some(), false);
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
    #[cfg(feature = "test-hooks")]
    cache::count(conn, key, false, true);
    Ok(())
}

/// Deletes each record whose key starts with `prefix`.
pub fn record_delete_prefix(
    conn: &Connection,
    prefix: &str,
) -> Result<()> {
    conn.execute(
        "DELETE FROM im_records WHERE substr(k, 1, length(?1)) = ?1",
        [prefix],
    )?;
    Ok(())
}

/// The keys of the records whose key starts with `prefix`, in order.
pub fn record_keys(
    conn: &Connection,
    prefix: &str,
) -> Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT k FROM im_records WHERE substr(k, 1, length(?1)) = ?1
         ORDER BY k",
    )?;
    let keys = statement.query_map([prefix], |row| row.get(0))?;
    Ok(keys.collect::<rusqlite::Result<_>>()?)
}

impl Drop for Vault {
    fn drop(&mut self) {
        // No decoded record stays in memory after the vault closes.
        cache::forget(&self.connection);
    }
}

/// Reads a record that is decoded often (the client state) through a
/// cache of its decoded value. One process holds a profile
/// (`profile.lock`) and each write goes through [`cached_put`], so the
/// cache holds what the database holds: a write in a transaction shows
/// to the reads of that transaction, and it becomes the cached value
/// only after the commit.
pub fn cached_get<T>(conn: &Connection, key: &str) -> Result<Option<T>>
where
    T: DeserializeOwned + Clone + Send + Sync + 'static,
{
    if let Some(value) = cache::get::<T>(conn, key) {
        return Ok(Some(value));
    }
    let value: Option<T> = record_get(conn, key)?;
    if let Some(value) = &value {
        cache::keep(conn, key, value.clone(), None);
    }
    Ok(value)
}

/// As [`cached_get`], but on a miss `fill` completes the decoded value
/// (with the records that it does not hold) before the cache keeps it.
pub fn cached_get_with<T>(
    conn: &Connection,
    key: &str,
    fill: impl FnOnce(&Connection, &mut T) -> Result<()>,
) -> Result<Option<T>>
where
    T: DeserializeOwned + Clone + Send + Sync + 'static,
{
    if let Some(value) = cache::get::<T>(conn, key) {
        return Ok(Some(value));
    }
    let Some(mut value) = record_get::<T>(conn, key)? else {
        return Ok(None);
    };
    fill(conn, &mut value)?;
    cache::keep(conn, key, value.clone(), None);
    Ok(Some(value))
}

/// The cached value of a record, with no read of the database.
pub fn cached_peek<T: Clone + 'static>(
    conn: &Connection,
    key: &str,
) -> Option<T> {
    cache::get::<T>(conn, key)
}

/// Writes a record of [`cached_get`]. `bytes` is its JSON form; a value
/// with the same bytes as the current one is not written again, but it
/// becomes the cached value, since its JSON can leave fields out.
pub fn cached_put<T>(
    conn: &Connection,
    key: &str,
    value: &T,
    bytes: &[u8],
) -> Result<()>
where
    T: Serialize + Clone + Send + Sync + 'static,
{
    #[cfg(feature = "test-hooks")]
    cache::count_save(conn, key);
    let bytes = std::sync::Arc::new(Zeroizing::new(bytes.to_vec()));
    if cache::same_bytes(conn, key, &bytes) {
        cache::stage(conn, key, value.clone(), bytes);
        return Ok(());
    }
    conn.execute(
        "INSERT INTO im_records(k,v) VALUES (?1,?2)
         ON CONFLICT(k) DO UPDATE SET v=excluded.v",
        params![key, bytes.as_slice()],
    )?;
    #[cfg(feature = "test-hooks")]
    cache::count(conn, key, false, true);
    cache::stage(conn, key, value.clone(), bytes);
    Ok(())
}

mod cache {
    use rusqlite::Connection;
    use std::any::Any;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use zeroize::Zeroizing;

    /// A decoded value and, after a write, the bytes that went to the
    /// database, to tell an unchanged write with a plain compare.
    type Value =
        (Arc<dyn Any + Send + Sync>, Option<Arc<Zeroizing<Vec<u8>>>>);

    /// The records of each open vault, by the path of its database.
    #[derive(Default)]
    struct Entry {
        committed: Option<Value>,
        /// A write of the running transaction.
        pending: Option<Value>,
        #[cfg(feature = "test-hooks")]
        io: super::RecordIo,
    }

    static ENTRIES: Mutex<Option<HashMap<(String, String), Entry>>> =
        Mutex::new(None);

    fn with<T>(
        conn: &Connection,
        key: &str,
        f: impl FnOnce(&mut Entry) -> T,
    ) -> Option<T> {
        let path = path(conn)?;
        let mut entries =
            ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
        let entries = entries.get_or_insert_with(HashMap::new);
        let entry = entries.entry((path, key.to_owned())).or_default();
        Some(f(entry))
    }

    fn path(conn: &Connection) -> Option<String> {
        conn.path().filter(|path| !path.is_empty()).map(str::to_owned)
    }

    pub(super) fn get<T: Clone + 'static>(
        conn: &Connection,
        key: &str,
    ) -> Option<T> {
        with(conn, key, |entry| {
            let (value, _) =
                entry.pending.as_ref().or(entry.committed.as_ref())?;
            value.downcast_ref::<T>().cloned()
        })
        .flatten()
    }

    pub(super) fn shared<T: Send + Sync + 'static>(
        conn: &Connection,
        key: &str,
    ) -> Option<Arc<T>> {
        with(conn, key, |entry| {
            let (value, _) =
                entry.pending.as_ref().or(entry.committed.as_ref())?;
            value.clone().downcast::<T>().ok()
        })
        .flatten()
    }

    pub(super) fn keep<T: Send + Sync + 'static>(
        conn: &Connection,
        key: &str,
        value: T,
        bytes: Option<Arc<Zeroizing<Vec<u8>>>>,
    ) {
        with(conn, key, |entry| {
            if entry.pending.is_none() {
                entry.committed = Some((Arc::new(value), bytes));
            }
        });
    }

    pub(super) fn same_bytes(
        conn: &Connection,
        key: &str,
        bytes: &[u8],
    ) -> bool {
        with(conn, key, |entry| {
            entry
                .pending
                .as_ref()
                .or(entry.committed.as_ref())
                .and_then(|(_, kept)| kept.as_ref())
                .is_some_and(|kept| kept.as_slice() == bytes)
        })
        .unwrap_or(false)
    }

    pub(super) fn stage<T: Send + Sync + 'static>(
        conn: &Connection,
        key: &str,
        value: T,
        bytes: Arc<Zeroizing<Vec<u8>>>,
    ) {
        with(conn, key, |entry| {
            entry.pending = Some((Arc::new(value), Some(bytes)));
        });
    }

    fn each(conn: &Connection, f: impl Fn(&mut Entry)) {
        let Some(path) = path(conn) else {
            return;
        };
        let mut entries =
            ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entries) = entries.as_mut() else {
            return;
        };
        entries
            .iter_mut()
            .filter(|((p, _), _)| *p == path)
            .for_each(|(_, entry)| f(entry));
    }

    pub(super) fn commit(conn: &Connection) {
        each(conn, |entry| {
            if let Some(pending) = entry.pending.take() {
                entry.committed = Some(pending);
            }
        });
    }

    pub(super) fn discard(conn: &Connection) {
        each(conn, |entry| {
            entry.pending = None;
        });
    }

    pub(super) fn forget(conn: &Connection) {
        let Some(path) = path(conn) else {
            return;
        };
        let mut entries =
            ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entries) = entries.as_mut() {
            entries.retain(|(p, _), _| *p != path);
        }
    }

    #[cfg(test)]
    pub(super) fn held(path: &str, key: &str) -> bool {
        let entries = ENTRIES.lock().unwrap_or_else(|e| e.into_inner());
        entries.as_ref().is_some_and(|entries| {
            entries
                .get(&(path.to_owned(), key.to_owned()))
                .is_some_and(|entry| entry.committed.is_some())
        })
    }

    #[cfg(feature = "test-hooks")]
    pub(super) fn count(
        conn: &Connection,
        key: &str,
        decode: bool,
        write: bool,
    ) {
        with(conn, key, |entry| {
            entry.io.decodes += usize::from(decode);
            entry.io.writes += usize::from(write);
        });
    }

    #[cfg(feature = "test-hooks")]
    pub(super) fn count_save(conn: &Connection, key: &str) {
        with(conn, key, |entry| entry.io.saves += 1);
    }

    #[cfg(feature = "test-hooks")]
    pub(super) fn io(conn: &Connection, key: &str) -> super::RecordIo {
        with(conn, key, |entry| entry.io).unwrap_or_default()
    }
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

    fn schema_of(path: &Path) -> Option<u32> {
        let mut vault = Vault::open_read_only(path, PASSWORD).unwrap();
        vault.transaction(|conn| record_get(conn, SCHEMA_KEY)).unwrap()
    }

    // A profile of before the version: no record of it.
    fn unversioned(path: &Path) {
        let mut vault = Vault::create(path, PASSWORD).unwrap();
        vault
            .transaction(|conn| {
                conn.execute(
                    "DELETE FROM im_records WHERE k = ?1",
                    [SCHEMA_KEY],
                )?;
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn an_empty_directory_is_a_place_for_a_new_profile() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        assert!(!profile_exists(&path).unwrap());
        fs::create_dir(&path).unwrap();
        assert!(!profile_exists(&path).unwrap());
        // the lock that a failed open of an older build left there
        fs::write(path.join("profile.lock"), b"").unwrap();
        assert!(!profile_exists(&path).unwrap());
        drop(Vault::create(&path, PASSWORD).unwrap());
        assert!(profile_exists(&path).unwrap());
        drop(Vault::open(&path, PASSWORD).unwrap());
        assert!(Vault::create(&path, PASSWORD).is_err());
    }

    #[test]
    fn a_directory_with_other_files_is_no_profile_and_stays() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("notes.txt"), b"mine").unwrap();
        let error = profile_exists(&path).unwrap_err();
        assert!(error.is::<NotAProfile>());
        let error = Vault::create(&path, PASSWORD).err().unwrap();
        assert!(error.is::<NotAProfile>());
        let names: Vec<_> = fs::read_dir(&path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["notes.txt"]);
        // a damaged profile is a profile: it is never made again
        fs::write(path.join("vault.db"), b"").unwrap();
        assert!(profile_exists(&path).unwrap());
    }

    #[test]
    fn a_new_profile_has_the_current_version() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        drop(Vault::create(&path, PASSWORD).unwrap());
        assert_eq!(schema_of(&path), Some(PROFILE_SCHEMA));
    }

    #[test]
    fn a_profile_with_no_version_steps_to_one() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        unversioned(&path);
        assert_eq!(schema_of(&path), None);
        drop(Vault::open(&path, PASSWORD).unwrap());
        assert_eq!(schema_of(&path), Some(1));
    }

    #[test]
    fn a_newer_profile_is_refused_and_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        let mut vault = Vault::create(&path, PASSWORD).unwrap();
        vault
            .transaction(|conn| {
                record_put(conn, SCHEMA_KEY, &(PROFILE_SCHEMA + 1))
            })
            .unwrap();
        drop(vault);
        let before = fs::read(path.join("vault.db")).unwrap();
        let error = Vault::open(&path, PASSWORD).err().expect("it opened");
        assert!(error.is::<NewerProfile>(), "{error:#}");
        assert!(Vault::open_read_only(&path, PASSWORD)
            .err()
            .is_some_and(|error| error.is::<NewerProfile>()));
        assert_eq!(fs::read(path.join("vault.db")).unwrap(), before);
    }

    #[test]
    fn a_read_only_open_does_not_migrate() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("p");
        unversioned(&path);
        drop(Vault::open_read_only(&path, PASSWORD).unwrap());
        assert_eq!(schema_of(&path), None);
    }

    fn put(conn: &Connection, value: &str) -> Result<()> {
        let bytes = serde_json::to_vec(value)?;
        cached_put(conn, "c", &value.to_owned(), &bytes)
    }

    #[test]
    fn a_cached_write_shows_in_its_transaction_and_after_the_commit(
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut vault = Vault::create(&dir.path().join("p"), PASSWORD)?;
        vault.transaction(|c| put(c, "one"))?;
        let seen = vault.transaction(|c| {
            put(c, "two")?;
            cached_get::<String>(c, "c")
        })?;
        assert_eq!(seen.as_deref(), Some("two"));
        assert_eq!(
            vault.get_cached::<String>("c")?.as_deref(),
            Some("two")
        );
        assert_eq!(vault.get::<String>("c")?.as_deref(), Some("two"));
        Ok(())
    }

    #[test]
    fn a_rolled_back_write_leaves_the_cache_as_it_was() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut vault = Vault::create(&dir.path().join("p"), PASSWORD)?;
        vault.transaction(|c| put(c, "one"))?;
        let failed = vault.transaction(|c| {
            put(c, "two")?;
            Err::<(), _>(anyhow!("stop"))
        });
        assert!(failed.is_err());
        assert_eq!(
            vault.get_cached::<String>("c")?.as_deref(),
            Some("one")
        );
        assert_eq!(vault.get::<String>("c")?.as_deref(), Some("one"));
        Ok(())
    }

    // A value whose JSON leaves out one field, as the client state
    // leaves out the history of its chats.
    #[derive(Clone, serde::Serialize, serde::Deserialize)]
    struct Partial {
        shown: u8,
        #[serde(skip)]
        hidden: u8,
    }

    fn put_partial(conn: &Connection, hidden: u8) -> Result<()> {
        let value = Partial { shown: 1, hidden };
        let bytes = serde_json::to_vec(&value)?;
        cached_put(conn, "p", &value, &bytes)
    }

    #[test]
    fn a_put_with_the_same_bytes_keeps_the_new_value() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut vault = Vault::create(&dir.path().join("p"), PASSWORD)?;
        vault.transaction(|c| put_partial(c, 1))?;
        vault.transaction(|c| put_partial(c, 2))?;
        let seen = vault.get_cached::<Partial>("p")?.map(|p| p.hidden);
        assert_eq!(seen, Some(2));
        Ok(())
    }

    #[test]
    fn cached_get_with_fills_only_on_a_miss() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        let mut vault = Vault::create(&path, PASSWORD)?;
        vault.transaction(|c| {
            record_put(c, "f", &Partial { shown: 1, hidden: 0 })
        })?;
        let calls = std::cell::Cell::new(0);
        for _ in 0..2 {
            let got = vault.transaction(|c| {
                cached_get_with::<Partial>(c, "f", |_, value| {
                    calls.set(calls.get() + 1);
                    value.hidden = 7;
                    Ok(())
                })
            })?;
            assert_eq!(got.map(|p| p.hidden), Some(7));
        }
        assert_eq!(calls.get(), 1);
        Ok(())
    }

    #[test]
    fn a_closed_vault_keeps_no_decoded_record() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("p");
        let mut vault = Vault::create(&path, PASSWORD)?;
        vault.transaction(|c| put(c, "one"))?;
        let db = vault.connection.path().unwrap_or_default().to_owned();
        assert!(cache::held(&db, "c"));
        drop(vault);
        assert!(!cache::held(&db, "c"));
        Ok(())
    }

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

    const QUIET_CHILD: &str = "TNOM_TEST_SQLCIPHER_QUIET_CHILD";

    // A process with no locked memory makes each mlock of SQLCipher fail.
    // SQLCipher writes each failure to stderr unless its log is off, and
    // that text goes over the screen of the terminal client.
    #[test]
    fn sqlcipher_writes_nothing_to_stderr() {
        if std::env::var_os(QUIET_CHILD).is_some() {
            let limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            // The struct is valid for the call; it changes only this process.
            assert_eq!(
                unsafe { libc::setrlimit(libc::RLIMIT_MEMLOCK, &limit) },
                0
            );
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("profile");
            drop(Vault::create(&path, PASSWORD).unwrap());
            let mut vault = Vault::open(&path, PASSWORD).unwrap();
            vault
                .transaction(|conn| record_put(conn, "quiet", &7u32))
                .unwrap();
            drop(vault);
            drop(Vault::open_read_only(&path, PASSWORD).unwrap());
            return;
        }
        let output =
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "vault::tests::sqlcipher_writes_nothing_to_stderr",
                    "--test-threads=1",
                    "--nocapture",
                ])
                .env(QUIET_CHILD, "1")
                .output()
                .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "child failed: {stderr}");
        assert!(
            !stderr.contains("sqlcipher"),
            "SQLCipher wrote to stderr: {}",
            stderr.lines().next().unwrap_or_default()
        );
    }
}
