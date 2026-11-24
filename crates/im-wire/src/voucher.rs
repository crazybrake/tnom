//! The voucher code holds the endpoint, the TLS pin, and a right in one
//! string. The current form is an `tnom:` code in the envelope of
//! `crate::envelope`, with the magic `IMVCH002` first in the body. The
//! old form `imv1:` is still read until stage E.

use crate::{envelope, Fixed, KeyId, Token};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// The prefix of the old form. It is read, and it is not written.
pub const VOUCHER_PREFIX: &str = "imv1:";
/// The magic of the current form, first in the body of the envelope.
/// It is here and not in `im_core::codes`, because `im-wire` cannot use
/// `im-core`; that table reads the stem from this constant.
pub const VOUCHER_MAGIC: &[u8; 8] = b"IMVCH002";

const VERSION: u8 = 1;
const MAX_ENDPOINT: usize = 1024;
const CHECK: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoucherCode {
    pub endpoint: String,
    pub pin: Token,
    pub right: Token,
}

/// Why a text is no voucher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoucherError {
    /// The text is damaged or it is no voucher.
    Invalid,
    /// A voucher of an older form: the plain `tnom:` code before the
    /// envelope, or a number below the current one in the envelope.
    Older,
    /// A voucher in the envelope with a number above the highest one
    /// that this reader knows.
    Newer,
}

fn checksum(bytes: &[u8]) -> [u8; CHECK] {
    let mut out = [0u8; CHECK];
    out.copy_from_slice(&Sha256::digest(bytes)[..CHECK]);
    out
}

/// The number of a magic with the stem of `VOUCHER_MAGIC`, if the bytes
/// start with one.
fn voucher_number(magic: &[u8]) -> Option<u32> {
    let digits = magic.get(..8)?.strip_prefix(&VOUCHER_MAGIC[..5])?;
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(digits.iter().fold(0, |n, d| n * 10 + u32::from(d - b'0')))
}

/// The text is a voucher by its magic: in the envelope with any number,
/// or an old plain `tnom:` code with the stem. The rest of the code is
/// not checked. The stem check is local because `im-wire` cannot use
/// `im_core::codes::code_family`; the rule is the same.
pub fn has_voucher_magic(text: &str) -> bool {
    match envelope::open(text) {
        Some(body) => voucher_number(&body).is_some(),
        None => envelope::plain_magic(text)
            .is_some_and(|magic| voucher_number(&magic).is_some()),
    }
}

impl VoucherCode {
    /// The endpoint must have 1 to 1024 bytes. The body in the envelope:
    /// the magic `IMVCH002` (8), the endpoint length (u16, big endian),
    /// the endpoint (UTF-8), the pin (32), the right (32), and a check
    /// of 4 bytes (the start of the SHA-256 of all the bytes before it).
    pub fn encode(&self) -> Zeroizing<String> {
        let endpoint = self.endpoint.as_bytes();
        debug_assert!((1..=MAX_ENDPOINT).contains(&endpoint.len()));
        let mut bytes = Zeroizing::new(VOUCHER_MAGIC.to_vec());
        bytes.extend_from_slice(&(endpoint.len() as u16).to_be_bytes());
        bytes.extend_from_slice(endpoint);
        bytes.extend_from_slice(&self.pin.0);
        bytes.extend_from_slice(&self.right.0);
        let sum = checksum(&bytes);
        bytes.extend_from_slice(&sum);
        // The longest body (1102 bytes) is far below the envelope limit.
        envelope::seal(&bytes).expect("a voucher fits the envelope")
    }

    /// Reads both forms; `None` for any text that is no voucher.
    pub fn decode(text: &str) -> Option<Self> {
        Self::decode_checked(text).ok()
    }

    /// Reads both forms and tells a code of a newer or an older
    /// version. An old plain `tnom:` voucher (the form before the
    /// envelope) is older.
    pub fn decode_checked(text: &str) -> Result<Self, VoucherError> {
        let text = text.trim();
        if let Some(body) = text.strip_prefix(VOUCHER_PREFIX) {
            let bytes = URL_SAFE_NO_PAD
                .decode(body.as_bytes())
                .map(Zeroizing::new)
                .map_err(|_| VoucherError::Invalid)?;
            return Self::read(&bytes, &[VERSION])
                .ok_or(VoucherError::Invalid);
        }
        let Some(body) = envelope::open(text) else {
            let plain = envelope::plain_magic(text);
            return Err(
                if plain.is_some_and(|m| voucher_number(&m).is_some()) {
                    VoucherError::Older
                } else {
                    VoucherError::Invalid
                },
            );
        };
        let current = voucher_number(VOUCHER_MAGIC);
        match voucher_number(&body) {
            Some(n) if Some(n) > current => Err(VoucherError::Newer),
            Some(n) if Some(n) == current => {
                Self::read(&body, VOUCHER_MAGIC)
                    .ok_or(VoucherError::Invalid)
            }
            Some(_) => Err(VoucherError::Older),
            None => Err(VoucherError::Invalid),
        }
    }

