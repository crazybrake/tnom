//! Access: registrations, rights, token keys, spent sets, daily
//! counters, and the operations of access.

use crate::{hash, refuse, reject};
use anyhow::{anyhow, Result};
use im_token::{IssuerKey, KeyId};
use im_wire::{
    key_list_message, AccessToken, Blinded, Blob, Code, Evaluated, Fixed,
    Hash, ListedKey, Proof, Reply, SignedKeyList, Token, TokenKind,
};
use rand::rngs::OsRng;
use rusqlite::{params, Connection, OptionalExtension};
use rustls::{
    crypto::ring::sign::any_ecdsa_type,
    pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer},
    SignatureScheme,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const DAY: u64 = 24 * 60 * 60;
/// The most days that a period or a delay may have.
pub const MAX_DAYS: u64 = 3650;
/// The most tokens in one batch. An exchange of this size, with the
/// tokens, is about 130 KiB of JSON, below the frame limit.
pub const MAX_BATCH: u32 = 500;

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

impl AccessSettings {
    /// Checks that the settings can work together.
    pub fn validate(&self) -> Result<(), &'static str> {
        let counts = [
            self.chat_budget,
            self.invite_start,
            self.invite_max,
            self.daily_registrations,
            self.batch_size,
        ];
        if counts.contains(&0)
            || self.invite_refill == 0
            || self.key_period == 0
        {
            return Err("Each count, the refill period, and the key \
                        period must be greater than 0; the invitation \
                        delay may be 0");
        }
        let most = MAX_DAYS * DAY;
        if self.invite_refill > most
            || self.invite_delay > most
            || self.key_period > most
        {
            return Err("Each period and delay must be at most 3650 \
                        days");
        }
        if self.batch_size > MAX_BATCH {
            return Err("The token batch must be at most 500");
        }
        if self.chat_budget < self.batch_size {
            return Err(
                "The chat budget must be at least the token batch",
            );
        }
        if self.invite_start > self.invite_max {
            return Err("The invitations at the start must not exceed \
                        the most invitations");
        }
        Ok(())
    }
}

pub(crate) fn create_tables(conn: &Connection) -> Result<()> {
    // Keys from before the kinds never issued a token: no operation
    // used them. Such a table goes, and new keys start.
    let old: i64 = conn.query_row(
        "SELECT count(*) FROM pragma_table_info('token_keys')
         WHERE name = 'id' AND NOT EXISTS (SELECT 1 FROM
         pragma_table_info('token_keys') WHERE name = 'kind')",
        [],
        |row| row.get(0),
    )?;
    if old > 0 {
        conn.execute_batch(
            "DROP TABLE token_keys; DROP TABLE IF EXISTS spent;",
        )?;
    }
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS token_keys (
            id BLOB PRIMARY KEY NOT NULL,
            kind TEXT NOT NULL CHECK (kind IN ('chat', 'invite')),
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
            spent INTEGER NOT NULL DEFAULT 0,
            expires_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS registrations (
            hash BLOB PRIMARY KEY NOT NULL,
            created_at INTEGER NOT NULL,
            chat_issued INTEGER NOT NULL DEFAULT 0,
            invite_balance INTEGER NOT NULL,
            invite_refill_at INTEGER NOT NULL,
            delay_until INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS key_list (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            counter INTEGER NOT NULL,
            keys BLOB NOT NULL,
            signature BLOB NOT NULL
        );
        CREATE TABLE IF NOT EXISTS daily (
            day INTEGER PRIMARY KEY NOT NULL,
            registrations INTEGER NOT NULL DEFAULT 0,
            issued_chat INTEGER NOT NULL DEFAULT 0,
            issued_invite INTEGER NOT NULL DEFAULT 0,
            spent_chat INTEGER NOT NULL DEFAULT 0,
            spent_invite INTEGER NOT NULL DEFAULT 0,
            refunds INTEGER NOT NULL DEFAULT 0,
            quota_refusals INTEGER NOT NULL DEFAULT 0,
            exchanged INTEGER NOT NULL DEFAULT 0,
            new_logs INTEGER NOT NULL DEFAULT 0,
            appends INTEGER NOT NULL DEFAULT 0
        );",
    )?;
    // A table from before the exchange counter
    let exchanged: i64 = conn.query_row(
        "SELECT count(*) FROM pragma_table_info('daily')
         WHERE name = 'exchanged'",
        [],
        |row| row.get(0),
    )?;
    if exchanged == 0 {
        conn.execute_batch(
            "ALTER TABLE daily ADD COLUMN exchanged INTEGER
             NOT NULL DEFAULT 0;",
        )?;
    }
    // A table from before the delay column: each old registration is
    // not in a delay.
    let delay: i64 = conn.query_row(
        "SELECT count(*) FROM pragma_table_info('registrations')
         WHERE name = 'delay_until'",
        [],
        |row| row.get(0),
    )?;
    if delay == 0 {
        conn.execute_batch(
            "ALTER TABLE registrations ADD COLUMN delay_until INTEGER
             NOT NULL DEFAULT 0;",
        )?;
    }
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
    /// The key is of the other kind.
    OtherKind,
}

fn kind_name(kind: TokenKind) -> &'static str {
    match kind {
        TokenKind::Chat => "chat",
        TokenKind::Invite => "invite",
    }
}

