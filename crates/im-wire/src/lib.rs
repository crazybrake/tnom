pub mod envelope;
pub mod keylist;
pub mod voucher;
pub use voucher::AccessRight;

use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
pub use im_token::{Blinded, Evaluated, KeyId, Proof, PublicKey};
pub use keylist::{
    key_list_message, KeyListError, ListedKey, SignedKeyList,
    MAX_LISTED_KEYS,
};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{Read, Write},
};
use zeroize::{Zeroize, Zeroizing};

pub const MAX_FRAME: usize = 524288;
pub const MAX_ENVELOPE: usize = 262144;
pub const MAX_TEXT: usize = 32768;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Fixed<const N: usize>(pub [u8; N]);

impl<const N: usize> Fixed<N> {
    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }
}

impl<const N: usize> Drop for Fixed<N> {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl<const N: usize> fmt::Debug for Fixed<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl<const N: usize> Serialize for Fixed<N> {
    fn serialize<S: serde::Serializer>(
        &self,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_str(&Zeroizing::new(self.encode()))
    }
}

impl<'de, const N: usize> Deserialize<'de> for Fixed<N> {
    fn deserialize<D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Self, D::Error> {
        let value = Zeroizing::new(String::deserialize(d)?);
        if value.len() != (N * 4).div_ceil(3) {
            return Err(serde::de::Error::custom("invalid byte field"));
        }
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD.decode(value.as_bytes()).map_err(|_| {
                serde::de::Error::custom("invalid byte field")
            })?,
        );
        let fixed = bytes
            .as_slice()
            .try_into()
            .map_err(|_| serde::de::Error::custom("invalid byte field"))?;
        Ok(Self(fixed))
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Blob(Vec<u8>);

impl Blob {
    pub fn new(bytes: Vec<u8>) -> Result<Self> {
        ensure!(bytes.len() <= MAX_ENVELOPE, "envelope too large");
        Ok(Self(bytes))
    }