    /// `lead` is the version byte or the magic that must start the
    /// bytes.
    fn read(bytes: &[u8], lead: &[u8]) -> Option<Self> {
        let head = lead.len();
        if bytes.len() < head + CHECK {
            return None;
        }
        let (data, sum) = bytes.split_at(bytes.len() - CHECK);
        if checksum(data) != sum || &data[..head] != lead {
            return None;
        }
        let length =
            u16::from_be_bytes([*data.get(head)?, *data.get(head + 1)?]);
        let length = usize::from(length);
        let start = head + 2;
        if length == 0
            || length > MAX_ENDPOINT
            || data.len() != start + length + 64
        {
            return None;
        }
        let end = start + length;
        let endpoint = std::str::from_utf8(&data[start..end]).ok()?;
        let mut pin = Fixed([0u8; 32]);
        let mut right = Fixed([0u8; 32]);
        pin.0.copy_from_slice(&data[end..end + 32]);
        right.0.copy_from_slice(&data[end + 32..]);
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
        assert!(text.starts_with("tnom:"));
        assert_eq!(VoucherCode::decode(&text), Some(code()));
    }

    #[test]
    fn a_voucher_round_trips_in_the_envelope() {
        let text = code().encode();
        let bytes = envelope::open(&text).unwrap();
        assert_eq!(&bytes[..8], b"IMVCH002");
        assert_eq!(&bytes[8..10], &[0, 12]);
        assert_eq!(&bytes[10..22], b"gw.test:7443");
        assert_eq!(bytes.len(), 8 + 2 + 12 + 64 + 4);
        assert!(has_voucher_magic(&text));
        let wrapped = format!(" {}\n{}\n", &text[..30], &text[30..]);
        assert_eq!(VoucherCode::decode(&wrapped), Some(code()));
        // The plain form before the envelope, of today's layout with
        // the magic IMVCH001: still a voucher by its magic, so that it
        // stays out of a chat, but it is not read.
        let mut old = bytes.to_vec();
        old[..8].copy_from_slice(b"IMVCH001");
        let cut = old.len() - CHECK;
        let sum = checksum(&old[..cut]);
        old[cut..].copy_from_slice(&sum);
        let old = format!("tnom:{}", URL_SAFE_NO_PAD.encode(&old));
        assert!(has_voucher_magic(&old));
        assert_eq!(
            VoucherCode::decode_checked(&old),
            Err(VoucherError::Older)
        );
    }

    /// The old form, built by hand as stage B wrote it.
    fn old_text() -> String {
        let mut bytes = vec![1u8, 0, 12];
        bytes.extend_from_slice(b"gw.test:7443");
        bytes.extend_from_slice(&[1; 32]);
        bytes.extend_from_slice(&[2; 32]);
        let sum = checksum(&bytes);
        bytes.extend_from_slice(&sum);
        format!("imv1:{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    #[test]
    fn an_old_voucher_still_decodes() {
        assert_eq!(VoucherCode::decode(&old_text()), Some(code()));
    }

    #[test]
    fn a_newer_voucher_magic_is_told_apart() {
        let text = code().encode();
        let mut bytes = envelope::open(&text).unwrap().to_vec();
        bytes[7] = b'3';
        let newer = envelope::seal(&bytes).unwrap();
        assert!(has_voucher_magic(&newer));
        assert_eq!(
            VoucherCode::decode_checked(&newer),
            Err(VoucherError::Newer)
        );
        assert_eq!(VoucherCode::decode(&newer), None);
        bytes[7] = b'1';
        let older = envelope::seal(&bytes).unwrap();
        assert_eq!(
            VoucherCode::decode_checked(&older),
            Err(VoucherError::Older)
        );
        assert_eq!(
            VoucherCode::decode_checked("tnom:abc"),
            Err(VoucherError::Invalid)
        );
    }

    #[test]
    fn a_damaged_code_is_refused() {
        let text = code().encode();
        assert_eq!(VoucherCode::decode("ims1:abc"), None);
        assert_eq!(VoucherCode::decode("imv1:"), None);
        assert_eq!(VoucherCode::decode("tnom:"), None);
        let mut broken = text.as_bytes().to_vec();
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
