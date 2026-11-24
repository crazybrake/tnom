//! One envelope for each code text (contact, link, voucher).
//!
//! The text is `tnom:` + base64url-no-pad(salt ‖ ciphertext). The key is
//! derived from the salt, which is in the text, so the envelope gives no
//! secrecy. Its job is a random look (no fixed start) and a size that
//! does not tell the kind of the code. The tag catches typos.

use anyhow::{ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chacha20poly1305::{
    aead::{Aead, KeyInit},
    XChaCha20Poly1305, XNonce,
};
use rand::RngCore;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub const PREFIX: &str = "tnom:";
/// The padded plaintext sizes. The largest keeps the text under 4096
/// characters.
pub const SIZES: [usize; 4] = [384, 768, 1536, 2944];

/// The bytes of the salt at the start of the sealed text.
pub const SALT: usize = 16;
/// The bytes of the AEAD tag after the salt.
pub const TAG: usize = 16;
const LABEL: &[u8] = b"im-code-envelope-v1\0";
const MAX_TEXT: usize = 4096;

fn cipher(salt: &[u8]) -> XChaCha20Poly1305 {
    let key = Zeroizing::new(
        Sha256::new().chain_update(LABEL).chain_update(salt).finalize(),
    );
    XChaCha20Poly1305::new(&key)
}

/// Seals a body that starts with an 8-byte magic, with a fresh salt.
pub fn seal(body: &[u8]) -> Result<Zeroizing<String>> {
    let mut salt = [0u8; SALT];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    seal_with_salt(body, &salt)
}

/// Seals a body with a given salt: one body and one salt give one text.
/// For a code that a view shows again while it is open; the salt is
/// kept, not the text.
pub fn seal_with_salt(
    body: &[u8],
    salt: &[u8; SALT],
) -> Result<Zeroizing<String>> {
    ensure!(body.len() >= 8, "a body starts with an 8-byte magic");
    ensure!(body.len() <= SIZES[3] - 2, "the body is too long");
    let size = *SIZES.iter().find(|s| **s >= body.len() + 2).unwrap();
    let mut plain = Zeroizing::new(vec![0u8; size]);
    plain[..2].copy_from_slice(&(body.len() as u16).to_be_bytes());
    plain[2..2 + body.len()].copy_from_slice(body);
    let sealed = Zeroizing::new(
        cipher(salt)
            .encrypt(&XNonce::default(), plain.as_slice())
            .map_err(|_| anyhow::anyhow!("sealing failed"))?,
    );
    let mut raw = Zeroizing::new(Vec::with_capacity(SALT + sealed.len()));
    raw.extend_from_slice(salt);
    raw.extend_from_slice(&sealed);
    let mut text = Zeroizing::new(String::with_capacity(
        PREFIX.len() + raw.len().div_ceil(3) * 4,
    ));
    text.push_str(PREFIX);
    URL_SAFE_NO_PAD.encode_string(raw.as_slice(), &mut text);
    Ok(text)
}

/// True when a text of this many base64url characters after the prefix
/// can be a sealed code: the salt, a padded size, and the tag. A reader
/// that scans many words opens only a word of such a length.
pub fn is_sealed_length(chars: usize) -> bool {
    SIZES.iter().any(|size| (4 * (SALT + size + TAG)).div_ceil(3) == chars)
}

/// Trims ASCII whitespace at both ends and removes `\r`, `\n`, and
/// spaces after the prefix (a code wrapped over lines). The prefix must
/// be exact; a text with no prefix gives `None`.
fn clean(text: &str) -> Option<Zeroizing<String>> {
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    if text.len() > MAX_TEXT {
        return None;
    }
    let rest = text.strip_prefix(PREFIX)?;
    let mut out = Zeroizing::new(String::with_capacity(text.len()));
    out.push_str(PREFIX);
    out.extend(rest.chars().filter(|c| !matches!(c, '\r' | '\n' | ' ')));
    Some(out)
}

/// Opens a text. Total: any input gives a body or `None`. The text is
/// trimmed (ASCII whitespace at both ends) and a code wrapped over lines
/// is joined first. A non-canonical base64, a bad tag, an unknown size,
/// nonzero padding, or a bad length gives `None`.
pub fn open(text: &str) -> Option<Zeroizing<Vec<u8>>> {
    let text = clean(text)?;
    let b64 = text.strip_prefix(PREFIX)?;
    let raw = Zeroizing::new(URL_SAFE_NO_PAD.decode(b64).ok()?);
    let mut again = Zeroizing::new(String::with_capacity(b64.len() + 4));
    URL_SAFE_NO_PAD.encode_string(raw.as_slice(), &mut again);
    if again.as_str() != b64 {
        return None;
    }
    if raw.len() < SALT + TAG || !SIZES.contains(&(raw.len() - SALT - TAG))
    {
        return None;
    }
    let (salt, sealed) = raw.split_at(SALT);
    let plain = Zeroizing::new(
        cipher(salt).decrypt(&XNonce::default(), sealed).ok()?,
    );
    let len = u16::from_be_bytes([plain[0], plain[1]]) as usize;
    if len < 8 || 2 + len > plain.len() {
        return None;
    }
    if plain[2 + len..].iter().any(|b| *b != 0) {
        return None;
    }
    Some(Zeroizing::new(plain[2..2 + len].to_vec()))
}

/// The magic of an old plain code (the first 12 base64 characters after
/// `tnom:`), only if it looks like a magic: 5 ASCII uppercase letters and 3
/// digits. For the "older version" text and the guard only.
pub fn plain_magic(text: &str) -> Option<[u8; 8]> {
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    let head = text.strip_prefix(PREFIX)?.get(..12)?;
    let raw = URL_SAFE_NO_PAD.decode(head).ok()?;
    let magic: [u8; 8] = raw.get(..8)?.try_into().ok()?;
    let ok = magic[..5].iter().all(u8::is_ascii_uppercase)
        && magic[5..].iter().all(u8::is_ascii_digit);
    ok.then_some(magic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(n: usize) -> Vec<u8> {
        let mut b = b"IMINV008".to_vec();
        b.extend((0..n - 8).map(|i| (i * 7 + 1) as u8));
        b
    }

    #[test]
    fn each_sealed_text_has_a_sealed_length() {
        for size in SIZES {
            let text = seal(&body(size - 2)).unwrap();
            let chars = text.len() - PREFIX.len();
            assert!(is_sealed_length(chars), "{size}");
            assert!(!is_sealed_length(chars - 1));
        }
    }

    #[test]
    fn a_body_round_trips() {
        for n in [8, 170, 382, 383, 700, 1534, 2942] {
            let b = body(n);
            let t = seal(&b).unwrap();
            assert!(t.len() < MAX_TEXT);
            assert_eq!(open(&t).unwrap().as_slice(), b.as_slice());
        }
        assert!(seal(&body(2943)).is_err());
        assert!(seal(b"short").is_err());
    }

    #[test]
    fn two_seals_of_one_body_differ() {
        let b = body(100);
        assert_ne!(*seal(&b).unwrap(), *seal(&b).unwrap());
    }

    #[test]
    fn one_salt_gives_one_text() {
        let b = body(100);
        let one = seal_with_salt(&b, &[7; SALT]).unwrap();
        assert_eq!(*one, *seal_with_salt(&b, &[7; SALT]).unwrap());
        assert_ne!(*one, *seal_with_salt(&b, &[8; SALT]).unwrap());
        assert_eq!(open(&one).unwrap().as_slice(), b.as_slice());
    }

    #[test]
    fn bodies_of_close_sizes_give_one_length() {
        assert_eq!(
            seal(&body(170)).unwrap().len(),
            seal(&body(300)).unwrap().len()
        );
    }

    #[test]
    fn the_text_has_no_fixed_start() {
        let b = body(100);
        let starts: std::collections::HashSet<String> = (0..100)
            .map(|_| {
                seal(&b).unwrap()[PREFIX.len()..PREFIX.len() + 4]
                    .to_string()
            })
            .collect();
        assert!(starts.len() > 90);
    }

    #[test]
    fn a_changed_character_is_refused() {
        let t = seal(&body(100)).unwrap();
        for i in PREFIX.len()..t.len() {
            let mut c: Vec<char> = t.chars().collect();
            c[i] = if c[i] == 'A' { 'B' } else { 'A' };
            let s: String = c.into_iter().collect();
            assert!(open(&s).is_none(), "position {i}");
        }
        for s in ["", "tnom:", "tnom:!!", "é", &"x".repeat(100_000)] {
            assert!(open(s).is_none());
        }
        assert!(open(&format!("tnom:{}", "A".repeat(5000))).is_none());
    }

    #[test]
    fn spaces_and_line_breaks_around_a_code_are_read() {
        let b = body(100);
        let t = seal(&b).unwrap();
        let wrapped = format!("  \n{}\r\n{}\t\n", &t[..40], &t[40..]);
        assert_eq!(open(&wrapped).unwrap().as_slice(), b.as_slice());
        assert_eq!(
            open(&format!(" {} ", *t)).unwrap().as_slice(),
            b.as_slice()
        );
    }

    #[test]
    fn spaces_inside_the_prefix_are_not_removed() {
        let b = body(100);
        let t = seal(&b).unwrap();
        let rest = &t[PREFIX.len()..];
        assert!(open(&format!("i m:{rest}")).is_none());
        assert!(open(&format!("im :{rest}")).is_none());
        assert!(open(&format!("i\nm:{rest}")).is_none());
        // A break right after the prefix is part of a wrapped code.
        let after = format!("tnom:\n{rest}");
        assert_eq!(open(&after).unwrap().as_slice(), b.as_slice());
    }

    #[test]
    fn a_code_starts_with_tnom() {
        assert!(seal(&body(100)).unwrap().starts_with("tnom:"));
    }

    #[test]
    fn an_im_text_is_no_code() {
        let b = body(100);
        let t = seal(&b).unwrap();
        assert!(open(&t).is_some());
        let old = format!("im:{}", &t[PREFIX.len()..]);
        assert!(open(&old).is_none());
    }

    #[test]
    fn a_plain_old_code_gives_its_magic() {
        let raw = b"IMINV007\x01\x02\x03\x04";
        let t = format!("tnom:{}", URL_SAFE_NO_PAD.encode(raw));
        assert_eq!(plain_magic(&t), Some(*b"IMINV007"));
        assert_eq!(plain_magic(&seal(&body(50)).unwrap()), None);
        assert_eq!(plain_magic("tnom:"), None);
        assert_eq!(plain_magic("é"), None);
    }
}