fn load(secret: &[u8]) -> Result<IssuerKey> {
    IssuerKey::from_bytes(secret)
        .map_err(|_| anyhow!("stored token key is invalid"))
}

/// Returns the current key of a kind. A key turns over at its
/// `ends_at`: then a new key starts. A key that is two periods past
/// its end leaves, with its spent set. A turnover writes, so the
/// caller must run this inside its transaction.
pub(crate) fn current_key(
    conn: &Connection,
    settings: &AccessSettings,
    kind: TokenKind,
    now: u64,
) -> Result<IssuerKey> {
    let stored: Option<Zeroizing<Vec<u8>>> = conn
        .query_row(
            "SELECT secret FROM token_keys
             WHERE kind = ?2 AND starts_at <= ?1 AND ?1 < ends_at
             ORDER BY starts_at DESC",
            params![now as i64, kind_name(kind)],
            |row| row.get(0).map(Zeroizing::new),
        )
        .optional()?;
    if let Some(secret) = stored {
        return load(&secret);
    }
    // A clock that stepped back: the newest key starts in the future.
    // It stays the only key of its kind.
    let ahead: Option<Zeroizing<Vec<u8>>> = conn
        .query_row(
            "SELECT secret FROM token_keys
             WHERE kind = ?2 AND starts_at > ?1
             ORDER BY starts_at DESC",
            params![now as i64, kind_name(kind)],
            |row| row.get(0).map(Zeroizing::new),
        )
        .optional()?;
    if let Some(secret) = ahead {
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
        "INSERT INTO token_keys (id, kind, secret, starts_at, ends_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            key.id().0.as_slice(),
            kind_name(kind),
            key.to_bytes().as_slice(),
            now as i64,
            (now + settings.key_period) as i64
        ],
    )?;
    Ok(key)
}

/// Ends all keys for good: start and end go to 0, so that no period
/// setting makes a rotated key valid again. The next cleanup deletes
/// them with their spent sets.
pub(crate) fn rotate_keys(conn: &Connection, _now: u64) -> Result<()> {
    conn.execute("UPDATE token_keys SET starts_at = 0, ends_at = 0", [])?;
    Ok(())
}

/// Finds the key of a token. An old key verifies for one more period.
pub(crate) fn key_state(
    conn: &Connection,
    settings: &AccessSettings,
    kind: TokenKind,
    id: &KeyId,
    now: u64,
) -> Result<KeyState> {
    let row: Option<(String, Zeroizing<Vec<u8>>, i64, i64)> = conn
        .query_row(
            "SELECT kind, secret, starts_at, ends_at FROM token_keys
             WHERE id = ?1",
            [id.0.as_slice()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1).map(Zeroizing::new)?,
                    row.get(2)?,
                    row.get(3)?,
                ))
            },
        )
        .optional()?;
    let Some((stored, secret, _, ends)) = row else {
        return Ok(KeyState::Unknown);
    };
    let ends = ends as u64;
    Ok(if stored != kind_name(kind) {
        KeyState::OtherKind
    } else if now < ends {
        // a key that starts after a clock step back still works: the
        // server made its tokens itself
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

/// Stores a right. A voucher right has no end (`expires_at` is none).
pub(crate) fn add_right(
    conn: &Connection,
    hash: &[u8; 32],
    kind: RightKind,
    expires_at: Option<u64>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO rights (hash, kind, expires_at)
         VALUES (?1, ?2, ?3)",
        params![
            hash.as_slice(),
            kind.name(),
            expires_at.map(|end| end as i64)
        ],
    )?;
    Ok(())
}

/// Uses a right once. Returns its kind, or none if it is unknown,
/// used, or ended (a right is good while `now` is under `expires_at`).
/// A refused right changes nothing.
pub(crate) fn use_right(
    conn: &Connection,
    hash: &[u8; 32],
    now: u64,
) -> Result<Option<RightKind>> {
    let kind: Option<String> = conn
        .query_row(
            "UPDATE rights SET spent = 1
             WHERE hash = ?1 AND spent = 0
               AND (expires_at IS NULL OR ?2 < expires_at)
             RETURNING kind",
            params![hash.as_slice(), now as i64],
            |row| row.get(0),
        )
        .optional()?;
    Ok(kind.map(|kind| match kind.as_str() {
        "voucher" => RightKind::Voucher,
        _ => RightKind::Invite,
    }))
}

/// A stored registration. The checks of the budgets read its fields.
/// `invite_refill_at` is the time from which the balance refills; a
/// time in the future is the delay of an invited person.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Registration {
    pub created_at: u64,
    pub chat_issued: u32,
    pub invite_balance: u32,
    pub invite_refill_at: u64,
    /// The end of the delay of a registration from an invitation; 0
    /// for none.
    pub delay_until: u64,
}

