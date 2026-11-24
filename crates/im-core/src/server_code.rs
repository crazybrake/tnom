//! The server code `ims1:` holds the server endpoint, the TLS pin and the
//! enrollment secret in one string.

use crate::client::ConnectionInfo;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_wire::{Fixed, Token};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::Zeroizing;

pub const SERVER_CODE_PREFIX: &str = "ims1:";

const VERSION: u8 = 1;
const MAX_ENDPOINT: usize = 1024;
const CHECK: usize = 4;

pub struct ServerCode {
    pub connection: ConnectionInfo,
    pub enrollment: Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerCodeError {
    NotACode,
    Damaged,
    Checksum,
    Version(u8),
}

impl ServerCodeError {
    pub fn description(self) -> &'static str {
        match self {
            Self::NotACode => "This is not a server code",
            Self::Damaged => "The server code is damaged; copy it again",
            Self::Checksum => {
                "The server code has a typing error; copy it again"
            }
            Self::Version(_) => "This server code needs a newer tnom",
        }
    }
}

impl fmt::Display for ServerCodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for ServerCodeError {}

// A code copied from a panel can hold line breaks and box characters.
fn cleaned(text: &str) -> Zeroizing<String> {
    // The capacity never grows, so no partial copy stays in freed memory.
    let mut out = Zeroizing::new(String::with_capacity(text.len()));
    for c in text.chars() {
        if !c.is_whitespace() && !('\u{2500}'..='\u{257F}').contains(&c) {
            out.push(c);
        }
    }
    out
}

/// True for text that starts a server code, after the same cleanup as
/// `ServerCode::decode`.
pub fn is_server_code(text: &str) -> bool {
    cleaned(text).starts_with(SERVER_CODE_PREFIX)
}

fn checksum(bytes: &[u8]) -> [u8; CHECK] {
    let sum = Sha256::digest(bytes);
    let mut out = [0u8; CHECK];
    out.copy_from_slice(&sum[..CHECK]);
    out
}

impl ServerCode {
    /// The endpoint must be 1..=1024 bytes long. `decode` rejects any
    /// other length, so a longer endpoint would make a code that fails.
    pub fn encode(&self) -> Zeroizing<String> {
        let endpoint = self.connection.endpoint.as_bytes();
        debug_assert!((1..=MAX_ENDPOINT).contains(&endpoint.len()));
        let mut bytes = Zeroizing::new(Vec::with_capacity(
            3 + endpoint.len() + 64 + CHECK,
        ));
        bytes.push(VERSION);
        bytes.extend_from_slice(&(endpoint.len() as u16).to_be_bytes());
        bytes.extend_from_slice(endpoint);
        bytes.extend_from_slice(&self.connection.pin.0);
        bytes.extend_from_slice(&self.enrollment.0);
        let sum = checksum(&bytes);
        bytes.extend_from_slice(&sum);
        let mut text = Zeroizing::new(String::with_capacity(
            SERVER_CODE_PREFIX.len() + bytes.len() * 4 / 3 + 4,
        ));
        text.push_str(SERVER_CODE_PREFIX);
        URL_SAFE_NO_PAD.encode_string(&*bytes, &mut text);
        text
    }

    pub fn decode(text: &str) -> Result<ServerCode, ServerCodeError> {
        let text = cleaned(text);
        let body = text
            .strip_prefix(SERVER_CODE_PREFIX)
            .ok_or(ServerCodeError::NotACode)?;
        let bytes = Zeroizing::new(
            URL_SAFE_NO_PAD
                .decode(body.as_bytes())
                .map_err(|_| ServerCodeError::Damaged)?,
        );
        if bytes.len() < 1 + CHECK {
            return Err(ServerCodeError::Damaged);
        }
        let (data, sum) = bytes.split_at(bytes.len() - CHECK);
        if checksum(data) != sum {
            return Err(ServerCodeError::Checksum);
        }
        if data[0] != VERSION {
            return Err(ServerCodeError::Version(data[0]));
        }
        let length = data
            .get(1..3)
            .map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
            .ok_or(ServerCodeError::Damaged)?;
        if length == 0
            || length > MAX_ENDPOINT
            || data.len() != 3 + length + 64
        {
            return Err(ServerCodeError::Damaged);
        }
        let endpoint = std::str::from_utf8(&data[3..3 + length])
            .map_err(|_| ServerCodeError::Damaged)?
            .to_owned();
        let mut pin = Fixed([0u8; 32]);
        let mut enrollment = Fixed([0u8; 32]);
        pin.0.copy_from_slice(&data[3 + length..35 + length]);
        enrollment.0.copy_from_slice(&data[35 + length..]);
        Ok(ServerCode {
            connection: ConnectionInfo { endpoint, pin },
            enrollment,
        })
    }
}
