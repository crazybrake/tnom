//! The recovery key: 32 random bytes that a person keeps as 24 words of
//! the BIP 39 list, and the keys that come from it.

use anyhow::{anyhow, Result};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const LIST: &str = include_str!("english.txt");
const WORDS: usize = 24;
const WORD_BITS: usize = 11;

const ARCHIVE_LABEL: &[u8] = b"tnom-backup-archive-v1";
const ROOTS_LABEL: &[u8] = b"tnom-backup-roots-v1";
const ID_LABEL: &[u8] = b"tnom-backup-id-v1";

/// Why a text is no recovery key. It never holds a word of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordsError {
    /// Not 24 words, but this many.
    Count(usize),
    /// The word at this place, from 1, is not in the list.
    Unknown(usize),
    /// Each word is in the list, but one is wrong or in a wrong place.
    Checksum,
}

impl std::fmt::Display for WordsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Count(count) => {
                write!(f, "A recovery key has {WORDS} words, not {count}")
            }
            Self::Unknown(place) => {
                write!(f, "Word {place} is not in the word list")
            }
            Self::Checksum => {
                f.write_str("A word is wrong or in a wrong place")
            }
        }
    }
}

impl std::error::Error for WordsError {}

/// A secret of 32 bytes. It is erased on drop and has no `Debug`.
#[derive(Clone)]
pub struct Secret32(Zeroizing<[u8; 32]>);

impl Secret32 {
    pub fn new(bytes: Zeroizing<[u8; 32]>) -> Self {
        Self(bytes)
    }

    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl Serialize for Secret32 {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let text = Zeroizing::new(URL_SAFE_NO_PAD.encode(*self.0));
        s.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for Secret32 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let invalid = || serde::de::Error::custom("invalid secret");
        let text = Zeroizing::new(String::deserialize(d)?);
        let bytes = URL_SAFE_NO_PAD
            .decode(text.as_bytes())
            .map(Zeroizing::new)
            .map_err(|_| invalid())?;
        let mut key = Zeroizing::new([0; 32]);
        if bytes.len() != key.len() {
            return Err(invalid());
        }
        key.copy_from_slice(&bytes);
        Ok(Self(key))
    }
}

/// The keys that a device keeps. The words do not come back from them.
#[derive(Clone, Serialize, Deserialize)]
pub struct BackupKeys {
    pub archive: Secret32,
    /// For the copy of the roots; only the primary device has it.
    #[serde(default)]
    pub roots: Option<Secret32>,
    /// Not secret: it tells the files of two recovery keys apart.
    pub id: [u8; 8],
}

/// The recovery key itself, while the person writes it down or types it.
pub struct RecoveryKey(Zeroizing<[u8; 32]>);