    pub fn data(&self) -> &[u8] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl fmt::Debug for Blob {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opaque").field("length", &self.0.len()).finish()
    }
}

impl Serialize for Blob {
    fn serialize<S: serde::Serializer>(
        &self,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        s.serialize_str(&URL_SAFE_NO_PAD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Blob {
    fn deserialize<D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        if value.len() > (MAX_ENVELOPE * 4).div_ceil(3) {
            return Err(serde::de::Error::custom("envelope too large"));
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(value.as_bytes())
            .map_err(|_| serde::de::Error::custom("invalid envelope"))?;
        Self::new(bytes)
            .map_err(|_| serde::de::Error::custom("envelope too large"))
    }
}

pub type Token = Fixed<32>;
pub type LogId = Fixed<32>;
pub type Hash = Fixed<32>;

/// A VOPRF token with the ID of the key that issued it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessToken {
    pub key: KeyId,
    pub token: im_token::Token,
}

/// The kind of a token. Each kind has its own key, so that a token of
/// one kind cannot pay for the other.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    /// A log of a chat or of the self group.
    Chat,
    /// A one-time log for a large object: it drops no record.
    Transfer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Chat,
    Invite,
}

pub const PROTOCOL_VERSION: u16 = 4;
/// The oldest version that the server takes. A request under it gets
/// `Code::Upgrade`.
pub const MIN_VERSION: u16 = 4;

/// Names of the features of a server, as `Reply::Hello` lists them. A
/// side uses a feature only when the peer named it.
pub mod features {
    pub const ANSWERS: &str = "answers";
    pub const MAKE_RIGHT: &str = "make_right";
    pub const BALANCE: &str = "balance";
    pub const INVITE_STATE: &str = "invite_state";
}
pub const MAX_JOIN_REQUEST: usize = 8192;
/// The most bytes of an answer in a join box (the raw bytes of the
/// blob; 180 KiB). A welcome that carries the ratchet tree grows with
/// the group; a larger one sends the tree apart. The frame of an
/// `Answer` with this much stays under `MAX_ENVELOPE` after base64 (a
/// unit test checks it).
pub const MAX_ANSWER: usize = 184320;
pub const MAX_FETCH: u32 = 32;
/// The most logs of one `watch`.
pub const MAX_WATCH_LOGS: usize = 1024;
/// The most seconds that a `watch` waits.
pub const MAX_WATCH_WAIT: u32 = 60;

/// One log of a `watch`: its read token, and the last log number that
/// the client has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchLog {
    pub log: LogId,
    pub read: Token,
    pub after: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(deserialize_with = "supported_version")]
    pub version: u16,
    pub request_id: u64,
    pub operation: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Operation {
    /// Asks for the version range and the features of the server.
    Hello {},
    CheckEnrollment {
        enrollment: Token,
    },
    /// Takes the enrollment secret or one chat token.
    CreateLog {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enrollment: Option<Token>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<AccessToken>,
        read_hash: Hash,
        write_hash: Hash,
        manage_hash: Hash,
        /// None is a chat log. A transfer log needs `transfer-v1`.
        #[serde(
            default,
            rename = "log_kind",
            skip_serializing_if = "Option::is_none"
        )]
        kind: Option<LogKind>,
    },
    /// Asks where the module of large objects is.
    Objects {},
    /// Waits until one of the logs has news, or `wait` seconds. Needs
    /// the feature `watch-v1`.
    Watch {
        logs: Vec<WatchLog>,
        wait: u32,
    },
    Append {
        log: LogId,
        write: Token,
        record: Blob,
        /// The hash of a record token, with which the author can later
        /// delete the record.
        record_hash: Option<Hash>,
    },
    Fetch {
        log: LogId,
        read: Token,
        after: u64,
        limit: u32,
    },
    /// A log made with a token needs neither the enrollment nor a
    /// token.
    CreateJoinBox {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enrollment: Option<Token>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<AccessToken>,
        log: LogId,
        manage: Token,
    },
    PostJoin {
        join_box: LogId,
        write: Token,
        request: Blob,
        /// SHA-256 of the read token of the answer. The joiner keeps
        /// the token; the server keeps only the hash.
        answer_hash: Hash,
    },
    /// The manager of a join box answers one request, once. The answer
    /// is at most `MAX_ANSWER` bytes.
    Answer {
        log: LogId,
        manage: Token,
        join_box: LogId,
        number: u64,
        answer: Blob,
    },
    /// The joiner reads its answer with the token that hashes to the
    /// `answer_hash` of its post. Works also after the box closed.
    FetchAnswer {
        join_box: LogId,
        number: u64,
        read: Token,
    },
    FetchJoins {
        log: LogId,
        manage: Token,
        join_box: LogId,
        after: u64,
    },
    CloseJoinBox {
        log: LogId,
        manage: Token,
        join_box: LogId,
    },
    RotateTokens {
        log: LogId,
        manage: Token,
        read_hash: Hash,
        write_hash: Hash,
        manage_hash: Hash,
    },
    /// Removes one ciphertext. The token is the manage token or the
    /// record token of that record.
    DeleteRecord {
        log: LogId,
        seq: u64,
        token: Token,
    },
    TokenKeys {},
    /// Uses a registration right once. The server keeps the hash of
    /// `secret` and evaluates the first batch of chat tokens.
    Redeem {
        right: Token,
        secret: Token,
        blinded: Vec<Blinded>,
    },
    Issue {
        secret: Token,
        kind: TokenKind,
        blinded: Vec<Blinded>,
    },
    /// Spends tokens of an old key for the same count of new ones.
    Exchange {
        kind: TokenKind,
        tokens: Vec<AccessToken>,
        blinded: Vec<Blinded>,
    },
    /// Spends one token of kind `invite` and stores a one-time right
    /// under `right_hash`. The right ends at `expires_at`, at most 30
    /// days from now.
    MakeRight {
        token: AccessToken,
        right_hash: Hash,
        expires_at: u64,
    },
    /// Asks for the invitation budget of a registration. Changes
    /// nothing.
    Balance {
        secret: Token,
    },
    /// The same as `Balance`, and whether the registration is in the
    /// delay of a person who joined by an invitation. Changes nothing.
    InviteState {
        secret: Token,
    },
    /// Removes a log made with a token and gives one chat token back.
    DeleteLog {
        log: LogId,
        manage: Token,
        blinded: Blinded,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub seq: u64,
    pub stored_at: u64,
    /// None for a deleted record.
    pub payload: Option<Blob>,
    /// SHA-256 of the payload, also after a deletion, so that the hash
    /// chain of a log has no holes.
    pub digest: Hash,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinEntry {
    pub number: u64,
    pub request: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Done,
    /// The logs of a `watch` that have news; none at the end of its wait.
    Changed {
        logs: Vec<LogId>,
    },
    /// The endpoint of the module of large objects; none is the endpoint
    /// of the request.
    Objects {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint: Option<String>,
    },
    /// The versions that the server takes and its features (sorted).
    Hello {
        min: u16,
        max: u16,
        features: Vec<String>,
    },
    /// The answer to a request; `None` before the manager answers.
    Answer {
        answer: Option<Blob>,
    },
    Log {
        log: LogId,
    },
    Appended {
        seq: u64,
    },
    Records {
        records: Vec<Record>,
        oldest: u64,
    },
    JoinBox {
        join_box: LogId,
        write: Token,
    },
    Posted {
        number: u64,
    },
    Joins {
        requests: Vec<JoinEntry>,
    },
    /// `publics[i]` is the public key of `list.keys[i]`; `batch` is
    /// the count of tokens in one batch of this gateway.
    TokenKeys {
        list: SignedKeyList,
        publics: Vec<PublicKey>,
        batch: u32,
    },
    Registered {
        evaluated: Vec<Evaluated>,
        proof: Proof,
        key: KeyId,
    },
    Issued {
        evaluated: Vec<Evaluated>,
        proof: Proof,
        key: KeyId,
    },
    Refunded {
        evaluated: Evaluated,
        proof: Proof,
        key: KeyId,
    },
    /// The invitation budget: `invite` tokens now, and `next_at`, the
    /// time of the next refill or the end of the delay (0 at the
    /// maximum).
    Balance {
        invite: u32,
        next_at: u64,
    },
    /// `Balance` and `delayed`: true while a registration from an
    /// invitation waits for its first invitation.
    InviteState {
        invite: u32,
        next_at: u64,
        delayed: bool,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    Unauthorized,
    Invalid,
    Quota,
    Expired,
    Conflict,
    Unavailable,
    Closed,
    /// The version of the request is under `MIN_VERSION`.
    Upgrade,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Outcome {
    Ok(Reply),
    Error(Code),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    #[serde(deserialize_with = "supported_version")]
    pub version: u16,
    pub request_id: u64,
    pub outcome: Outcome,
}

pub fn read_frame<R: Read, T: serde::de::DeserializeOwned>(
    reader: &mut R,
) -> Result<T> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_be_bytes(header) as usize;
    ensure!((1..=MAX_FRAME).contains(&length), "invalid frame size");
    let mut body = Zeroizing::new(vec![0; length]);
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(|_| anyhow!("invalid frame"))
}

/// Reads one frame and returns its body, without a parse.
pub fn read_frame_bytes<R: Read>(
    reader: &mut R,
) -> Result<Zeroizing<Vec<u8>>> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_be_bytes(header) as usize;
    ensure!((1..=MAX_FRAME).contains(&length), "invalid frame size");
    let mut body = Zeroizing::new(vec![0; length]);
    reader.read_exact(&mut body)?;
    Ok(body)
}

/// The fields of a request that a server reads before the strict
/// parse of the operation.
#[derive(Deserialize)]
pub struct RequestHead {
    pub version: u16,
    pub request_id: u64,
}

pub fn write_frame<W: Write, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> Result<()> {
    let bytes = Zeroizing::new(serde_json::to_vec(value)?);
    ensure!((1..=MAX_FRAME).contains(&bytes.len()), "frame too large");
    writer.write_all(&(bytes.len() as u32).to_be_bytes())?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

fn supported_version<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<u16, D::Error> {
    let version = u16::deserialize(d)?;
    if !(MIN_VERSION..=PROTOCOL_VERSION).contains(&version) {
        return Err(serde::de::Error::custom("unsupported version"));
    }
    Ok(version)
}

impl Operation {
    /// A name that is safe for logs. It holds no field of the operation.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::CheckEnrollment { .. } => "check_enrollment",
            Self::CreateLog { .. } => "create_log",
            Self::Objects { .. } => "objects",
            Self::Watch { .. } => "watch",
            Self::Append { .. } => "append",
            Self::Fetch { .. } => "fetch",
            Self::CreateJoinBox { .. } => "create_join_box",
            Self::PostJoin { .. } => "post_join",
            Self::Answer { .. } => "answer",
            Self::FetchAnswer { .. } => "fetch_answer",
            Self::FetchJoins { .. } => "fetch_joins",
            Self::CloseJoinBox { .. } => "close_join_box",
            Self::RotateTokens { .. } => "rotate_tokens",
            Self::DeleteRecord { .. } => "delete_record",
            Self::TokenKeys { .. } => "token_keys",
            Self::Redeem { .. } => "redeem",
            Self::Issue { .. } => "issue",
            Self::Exchange { .. } => "exchange",
            Self::MakeRight { .. } => "make_right",
            Self::Balance { .. } => "balance",
            Self::InviteState { .. } => "invite_state",
            Self::DeleteLog { .. } => "delete_log",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create(kind: Option<LogKind>) -> Operation {
        Operation::CreateLog {
            enrollment: None,
            token: None,
            read_hash: Fixed([1; 32]),
            write_hash: Fixed([2; 32]),
            manage_hash: Fixed([3; 32]),
            kind,
        }
    }

    #[test]
    fn a_watch_round_trips() {
        let watch = Operation::Watch {
            logs: vec![WatchLog {
                log: Fixed([1; 32]),
                read: Fixed([2; 32]),
                after: 7,
            }],
            wait: MAX_WATCH_WAIT,
        };
        let back: Operation =
            serde_json::from_value(serde_json::to_value(&watch).unwrap())
                .unwrap();
        let Operation::Watch { logs, wait } = back else { panic!() };
        assert_eq!((logs.len(), logs[0].after, wait), (1, 7, 60));
        assert_eq!(
            Operation::Watch { logs: Vec::new(), wait: 1 }.kind(),
            "watch"
        );
        assert_eq!(MAX_WATCH_LOGS, 1024);
    }

    #[test]
    fn a_changed_reply_round_trips() {
        for logs in [Vec::new(), vec![Fixed([1; 32]), Fixed([2; 32])]] {
            let reply = Reply::Changed { logs: logs.clone() };
            let back: Reply = serde_json::from_value(
                serde_json::to_value(&reply).unwrap(),
            )
            .unwrap();
            let Reply::Changed { logs: got } = back else { panic!() };
            assert_eq!(got, logs);
        }
    }

    #[test]
    fn a_create_log_with_no_kind_has_the_old_form() {
        let value = serde_json::to_value(create(None)).unwrap();
        assert!(value
            .as_object()
            .unwrap()
            .keys()
            .all(|k| k != "log_kind"));
        let mut old = value.clone();
        old.as_object_mut().unwrap().remove("log_kind");
        let back: Operation = serde_json::from_value(old).unwrap();
        let Operation::CreateLog { kind, .. } = back else { panic!() };
        assert!(kind.is_none());
    }

    #[test]
    fn a_transfer_create_log_round_trips() {
        let value =
            serde_json::to_value(create(Some(LogKind::Transfer))).unwrap();
        assert_eq!(value["log_kind"], "transfer");
        let back: Operation = serde_json::from_value(value).unwrap();
        let Operation::CreateLog { kind, .. } = back else { panic!() };
        assert_eq!(kind, Some(LogKind::Transfer));
    }

    #[test]
    fn the_objects_reply_round_trips() {
        let none = serde_json::to_value(Reply::Objects { endpoint: None })
            .unwrap();
        assert!(none.get("endpoint").is_none());
        let reply = Reply::Objects {
            endpoint: Some("gw.example.org:7444".into()),
        };
        let back: Reply =
            serde_json::from_value(serde_json::to_value(&reply).unwrap())
                .unwrap();
        let Reply::Objects { endpoint } = back else { panic!() };
        assert_eq!(endpoint.as_deref(), Some("gw.example.org:7444"));
        assert_eq!(Operation::Objects {}.kind(), "objects");
    }

    #[test]
    fn an_answer_of_the_largest_size_fits_an_envelope() {
        let request = Request {
            version: PROTOCOL_VERSION,
            request_id: u64::MAX,
            operation: Operation::Answer {
                log: Fixed([255; 32]),
                manage: Fixed([255; 32]),
                join_box: Fixed([255; 32]),
                number: u64::MAX,
                answer: Blob::new(vec![255; MAX_ANSWER]).unwrap(),
            },
        };
        let mut frame = Vec::new();
        write_frame(&mut frame, &request).unwrap();
        // The first four bytes are the length.
        assert!(frame.len() - 4 <= MAX_ENVELOPE, "{}", frame.len());
    }

    #[test]
    fn a_commit_of_300_members_with_5_devices_fits_a_record() {
        // measured on 2026-12-10 (docs/load.md): about 140 KB, with a
        // margin of a tenth
        const { assert!(140_000 * 11 / 10 <= MAX_ENVELOPE) };
    }

    #[test]
    fn an_append_of_the_largest_record_fits_a_frame() {
        let request = Request {
            version: PROTOCOL_VERSION,
            request_id: u64::MAX,
            operation: Operation::Append {
                log: Fixed([255; 32]),
                write: Fixed([255; 32]),
                record: Blob::new(vec![255; MAX_ENVELOPE]).unwrap(),
                record_hash: Some(Fixed([255; 32])),
            },
        };
        let mut frame = Vec::new();
        write_frame(&mut frame, &request).unwrap();
    }

    #[test]
    fn a_request_of_version_3_does_not_parse() {
        let old =
            br#"{"version":3,"request_id":1,"operation":{"op":"hello"}}"#;
        assert!(serde_json::from_slice::<Request>(old).is_err());
        let new =
            br#"{"version":4,"request_id":1,"operation":{"op":"hello"}}"#;
        assert!(serde_json::from_slice::<Request>(new).is_ok());
    }

    #[test]
    fn invite_state_has_its_json_form() {
        let op = Operation::InviteState { secret: Fixed([1; 32]) };
        let text = serde_json::to_string(&op).unwrap();
        assert!(
            text.starts_with(r#"{"op":"invite_state","secret":"#),
            "{text}"
        );
        let reply = br#"{"kind":"invite_state","invite":0,"next_at":9,"delayed":true}"#;
        let Reply::InviteState { invite, next_at, delayed } =
            serde_json::from_slice(reply).unwrap()
        else {
            panic!("expected an invite state");
        };
        assert_eq!((invite, next_at, delayed), (0, 9, true));
    }
}
