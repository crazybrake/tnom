use anyhow::{anyhow, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{Read, Write},
};
use zeroize::{Zeroize, Zeroizing};

pub const MAX_FRAME: usize = 262144;
pub const MAX_ENVELOPE: usize = 131072;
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

#[derive(Clone)]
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

pub type QueueId = Fixed<16>;
pub type Token = Fixed<32>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    #[serde(deserialize_with = "version_one")]
    pub version: u16,
    pub request_id: u64,
    pub operation: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum Operation {
    CreateQueue {
        enrollment: Token,
    },
    CreateGrant {
        queue: QueueId,
        read: Token,
        expires_at: u64,
    },
    RevokeGrant {
        queue: QueueId,
        read: Token,
        grant_id: QueueId,
    },
    Put {
        queue: QueueId,
        write: Token,
        envelope_id: Token,
        payload: Blob,
    },
    Fetch {
        queue: QueueId,
        read: Token,
        limit: u32,
        #[serde(default)]
        after_position: u64,
    },
    Ack {
        queue: QueueId,
        read: Token,
        envelope_id: Token,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub envelope_id: Token,
    pub position: u64,
    pub stored_at: u64,
    pub payload: Blob,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    Queue { queue: QueueId, read: Token },
    Grant { grant_id: QueueId, write: Token, expires_at: u64 },
    Accepted { position: u64 },
    Items { entries: Vec<Entry> },
    Done,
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
    #[serde(deserialize_with = "version_one")]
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

fn version_one<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<u16, D::Error> {
    let version = u16::deserialize(d)?;
    if version != 1 {
        return Err(serde::de::Error::custom("unsupported version"));
    }
    Ok(version)
}

impl Operation {
    /// A name that is safe for logs. It holds no field of the operation.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::CreateQueue { .. } => "create_queue",
            Self::CreateGrant { .. } => "create_grant",
            Self::RevokeGrant { .. } => "revoke_grant",
            Self::Put { .. } => "put",
            Self::Fetch { .. } => "fetch",
            Self::Ack { .. } => "ack",
        }
    }
}
