//! The voucher code `imv1:` holds the endpoint, the TLS pin, and a
//! right in one string. Stage C of the gateways work owns the final
//! format; this one is small and has a version.

use crate::{Fixed, KeyId, Token};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};

pub const VOUCHER_PREFIX: &str = "imv1:";

const VERSION: u8 = 1;
const MAX_ENDPOINT: usize = 1024;
const CHECK: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoucherCode {
    pub endpoint: String,
    pub pin: Token,
    pub right: Token,
}

fn checksum(bytes: &[u8]) -> [u8; CHECK] {
    let mut out = [0u8; CHECK];
    out.copy_from_slice(&Sha256::digest(bytes)[..CHECK]);
    out
}

impl VoucherCode {
    /// The endpoint must have 1 to 1024 bytes.
    pub fn encode(&self) -> String {
        let endpoint = self.endpoint.as_bytes();
        debug_assert!((1..=MAX_ENDPOINT).contains(&endpoint.len()));
        let mut bytes = vec![VERSION];
        bytes.extend_from_slice(&(endpoint.len() as u16).to_be_bytes());
        bytes.extend_from_slice(endpoint);
        bytes.extend_from_slice(&self.pin.0);
        bytes.extend_from_slice(&self.right.0);
        let sum = checksum(&bytes);
        bytes.extend_from_slice(&sum);
        format!("{VOUCHER_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn decode(text: &str) -> Option<Self> {
        let body = text.trim().strip_prefix(VOUCHER_PREFIX)?;
        let bytes = URL_SAFE_NO_PAD.decode(body.as_bytes()).ok()?;
        if bytes.len() < 1 + CHECK {
            return None;
        }
        let (data, sum) = bytes.split_at(bytes.len() - CHECK);
        if checksum(data) != sum || data[0] != VERSION {
            return None;
        }
        let length = u16::from_be_bytes([*data.get(1)?, *data.get(2)?]);
        let length = usize::from(length);
        if length == 0
            || length > MAX_ENDPOINT
            || data.len() != 3 + length + 64
        {
            return None;
        }
        let endpoint = std::str::from_utf8(&data[3..3 + length]).ok()?;
        let mut pin = Fixed([0u8; 32]);
        let mut right = Fixed([0u8; 32]);
        pin.0.copy_from_slice(&data[3 + length..35 + length]);
        right.0.copy_from_slice(&data[35 + length..]);
        Some(Self { endpoint: endpoint.to_owned(), pin, right })
    }
}

/// A one-time right to register on a gateway, with what the holder
/// needs to find the gateway and to check its keys. It holds a secret
/// right, so it is never logged; `Token` hides its bytes in `Debug`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRight {
    pub endpoint: String,
    pub pin: Token,
    pub right: Token,
    /// When the right ends, in seconds since the epoch.
    pub expires_at: u64,
    /// The chat key and the invite key that the maker saw.
    pub chat_key: KeyId,
    pub invite_key: KeyId,
    /// The period starts of those two keys. A key of the same kind and
    /// start with another ID is a split; a missing start is none.
    pub chat_start: u64,
    pub invite_start: u64,
}

/// The bytes after the endpoint: pin, right, end, two IDs, two starts.
const FIXED: usize = 32 + 32 + 8 + 32 + 32 + 8 + 8;

impl AccessRight {
    /// The fixed layout: the endpoint length (u16, big endian), the
    /// endpoint (UTF-8, 1 to 1024 bytes), the pin (32), the right (32),
    /// `expires_at` (u64, big endian), the chat key ID (32), the invite
    /// key ID (32), the chat key start (u64, big endian), the invite key
    /// start (u64, big endian).
    pub fn encode_bytes(&self) -> Vec<u8> {
        let endpoint = self.endpoint.as_bytes();
        debug_assert!((1..=MAX_ENDPOINT).contains(&endpoint.len()));
        let mut bytes = Vec::with_capacity(2 + endpoint.len() + FIXED);
        bytes.extend_from_slice(&(endpoint.len() as u16).to_be_bytes());
        bytes.extend_from_slice(endpoint);
        bytes.extend_from_slice(&self.pin.0);
        bytes.extend_from_slice(&self.right.0);
        bytes.extend_from_slice(&self.expires_at.to_be_bytes());
        bytes.extend_from_slice(&self.chat_key.0);
        bytes.extend_from_slice(&self.invite_key.0);
        bytes.extend_from_slice(&self.chat_start.to_be_bytes());
        bytes.extend_from_slice(&self.invite_start.to_be_bytes());
        bytes
    }

