//! Storage for access: registrations, rights, token keys, spent sets,
//! and daily counters. The wire operations come later.

// Task 4 adds the callers of these helpers.
#![allow(dead_code)]

use anyhow::{anyhow, Result};
use im_token::{IssuerKey, KeyId};
use rand::rngs::OsRng;
use rusqlite::{params, Connection, OptionalExtension};

pub const DAY: u64 = 24 * 60 * 60;

/// The settings of the gateway, the same for each person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSettings {
    /// Live chat budget of a registration.
    pub chat_budget: u32,
    /// Invitations at the start of a registration.
    pub invite_start: u32,
    /// Seconds to refill one invitation.
    pub invite_refill: u64,
    /// The most invitations a registration holds.
    pub invite_max: u32,
    /// Seconds before the first invitation of an invited person.
    pub invite_delay: u64,
    /// New registrations for each day.
    pub daily_registrations: u32,
    /// Tokens in one batch.
    pub batch_size: u32,
    /// Seconds of one token key period.
    pub key_period: u64,
}

impl Default for AccessSettings {
    fn default() -> Self {
        Self {
            chat_budget: 1000,
            invite_start: 3,
            invite_refill: 7 * DAY,
            invite_max: 20,
            invite_delay: 7 * DAY,
            daily_registrations: 200,
            batch_size: 50,
            key_period: 30 * DAY,
        }
    }
}

