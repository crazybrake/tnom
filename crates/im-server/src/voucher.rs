//! The voucher code `imv1:` holds the endpoint, the TLS pin, and a
//! right in one string. Stage C of the gateways work owns the final
//! format; this one is small and has a version.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use im_wire::{Fixed, Token};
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
}