    /// Reads the layout of `encode_bytes`. Any other length is refused.
    pub fn decode_bytes(bytes: &[u8]) -> Option<Self> {
        let length = usize::from(u16::from_be_bytes([
            *bytes.first()?,
            *bytes.get(1)?,
        ]));
        if length == 0
            || length > MAX_ENDPOINT
            || bytes.len() != 2 + length + FIXED
        {
            return None;
        }
        let endpoint = std::str::from_utf8(&bytes[2..2 + length]).ok()?;
        let rest = &bytes[2 + length..];
        let field = |at: usize| -> [u8; 32] {
            let mut out = [0u8; 32];
            out.copy_from_slice(&rest[at..at + 32]);
            out
        };
        let number = |at: usize| -> u64 {
            let mut out = [0u8; 8];
            out.copy_from_slice(&rest[at..at + 8]);
            u64::from_be_bytes(out)
        };
        Some(Self {
            endpoint: endpoint.to_owned(),
            pin: Fixed(field(0)),
            right: Fixed(field(32)),
            expires_at: number(64),
            chat_key: KeyId(field(72)),
            invite_key: KeyId(field(104)),
            chat_start: number(136),
            invite_start: number(144),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code() -> VoucherCode {
        VoucherCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
        }
    }

    #[test]
    fn a_code_reads_back() {
        let text = code().encode();
        assert!(text.starts_with("imv1:"));
        assert_eq!(VoucherCode::decode(&text), Some(code()));
    }

    #[test]
    fn a_damaged_code_is_refused() {
        let text = code().encode();
        assert_eq!(VoucherCode::decode("ims1:abc"), None);
        assert_eq!(VoucherCode::decode("imv1:"), None);
        let mut broken = text.clone().into_bytes();
        broken[10] = if broken[10] == b'A' { b'B' } else { b'A' };
        let broken = String::from_utf8(broken).unwrap();
        assert_eq!(VoucherCode::decode(&broken), None);
        assert_eq!(VoucherCode::decode(&text[..text.len() - 2]), None);
    }

    fn right() -> AccessRight {
        AccessRight {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            right: Fixed([2; 32]),
            expires_at: 0x0102_0304_0506_0708,
            chat_key: KeyId([3; 32]),
            invite_key: KeyId([4; 32]),
            chat_start: 0x1112_1314_1516_1718,
            invite_start: 0x2122_2324_2526_2728,
        }
    }

    #[test]
    fn a_right_reads_back_in_the_fixed_layout() {
        let bytes = right().encode_bytes();
        assert_eq!(bytes.len(), 2 + 12 + 152);
        assert_eq!(&bytes[..2], &[0, 12]);
        assert_eq!(&bytes[2..14], b"gw.test:7443");
        assert_eq!(&bytes[14..46], &[1; 32]);
        assert_eq!(&bytes[46..78], &[2; 32]);
        assert_eq!(&bytes[78..86], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&bytes[86..118], &[3; 32]);
        assert_eq!(&bytes[118..150], &[4; 32]);
        assert_eq!(
            &bytes[150..158],
            &[0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18]
        );
        assert_eq!(
            &bytes[158..166],
            &[0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28]
        );
        assert_eq!(AccessRight::decode_bytes(&bytes), Some(right()));
    }

    #[test]
    fn a_right_of_another_length_is_refused() {
        let bytes = right().encode_bytes();
        assert_eq!(
            AccessRight::decode_bytes(&bytes[..bytes.len() - 1]),
            None
        );
        let mut long = bytes.clone();
        long.push(0);
        assert_eq!(AccessRight::decode_bytes(&long), None);
        assert_eq!(AccessRight::decode_bytes(&[]), None);
        assert_eq!(AccessRight::decode_bytes(&[0, 0]), None);
    }
}