impl RecoveryKey {
    pub fn generate() -> Result<Self> {
        crate::vault::random_bytes()
            .map(|bytes| Self(Zeroizing::new(bytes)))
            .map_err(|_| anyhow!("no random bytes"))
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// 256 bits and 8 bits of their hash, 11 bits for each word.
    pub fn words(&self) -> Zeroizing<String> {
        let list: Vec<&str> = LIST.lines().collect();
        let mut bits = Zeroizing::new([0u8; 33]);
        bits[..32].copy_from_slice(&*self.0);
        bits[32] = checksum(&self.0);
        // the room of the longest phrase: no copy stays at a growth
        let mut text = Zeroizing::new(String::with_capacity(WORDS * 9));
        for word in 0..WORDS {
            let index = (0..WORD_BITS).fold(0, |index, bit| {
                let at = word * WORD_BITS + bit;
                let set = bits[at / 8] >> (7 - at % 8) & 1;
                index << 1 | usize::from(set)
            });
            if word > 0 {
                text.push(' ');
            }
            text.push_str(list[index]);
        }
        text
    }

    /// Reads the words as a person types them: any case, any space.
    pub fn parse(text: &str) -> Result<Self, WordsError> {
        let count = text.split_whitespace().count();
        if count != WORDS {
            return Err(WordsError::Count(count));
        }
        let list: Vec<&str> = LIST.lines().collect();
        let mut bits = Zeroizing::new([0u8; 33]);
        for (place, word) in text.split_whitespace().enumerate() {
            let word = Zeroizing::new(word.to_ascii_lowercase());
            let index = list
                .binary_search(&word.as_str())
                .map_err(|_| WordsError::Unknown(place + 1))?;
            for bit in 0..WORD_BITS {
                let at = place * WORD_BITS + bit;
                let set = index >> (WORD_BITS - 1 - bit) & 1;
                bits[at / 8] |= (set as u8) << (7 - at % 8);
            }
        }
        let mut key = Zeroizing::new([0; 32]);
        key.copy_from_slice(&bits[..32]);
        if checksum(&key) != bits[32] {
            return Err(WordsError::Checksum);
        }
        Ok(Self(key))
    }

    pub fn keys(&self) -> BackupKeys {
        let mut id = [0; 8];
        id.copy_from_slice(&self.derive(ID_LABEL)[..8]);
        BackupKeys {
            archive: Secret32(self.derive(ARCHIVE_LABEL)),
            roots: Some(Secret32(self.derive(ROOTS_LABEL))),
            id,
        }
    }

    // The key is random and of a fixed length, so a plain hash with a
    // label is enough; a password would need a slow function.
    fn derive(&self, label: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut hash = Sha256::new();
        hash.update(label);
        hash.update(*self.0);
        Zeroizing::new(hash.finalize().into())
    }
}

fn checksum(key: &[u8; 32]) -> u8 {
    Sha256::digest(key)[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> RecoveryKey {
        RecoveryKey::from_bytes([byte; 32])
    }

    fn phrase(first: &str, last: &str) -> String {
        format!("{}{last}", format!("{first} ").repeat(23))
    }

    #[test]
    fn the_word_list_is_the_standard_one() {
        let hash: String = Sha256::digest(LIST.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let known = "2f5eed53a4727b4bf8880d8f3f199efc\
                     90e58503646d9ff8eff3a2ed3b24dbda";
        assert_eq!(hash, known);
        let words: Vec<&str> = LIST.lines().collect();
        assert_eq!(words.len(), 2048);
        assert!(words.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn the_standard_vectors_pass() {
        for (byte, text) in [
            (0x00, phrase("abandon", "art")),
            (0xff, phrase("zoo", "vote")),
        ] {
            assert_eq!(*key(byte).words(), text);
            let read = RecoveryKey::parse(&text).unwrap();
            assert_eq!(*read.words(), text);
        }
    }

    #[test]
    fn a_new_key_is_random_and_reads_back() {
        let one = RecoveryKey::generate().unwrap();
        let two = RecoveryKey::generate().unwrap();
        assert_ne!(*one.words(), *two.words());
        let read = RecoveryKey::parse(&one.words()).unwrap();
        assert_eq!(*read.words(), *one.words());
    }

    #[test]
    fn words_are_read_as_people_type_them() {
        let text = phrase("Abandon", "ART").replacen(' ', "\n  ", 3);
        let read = RecoveryKey::parse(&format!("  {text}\r\n")).unwrap();
        assert_eq!(*read.words(), phrase("abandon", "art"));
    }

    #[test]
    fn a_wrong_word_names_its_place() {
        let problem = |text: &str| RecoveryKey::parse(text).err().unwrap();
        assert_eq!(problem(""), WordsError::Count(0));
        assert_eq!(problem(&"zoo ".repeat(23)), WordsError::Count(23));
        let mut words = vec!["abandon"; 24];
        words[4] = "Zaphod";
        assert_eq!(problem(&words.join(" ")), WordsError::Unknown(5));
        let swapped = format!("vote {}", "zoo ".repeat(23));
        assert_eq!(problem(&swapped), WordsError::Checksum);
    }

    #[test]
    fn the_three_keys_differ() {
        let keys = key(7).keys();
        let roots = keys.roots.as_ref().unwrap();
        assert_ne!(*keys.archive.bytes(), *roots.bytes());
        assert_ne!(*keys.archive.bytes(), [7; 32]);
        assert_ne!(*roots.bytes(), [7; 32]);
        assert_ne!(keys.id, keys.archive.bytes()[..8]);
        assert_ne!(keys.id, roots.bytes()[..8]);
        let again = key(7).keys();
        assert_eq!(*again.archive.bytes(), *keys.archive.bytes());
        assert_eq!(again.id, keys.id);
        assert_ne!(key(8).keys().id, keys.id);
    }

    #[test]
    fn stored_keys_read_back() {
        let keys = key(7).keys();
        let json = serde_json::to_string(&keys).unwrap();
        let read: BackupKeys = serde_json::from_str(&json).unwrap();
        assert_eq!(*read.archive.bytes(), *keys.archive.bytes());
        assert_eq!(read.id, keys.id);
        assert!(read.roots.is_some());
    }
}