pub(crate) fn create_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS token_keys (
            id BLOB PRIMARY KEY NOT NULL,
            secret BLOB NOT NULL,
            starts_at INTEGER NOT NULL,
            ends_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS spent (
            key_id BLOB NOT NULL,
            spent_id BLOB NOT NULL,
            PRIMARY KEY(key_id, spent_id)
        );
        CREATE TABLE IF NOT EXISTS rights (
            hash BLOB PRIMARY KEY NOT NULL,
            kind TEXT NOT NULL CHECK (kind IN ('voucher', 'invite')),
            spent INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS registrations (
            hash BLOB PRIMARY KEY NOT NULL,
            created_at INTEGER NOT NULL,
            chat_issued INTEGER NOT NULL DEFAULT 0,
            invite_balance INTEGER NOT NULL,
            invite_refill_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS daily (
            day INTEGER PRIMARY KEY NOT NULL,
            registrations INTEGER NOT NULL DEFAULT 0,
            issued_chat INTEGER NOT NULL DEFAULT 0,
            issued_invite INTEGER NOT NULL DEFAULT 0,
            spent_chat INTEGER NOT NULL DEFAULT 0,
            spent_invite INTEGER NOT NULL DEFAULT 0,
            refunds INTEGER NOT NULL DEFAULT 0,
            quota_refusals INTEGER NOT NULL DEFAULT 0
        );",
    )?;
    Ok(())
}

/// The state of a token key at a time.
pub enum KeyState {
    /// The key issues and verifies.
    Current(IssuerKey),
    /// The key only verifies, for one more period.
    Old(IssuerKey),
    /// The key is out of its validity.
    Expired,
    /// The server has no such key.
    Unknown,
}

fn load(secret: &[u8]) -> Result<IssuerKey> {
    IssuerKey::from_bytes(secret)
        .map_err(|_| anyhow!("stored token key is invalid"))
}

/// Returns the current key. A key turns over at its `ends_at`: then
/// a new key starts. A key that is two periods past its end leaves,
/// with its spent set.
pub(crate) fn current_key(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
) -> Result<IssuerKey> {
    let stored: Option<Vec<u8>> = conn
        .query_row(
            "SELECT secret FROM token_keys
             WHERE starts_at <= ?1 AND ?1 < ends_at",
            [now as i64],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(secret) = stored {
        return load(&secret);
    }
    let cutoff = now.saturating_sub(2 * settings.key_period) as i64;
    conn.execute(
        "DELETE FROM spent WHERE key_id IN
         (SELECT id FROM token_keys WHERE ends_at <= ?1)",
        [cutoff],
    )?;
    conn.execute("DELETE FROM token_keys WHERE ends_at <= ?1", [cutoff])?;
    let key = IssuerKey::generate(&mut OsRng);
    conn.execute(
        "INSERT INTO token_keys (id, secret, starts_at, ends_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            key.id().0.as_slice(),
            key.to_bytes().as_slice(),
            now as i64,
            (now + settings.key_period) as i64
        ],
    )?;
    Ok(key)
}

/// Finds the key of a token. An old key verifies for one more period.
pub(crate) fn key_state(
    conn: &Connection,
    settings: &AccessSettings,
    id: &KeyId,
    now: u64,
) -> Result<KeyState> {
    let row: Option<(Vec<u8>, i64, i64)> = conn
        .query_row(
            "SELECT secret, starts_at, ends_at FROM token_keys
             WHERE id = ?1",
            [id.0.as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((secret, starts, ends)) = row else {
        return Ok(KeyState::Unknown);
    };
    let (starts, ends) = (starts as u64, ends as u64);
    Ok(if now < starts {
        KeyState::Unknown
    } else if now < ends {
        KeyState::Current(load(&secret)?)
    } else if now < ends + settings.key_period {
        KeyState::Old(load(&secret)?)
    } else {
        KeyState::Expired
    })
}

/// Records a spent token under the key that verified it. Returns
/// false, and changes nothing, if it was spent before.
pub(crate) fn spend(
    conn: &Connection,
    key: &KeyId,
    spent_id: &[u8; 32],
) -> Result<bool> {
    let rows = conn.execute(
        "INSERT OR IGNORE INTO spent (key_id, spent_id)
         VALUES (?1, ?2)",
        params![key.0.as_slice(), spent_id.as_slice()],
    )?;
    Ok(rows == 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RightKind {
    Voucher,
    Invite,
}

impl RightKind {
    fn name(self) -> &'static str {
        match self {
            Self::Voucher => "voucher",
            Self::Invite => "invite",
        }
    }
}

pub(crate) fn add_right(
    conn: &Connection,
    hash: &[u8; 32],
    kind: RightKind,
) -> Result<()> {
    conn.execute(
        "INSERT INTO rights (hash, kind) VALUES (?1, ?2)",
        params![hash.as_slice(), kind.name()],
    )?;
    Ok(())
}

/// Uses a right once. Returns its kind, or none if it is unknown or
/// used. A used right changes nothing.
pub(crate) fn use_right(
    conn: &Connection,
    hash: &[u8; 32],
) -> Result<Option<RightKind>> {
    let kind: Option<String> = conn
        .query_row(
            "UPDATE rights SET spent = 1
             WHERE hash = ?1 AND spent = 0 RETURNING kind",
            [hash.as_slice()],
            |row| row.get(0),
        )
        .optional()?;
    Ok(kind.map(|kind| match kind.as_str() {
        "voucher" => RightKind::Voucher,
        _ => RightKind::Invite,
    }))
}

/// A stored registration.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Registration {
    pub created_at: u64,
    pub chat_issued: u32,
    pub invite_balance: u32,
    pub invite_refill_at: u64,
}

/// Adds a registration under the hash of its secret. The first
/// invitation refills at `first_refill`.
pub(crate) fn add_registration(
    conn: &Connection,
    hash: &[u8; 32],
    now: u64,
    settings: &AccessSettings,
    first_refill: u64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO registrations
         (hash, created_at, invite_balance, invite_refill_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            hash.as_slice(),
            now as i64,
            settings.invite_start,
            first_refill as i64
        ],
    )?;
    Ok(())
}

pub(crate) fn registration(
    conn: &Connection,
    hash: &[u8; 32],
) -> Result<Option<Registration>> {
    Ok(conn
        .query_row(
            "SELECT created_at, chat_issued, invite_balance,
                    invite_refill_at
             FROM registrations WHERE hash = ?1",
            [hash.as_slice()],
            |row| {
                Ok(Registration {
                    created_at: row.get::<_, i64>(0)? as u64,
                    chat_issued: row.get(1)?,
                    invite_balance: row.get(2)?,
                    invite_refill_at: row.get::<_, i64>(3)? as u64,
                })
            },
        )
        .optional()?)
}

/// A counter of statistics. It holds no per-person data.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Counter {
    Registrations,
    IssuedChat,
    IssuedInvite,
    SpentChat,
    SpentInvite,
    Refunds,
    QuotaRefusals,
}

impl Counter {
    fn column(self) -> &'static str {
        match self {
            Self::Registrations => "registrations",
            Self::IssuedChat => "issued_chat",
            Self::IssuedInvite => "issued_invite",
            Self::SpentChat => "spent_chat",
            Self::SpentInvite => "spent_invite",
            Self::Refunds => "refunds",
            Self::QuotaRefusals => "quota_refusals",
        }
    }
}

fn day_of(now: u64) -> i64 {
    (now / DAY) as i64
}

/// Adds to a counter of the day of `now`.
pub(crate) fn count(
    conn: &Connection,
    now: u64,
    counter: Counter,
    by: u32,
) -> Result<()> {
    let column = counter.column();
    conn.execute(
        &format!(
            "INSERT INTO daily (day, {column}) VALUES (?1, ?2)
             ON CONFLICT(day) DO UPDATE SET {column} = {column} + ?2"
        ),
        params![day_of(now), by],
    )?;
    Ok(())
}