/// Adds a registration under the hash of its secret. The first
/// invitation refills at `first_refill`.
pub(crate) fn add_registration(
    conn: &Connection,
    hash: &[u8; 32],
    now: u64,
    settings: &AccessSettings,
    first_refill: u64,
    delay_until: u64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO registrations
         (hash, created_at, invite_balance, invite_refill_at, delay_until)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            hash.as_slice(),
            now as i64,
            settings.invite_start,
            first_refill as i64,
            delay_until as i64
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
                    invite_refill_at, delay_until
             FROM registrations WHERE hash = ?1",
            [hash.as_slice()],
            |row| {
                Ok(Registration {
                    created_at: row.get::<_, i64>(0)? as u64,
                    chat_issued: row.get(1)?,
                    invite_balance: row.get(2)?,
                    invite_refill_at: row.get::<_, i64>(3)? as u64,
                    delay_until: row.get::<_, i64>(4)? as u64,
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
    // Tokens that an exchange spent. Not counted as spent.
    Exchanged,
    // Counted when a budget or the daily ceiling refuses.
    QuotaRefusals,
    // Logs made, and records appended.
    NewLogs,
    Appends,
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
            Self::Exchanged => "exchanged",
            Self::QuotaRefusals => "quota_refusals",
            Self::NewLogs => "new_logs",
            Self::Appends => "appends",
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

fn batch(blinded: &[Blinded], most: u32) -> Result<()> {
    if blinded.is_empty() || blinded.len() > most as usize {
        return reject(Code::Invalid);
    }
    Ok(())
}

fn evaluate(
    key: &IssuerKey,
    blinded: &[Blinded],
) -> Result<(Vec<Evaluated>, Proof)> {
    key.evaluate(blinded, &mut OsRng).or_else(|_| reject(Code::Invalid))
}

fn issued(kind: TokenKind) -> Counter {
    match kind {
        TokenKind::Chat => Counter::IssuedChat,
        TokenKind::Invite => Counter::IssuedInvite,
    }
}

/// Verifies a token under its key and spends it. The caller runs this
/// in the transaction of the operation, so a failed operation does
/// not spend the token. The spend counts in statistics.
pub(crate) fn pay(
    conn: &Connection,
    settings: &AccessSettings,
    kind: TokenKind,
    paid: &AccessToken,
    now: u64,
) -> Result<()> {
    spend_token(conn, settings, kind, paid, now)?;
    let counter = match kind {
        TokenKind::Chat => Counter::SpentChat,
        TokenKind::Invite => Counter::SpentInvite,
    };
    count(conn, now, counter, 1)
}

fn spend_token(
    conn: &Connection,
    settings: &AccessSettings,
    kind: TokenKind,
    paid: &AccessToken,
    now: u64,
) -> Result<()> {
    let key = match key_state(conn, settings, kind, &paid.key, now)? {
        KeyState::Current(key) | KeyState::Old(key) => key,
        KeyState::Expired | KeyState::Unknown => {
            return reject(Code::Expired)
        }
        KeyState::OtherKind => return reject(Code::Unauthorized),
    };
    if !key.verify(&paid.token) {
        return reject(Code::Unauthorized);
    }
    if !spend(conn, &paid.key, &paid.token.spent_id())? {
        return reject(Code::Conflict);
    }
    Ok(())
}

/// The TLS identity of the gateway: the certificate (DER) and its
/// private key (PKCS#8 DER). It signs the list of token keys.
pub(crate) struct Identity {
    pub(crate) certificate: Vec<u8>,
    pub(crate) private_key: Zeroizing<Vec<u8>>,
}

/// Signs a list of token keys with the TLS key of the gateway: ECDSA
/// P-256 with SHA-256, in ASN.1 DER. Another key type, or a key that
/// is not the key of the certificate, is an error.
pub fn sign_key_list(
    certificate: &[u8],
    private_key: &[u8],
    counter: u64,
    keys: Vec<ListedKey>,
) -> Result<SignedKeyList> {
    let der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(private_key));
    let signer = any_ecdsa_type(&der)
        .ok()
        .and_then(|key| {
            key.choose_scheme(&[SignatureScheme::ECDSA_NISTP256_SHA256])
        })
        .ok_or_else(|| anyhow!("the TLS key is not an ECDSA P-256 key"))?;
    let pin: Token = Fixed(Sha256::digest(certificate).into());
    let message = key_list_message(&pin, counter, &keys);
    let signature = signer
        .sign(&message)
        .map_err(|_| anyhow!("the key list could not be signed"))?;
    let list = SignedKeyList {
        counter,
        keys,
        certificate: Blob::new(certificate.to_vec())?,
        signature: Blob::new(signature)?,
    };
    list.verify(&pin)
        .map_err(|error| anyhow!("the signed key list fails: {error}"))?;
    Ok(list)
}

// The stored list, if it is the list of `keys` and still verifies
// with this certificate.
fn stored_list(
    conn: &Connection,
    identity: &Identity,
    keys: &[ListedKey],
) -> Result<(u64, Option<SignedKeyList>)> {
    let row: Option<(i64, Vec<u8>, Vec<u8>)> = conn
        .query_row(
            "SELECT counter, keys, signature FROM key_list WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((counter, stored, signature)) = row else {
        return Ok((0, None));
    };
    let counter = counter as u64;
    let stored: Vec<ListedKey> = serde_json::from_slice(&stored)?;
    if stored != keys {
        return Ok((counter, None));
    }
    let list = SignedKeyList {
        counter,
        keys: stored,
        certificate: Blob::new(identity.certificate.clone())?,
        signature: Blob::new(signature)?,
    };
    let pin: Token = Fixed(Sha256::digest(&identity.certificate).into());
    Ok((counter, list.verify(&pin).is_ok().then_some(list)))
}

/// The keys that still verify, with a current key of each kind, in a
/// signed list. A list with other keys gets the next counter and a
/// new signature, in the transaction of the request, so that the
/// counter never goes down and one counter never has two lists.
pub(crate) fn token_keys(
    conn: &Connection,
    settings: &AccessSettings,
    identity: Option<&Identity>,
    now: u64,
) -> Result<Reply> {
    let Some(identity) = identity else {
        return reject(Code::Unavailable);
    };
    for kind in [TokenKind::Chat, TokenKind::Invite] {
        current_key(conn, settings, kind, now)?;
    }
    // 'chat' sorts before 'invite': the order of `verify`
    let mut rows = conn.prepare(
        "SELECT kind, secret, starts_at, ends_at FROM token_keys
         WHERE ?1 < ends_at + ?2
         ORDER BY kind, starts_at",
    )?;
    let period = settings.key_period as i64;
    let found = rows
        .query_map(params![now as i64, period], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get(1).map(Zeroizing::<Vec<u8>>::new)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut keys = Vec::with_capacity(found.len());
    let mut publics = Vec::with_capacity(found.len());
    for (kind, secret, starts, ends) in found {
        let public = load(&secret)?.public();
        keys.push(ListedKey {
            kind: match kind.as_str() {
                "chat" => TokenKind::Chat,
                _ => TokenKind::Invite,
            },
            id: public.id(),
            starts_at: starts as u64,
            ends_at: ends as u64,
            suite: im_wire::keylist::SUITE.to_string(),
        });
        publics.push(public);
    }
    let list = match stored_list(conn, identity, &keys)? {
        (_, Some(list)) => list,
        (counter, None) => {
            let counter = counter + 1;
            let list = sign_key_list(
                &identity.certificate,
                &identity.private_key,
                counter,
                keys,
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO key_list
                 (id, counter, keys, signature) VALUES (1, ?1, ?2, ?3)",
                params![
                    counter as i64,
                    serde_json::to_vec(&list.keys)?,
                    list.signature.data()
                ],
            )?;
            list
        }
    };
    Ok(Reply::TokenKeys { list, publics, batch: settings.batch_size })
}

/// Uses a right once and makes a registration under the hash of the
/// secret. The reply has the first batch of chat tokens and one more
/// for the self group.
pub(crate) fn redeem(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    right: &Token,
    secret: &Token,
    blinded: &[Blinded],
) -> Result<Reply> {
    batch(blinded, settings.batch_size.saturating_add(1))?;
    let right = hash(&right.0);
    let day = counted(conn, now, Counter::Registrations)?;
    let full = day >= settings.daily_registrations;
    let Some(kind) = use_right(conn, &right, now)? else {
        let known: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT spent, expires_at FROM rights WHERE hash = ?1",
                [right.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        return reject(match known {
            None => Code::Unauthorized,
            Some((0, _)) => Code::Expired,
            Some(_) => Code::Conflict,
        });
    };
    if full {
        // the error rolls back the use of the right
        return refuse();
    }
    let secret = hash(&secret.0);
    if registration(conn, &secret)?.is_some() {
        return reject(Code::Conflict);
    }
    let first_refill = match kind {
        RightKind::Voucher => now,
        RightKind::Invite => now.saturating_add(settings.invite_delay),
    };
    let delay_until = match kind {
        RightKind::Voucher => 0,
        RightKind::Invite => first_refill,
    };
    add_registration(
        conn,
        &secret,
        now,
        settings,
        first_refill,
        delay_until,
    )?;
    count(conn, now, Counter::Registrations, 1)?;
    let key = current_key(conn, settings, TokenKind::Chat, now)?;
    let (evaluated, proof) = evaluate(&key, blinded)?;
    // the extra token of the self group is outside the budget
    let chat = blinded.len().min(settings.batch_size as usize) as u32;
    conn.execute(
        "UPDATE registrations SET chat_issued = ?2 WHERE hash = ?1",
        params![secret.as_slice(), chat],
    )?;
    count(conn, now, Counter::IssuedChat, blinded.len() as u32)?;
    Ok(Reply::Registered { evaluated, proof, key: key.id() })
}

/// The longest life of a right that `MakeRight` takes.
pub const RIGHT_LIFE: u64 = 30 * DAY;

/// Spends one invite token and stores a one-time right of kind
/// `invite` under `right_hash`. The caller runs this in the
/// transaction of the operation: a refusal spends nothing.
pub(crate) fn make_right(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    paid: &AccessToken,
    right_hash: &Hash,
    expires_at: u64,
) -> Result<Reply> {
    if expires_at <= now || expires_at > now.saturating_add(RIGHT_LIFE) {
        return reject(Code::Invalid);
    }
    let known: i64 = conn.query_row(
        "SELECT count(*) FROM rights WHERE hash = ?1",
        [right_hash.0.as_slice()],
        |row| row.get(0),
    )?;
    if known > 0 {
        return reject(Code::Conflict);
    }
    pay(conn, settings, TokenKind::Invite, paid, now)?;
    add_right(conn, &right_hash.0, RightKind::Invite, Some(expires_at))?;
    Ok(Reply::Done)
}

/// The invitation budget of a registration after the refill, and the
/// time of the next refill. In the delay of an invited person the
/// balance is 0 and the time is the end of the delay. A full balance
/// has no next refill (0). It changes nothing.
pub(crate) fn balance(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    secret: &Token,
) -> Result<Reply> {
    let Some(reg) = registration(conn, &hash(&secret.0))? else {
        return reject(Code::Unauthorized);
    };
    Ok(match refilled(settings, &reg, now) {
        None => {
            Reply::Balance { invite: 0, next_at: reg.invite_refill_at }
        }
        Some((invite, from)) => Reply::Balance {
            invite,
            next_at: if invite >= settings.invite_max {
                0
            } else {
                from + settings.invite_refill.max(1)
            },
        },
    })
}

/// The balance as `balance` gives it, and whether the registration is
/// still in the delay of a person who joined by an invitation.
pub(crate) fn invite_state(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    secret: &Token,
) -> Result<Reply> {
    let Some(reg) = registration(conn, &hash(&secret.0))? else {
        return reject(Code::Unauthorized);
    };
    let Reply::Balance { invite, next_at } =
        balance(conn, settings, now, secret)?
    else {
        return reject(Code::Invalid);
    };
    Ok(Reply::InviteState {
        invite,
        next_at,
        delayed: now < reg.delay_until,
    })
}

/// Deletes the rights that ended before they were used.
pub(crate) fn sweep_rights(conn: &Connection, now: u64) -> Result<()> {
    conn.execute(
        "DELETE FROM rights
         WHERE spent = 0 AND expires_at IS NOT NULL AND expires_at <= ?1",
        [now as i64],
    )?;
    Ok(())
}

/// Refills the invitation balance from the time that passed. Returns
/// the balance and the time of the next refill, or none during the
/// delay of an invited person.
fn refilled(
    settings: &AccessSettings,
    reg: &Registration,
    now: u64,
) -> Option<(u32, u64)> {
    if now < reg.invite_refill_at {
        return None;
    }
    let period = settings.invite_refill.max(1);
    let steps = (now - reg.invite_refill_at) / period;
    let balance = (u64::from(reg.invite_balance) + steps)
        .min(u64::from(settings.invite_max)) as u32;
    // a full balance does not run a clock
    let from = if balance >= settings.invite_max {
        now
    } else {
        reg.invite_refill_at + steps * period
    };
    Some((balance, from))
}

/// Issues one batch to a registration, found by the hash of its
/// secret. A batch over a budget gets `quota`.
pub(crate) fn issue(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    secret: &Token,
    kind: TokenKind,
    blinded: &[Blinded],
) -> Result<Reply> {
    batch(blinded, settings.batch_size)?;
    let secret = hash(&secret.0);
    let Some(reg) = registration(conn, &secret)? else {
        return reject(Code::Unauthorized);
    };
    let count_in = blinded.len() as u32;
    match kind {
        TokenKind::Chat => {
            let total = reg.chat_issued.saturating_add(count_in);
            if total > settings.chat_budget {
                return refuse();
            }
            conn.execute(
                "UPDATE registrations SET chat_issued = ?2
                 WHERE hash = ?1",
                params![secret.as_slice(), total],
            )?;
        }
        TokenKind::Invite => {
            let Some((balance, from)) = refilled(settings, &reg, now)
            else {
                return refuse();
            };
            if count_in > balance {
                return refuse();
            }
            conn.execute(
                "UPDATE registrations SET invite_balance = ?2,
                 invite_refill_at = ?3 WHERE hash = ?1",
                params![
                    secret.as_slice(),
                    balance - count_in,
                    from as i64
                ],
            )?;
        }
    }
    let key = current_key(conn, settings, kind, now)?;
    let (evaluated, proof) = evaluate(&key, blinded)?;
    count(conn, now, issued(kind), blinded.len() as u32)?;
    Ok(Reply::Issued { evaluated, proof, key: key.id() })
}

/// Spends valid tokens and issues the same count with the current key
/// of their kind.
pub(crate) fn exchange(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    kind: TokenKind,
    tokens: &[AccessToken],
    blinded: &[Blinded],
) -> Result<Reply> {
    batch(blinded, settings.batch_size)?;
    if tokens.len() != blinded.len() {
        return reject(Code::Invalid);
    }
    for token in tokens {
        spend_token(conn, settings, kind, token, now)?;
    }
    count(conn, now, Counter::Exchanged, tokens.len() as u32)?;
    let key = current_key(conn, settings, kind, now)?;
    let (evaluated, proof) = evaluate(&key, blinded)?;
    Ok(Reply::Issued { evaluated, proof, key: key.id() })
}

/// One chat token for a deleted log.
pub(crate) fn refund(
    conn: &Connection,
    settings: &AccessSettings,
    now: u64,
    blinded: &Blinded,
) -> Result<Reply> {
    let key = current_key(conn, settings, TokenKind::Chat, now)?;
    let (mut evaluated, proof) =
        evaluate(&key, std::slice::from_ref(blinded))?;
    count(conn, now, Counter::Refunds, 1)?;
    Ok(Reply::Refunded {
        evaluated: evaluated.remove(0),
        proof,
        key: key.id(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        create_tables(&conn).unwrap();
        conn
    }

    const CHAT: TokenKind = TokenKind::Chat;

    fn short() -> AccessSettings {
        AccessSettings { key_period: 100, ..Default::default() }
    }

    fn id_of(key: &IssuerKey) -> KeyId {
        key.id()
    }

    fn identity() -> Identity {
        let made =
            rcgen::generate_simple_self_signed(vec!["localhost".into()])
                .unwrap();
        Identity {
            certificate: made.cert.der().to_vec(),
            private_key: Zeroizing::new(made.signing_key.serialize_der()),
        }
    }

    #[test]
    fn keys_from_before_the_kinds_go() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE token_keys (id BLOB PRIMARY KEY NOT NULL,
             secret BLOB NOT NULL, starts_at INTEGER NOT NULL,
             ends_at INTEGER NOT NULL);",
        )
        .unwrap();
        create_tables(&conn).unwrap();
        create_tables(&conn).unwrap();
        let s = short();
        let chat = current_key(&conn, &s, CHAT, 0).unwrap().id();
        let invite =
            current_key(&conn, &s, TokenKind::Invite, 0).unwrap().id();
        assert_ne!(chat, invite);
        assert!(matches!(
            key_state(&conn, &s, TokenKind::Invite, &chat, 1).unwrap(),
            KeyState::OtherKind
        ));
    }

    #[test]
    fn a_key_turns_over_at_its_end() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, CHAT, 0).unwrap());
        let same = id_of(&current_key(&conn, &s, CHAT, 99).unwrap());
        assert_eq!(a, same);
        let b = id_of(&current_key(&conn, &s, CHAT, 100).unwrap());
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
        let a = id_of(&current_key(&conn, &s, CHAT, 0).unwrap());
        let _ = current_key(&conn, &s, CHAT, 100).unwrap();
        let at = |now| key_state(&conn, &s, CHAT, &a, now).unwrap();
        assert!(matches!(at(50), KeyState::Current(_)));
        assert!(matches!(at(100), KeyState::Old(_)));
        assert!(matches!(at(199), KeyState::Old(_)));
        assert!(matches!(at(200), KeyState::Expired));
        let other = IssuerKey::generate(&mut OsRng).id();
        assert!(matches!(
            key_state(&conn, &s, CHAT, &other, 50).unwrap(),
            KeyState::Unknown
        ));
    }

    #[test]
    fn the_stored_secret_is_the_issuer_key() {
        let (conn, s) = (db(), short());
        let key = current_key(&conn, &s, CHAT, 0).unwrap();
        let KeyState::Current(back) =
            key_state(&conn, &s, CHAT, &key.id(), 1).unwrap()
        else {
            panic!("current key expected");
        };
        assert_eq!(*back.to_bytes(), *key.to_bytes());
    }

    #[test]
    fn a_key_leaves_with_its_spent_set() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, CHAT, 0).unwrap());
        assert!(spend(&conn, &a, &[1; 32]).unwrap());
        let _ = current_key(&conn, &s, CHAT, 100).unwrap();
        let _ = current_key(&conn, &s, CHAT, 200).unwrap();
        let rows: i64 = conn
            .query_row("SELECT count(*) FROM spent", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "key a is expired at 200 and keeps its set");
        let _ = current_key(&conn, &s, CHAT, 300).unwrap();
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
        add_right(&conn, &[3; 32], RightKind::Invite, None).unwrap();
        assert_eq!(
            use_right(&conn, &[3; 32], 10).unwrap(),
            Some(RightKind::Invite)
        );
        assert_eq!(use_right(&conn, &[3; 32], 10).unwrap(), None);
        assert_eq!(use_right(&conn, &[4; 32], 10).unwrap(), None);
    }

    #[test]
    fn a_registration_starts_with_the_settings() {
        let conn = db();
        let s = AccessSettings::default();
        add_registration(&conn, &[5; 32], 10, &s, 10 + s.invite_delay, 0)
            .unwrap();
        assert_eq!(
            registration(&conn, &[5; 32]).unwrap(),
            Some(Registration {
                created_at: 10,
                chat_issued: 0,
                invite_balance: 3,
                invite_refill_at: 10 + 7 * DAY,
                delay_until: 0,
            })
        );
        assert_eq!(registration(&conn, &[6; 32]).unwrap(), None);
    }

    #[test]
    fn an_old_table_gets_delay_until() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE registrations (
                hash BLOB PRIMARY KEY NOT NULL,
                created_at INTEGER NOT NULL,
                chat_issued INTEGER NOT NULL DEFAULT 0,
                invite_balance INTEGER NOT NULL,
                invite_refill_at INTEGER NOT NULL
            );
            INSERT INTO registrations VALUES (x'05', 1, 0, 3, 9);",
        )
        .unwrap();
        create_tables(&conn).unwrap();
        let delay: i64 = conn
            .query_row(
                "SELECT delay_until FROM registrations",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(delay, 0);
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
    fn settings_are_checked() {
        let bad = |change: fn(&mut AccessSettings)| {
            let mut settings = AccessSettings::default();
            change(&mut settings);
            settings.validate().unwrap_err()
        };
        AccessSettings::default().validate().unwrap();
        assert!(bad(|s| s.chat_budget = 49).contains("chat budget"));
        assert!(bad(|s| s.invite_start = 21).contains("invitation"));
        assert!(bad(|s| s.chat_budget = 0).contains("greater"));
        assert!(bad(|s| s.invite_start = 0).contains("greater"));
        assert!(bad(|s| s.invite_max = 0).contains("greater"));
        assert!(bad(|s| s.daily_registrations = 0).contains("greater"));
        assert!(bad(|s| s.batch_size = 0).contains("greater"));
        assert!(bad(|s| s.invite_refill = 0).contains("greater"));
        assert!(bad(|s| s.key_period = 0).contains("greater"));
        let settings = AccessSettings {
            invite_delay: 0,
            ..AccessSettings::default()
        };
        settings.validate().unwrap();
    }

    #[test]
    fn the_day_settings_have_bounds() {
        let bad = |change: fn(&mut AccessSettings)| {
            let mut settings = AccessSettings::default();
            change(&mut settings);
            settings.validate().unwrap_err()
        };
        let most = MAX_DAYS * DAY;
        let ok = |change: fn(&mut AccessSettings)| {
            let mut settings = AccessSettings::default();
            change(&mut settings);
            settings.validate().unwrap();
        };
        ok(|s| s.key_period = MAX_DAYS * DAY);
        ok(|s| s.invite_refill = MAX_DAYS * DAY);
        ok(|s| s.invite_delay = MAX_DAYS * DAY);
        assert!(
            bad(|s| s.key_period = MAX_DAYS * DAY + 1).contains("3650")
        );
        assert!(bad(|s| s.invite_refill = u64::MAX).contains("3650"));
        assert!(bad(|s| s.invite_delay = u64::MAX).contains("3650"));
        assert!(most < i64::MAX as u64);
        assert!(bad(|s| s.batch_size = MAX_BATCH + 1).contains("batch"));
        ok(|s| s.batch_size = MAX_BATCH);
    }

    #[test]
    fn a_clock_step_back_keeps_one_current_key() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, CHAT, 1000).unwrap());
        // the clock goes back before the key's start
        let b = id_of(&current_key(&conn, &s, CHAT, 500).unwrap());
        assert_eq!(a, b);
        let count: i64 = conn
            .query_row("SELECT count(*) FROM token_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn a_key_ahead_of_the_clock_still_works() {
        let (conn, s) = (db(), short());
        let a = current_key(&conn, &s, CHAT, 1000).unwrap().id();
        assert!(matches!(
            key_state(&conn, &s, CHAT, &a, 500).unwrap(),
            KeyState::Current(_)
        ));
        let Reply::TokenKeys { list, .. } =
            token_keys(&conn, &s, Some(&identity()), 500).unwrap()
        else {
            panic!("keys expected");
        };
        assert!(list.keys.iter().any(|key| key.id == a));
    }

    #[test]
    fn a_rotation_holds_under_any_period() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, CHAT, 10_000_000).unwrap());
        rotate_keys(&conn, 10_000_010).unwrap();
        let long = AccessSettings { key_period: 100_000, ..s };
        assert!(matches!(
            key_state(&conn, &long, CHAT, &a, 10_000_010).unwrap(),
            KeyState::Expired
        ));
    }

    #[test]
    fn a_rotation_expires_the_keys_at_once() {
        let (conn, s) = (db(), short());
        let a = id_of(&current_key(&conn, &s, CHAT, 1000).unwrap());
        rotate_keys(&conn, 1010).unwrap();
        assert!(matches!(
            key_state(&conn, &s, CHAT, &a, 1010).unwrap(),
            KeyState::Expired
        ));
        let b = id_of(&current_key(&conn, &s, CHAT, 1010).unwrap());
        assert_ne!(a, b);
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