/// A counter of the day of `now`; zero on a new day.
pub(crate) fn counted(
    conn: &Connection,
    now: u64,
    counter: Counter,
) -> Result<u32> {
    let column = counter.column();
    Ok(conn
        .query_row(
            &format!("SELECT {column} FROM daily WHERE day = ?1"),
            [day_of(now)],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_tables(&conn).unwrap();
        conn
    }

    fn short() -> AccessSettings {
        AccessSettings { key_period: 100, ..Default::default() }
    }

    fn id_of(key: &IssuerKey) -> KeyId {
        key.id()
    }

    #[test]
    fn a_key_turns_over_at_its_end() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, 0).unwrap());
        let same = id_of(&current_key(&conn, &s, 99).unwrap());
        assert_eq!(a, same);
        let b = id_of(&current_key(&conn, &s, 100).unwrap());
        assert_ne!(a, b);
        let ends: i64 = conn
            .query_row(
                "SELECT ends_at FROM token_keys WHERE id = ?1",
                [a.0.as_slice()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(ends, 100);
    }

    #[test]
    fn an_old_key_verifies_one_more_period() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, 0).unwrap());
        let _ = current_key(&conn, &s, 100).unwrap();
        let at = |now| key_state(&conn, &s, &a, now).unwrap();
        assert!(matches!(at(50), KeyState::Current(_)));
        assert!(matches!(at(100), KeyState::Old(_)));
        assert!(matches!(at(199), KeyState::Old(_)));
        assert!(matches!(at(200), KeyState::Expired));
        let other = IssuerKey::generate(&mut OsRng).id();
        assert!(matches!(
            key_state(&conn, &s, &other, 50).unwrap(),
            KeyState::Unknown
        ));
    }

    #[test]
    fn the_stored_secret_is_the_issuer_key() {
        let (conn, s) = (db(), short());
        let key = current_key(&conn, &s, 0).unwrap();
        let KeyState::Current(back) =
            key_state(&conn, &s, &key.id(), 1).unwrap()
        else {
            panic!("current key expected");
        };
        assert_eq!(*back.to_bytes(), *key.to_bytes());
    }

    #[test]
    fn a_key_leaves_with_its_spent_set() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, 0).unwrap());
        assert!(spend(&conn, &a, &[1; 32]).unwrap());
        let _ = current_key(&conn, &s, 100).unwrap();
        let _ = current_key(&conn, &s, 200).unwrap();
        let rows: i64 = conn
            .query_row("SELECT count(*) FROM spent", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "second key is still valid at 200");
        let _ = current_key(&conn, &s, 300).unwrap();
        let rows: i64 = conn
            .query_row("SELECT count(*) FROM spent", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn a_spend_is_recorded_per_key() {
        let conn = db();
        let (a, b) = (KeyId([1; 32]), KeyId([2; 32]));
        assert!(spend(&conn, &a, &[7; 32]).unwrap());
        assert!(!spend(&conn, &a, &[7; 32]).unwrap());
        assert!(spend(&conn, &b, &[7; 32]).unwrap());
    }

    #[test]
    fn a_right_is_used_once() {
        let conn = db();
        add_right(&conn, &[3; 32], RightKind::Invite).unwrap();
        assert_eq!(
            use_right(&conn, &[3; 32]).unwrap(),
            Some(RightKind::Invite)
        );
        assert_eq!(use_right(&conn, &[3; 32]).unwrap(), None);
        assert_eq!(use_right(&conn, &[4; 32]).unwrap(), None);
    }

    #[test]
    fn a_registration_starts_with_the_settings() {
        let conn = db();
        let s = AccessSettings::default();
        add_registration(&conn, &[5; 32], 10, &s, 10 + s.invite_delay)
            .unwrap();
        assert_eq!(
            registration(&conn, &[5; 32]).unwrap(),
            Some(Registration {
                created_at: 10,
                chat_issued: 0,
                invite_balance: 3,
                invite_refill_at: 10 + 7 * DAY,
            })
        );
        assert_eq!(registration(&conn, &[6; 32]).unwrap(), None);
    }

    #[test]
    fn counters_reset_on_a_new_day() {
        let conn = db();
        count(&conn, 5, Counter::Registrations, 1).unwrap();
        count(&conn, 6, Counter::Registrations, 2).unwrap();
        let c = |now| counted(&conn, now, Counter::Registrations);
        assert_eq!(c(7).unwrap(), 3);
        assert_eq!(c(DAY + 1).unwrap(), 0);
    }

    #[test]
    fn settings_have_the_defaults() {
        let s = AccessSettings::default();
        assert_eq!(s.chat_budget, 1000);
        assert_eq!(s.invite_start, 3);
        assert_eq!(s.invite_refill, 7 * DAY);
        assert_eq!(s.invite_max, 20);
        assert_eq!(s.invite_delay, 7 * DAY);
        assert_eq!(s.daily_registrations, 200);
        assert_eq!(s.batch_size, 50);
        assert_eq!(s.key_period, 30 * DAY);
    }
}
