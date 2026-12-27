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
/// The terminal shows the words in columns of six.
const SCREEN_COLUMNS: usize = 4;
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

/// The words of a text. Numbers from 1 to 24 give the order when each
/// word has one; the lines of a frame do not count.
fn in_order(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut numbers = Vec::new();
    let breaks = |c: char| c.is_whitespace() || "│|.):,".contains(c);
    for part in text.split(breaks).filter(|part| !part.is_empty()) {
        let word = part.trim_start_matches(|c: char| c.is_ascii_digit());
        if let Ok(number) = part[..part.len() - word.len()].parse() {
            numbers.push((number, words.len()));
        }
        if !word.is_empty() {
            words.push(word);
        }
    }
    let each = numbers.iter().enumerate().all(|(at, n)| n.1 == at);
    numbers.sort_unstable();
    let full = numbers.iter().map(|n: &(usize, usize)| n.0).eq(1..=WORDS);
    if each && full && words.len() == WORDS {
        return numbers.iter().map(|n| words[n.1]).collect();
    }
    words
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

    /// Reads the words as a person types them: any case, any space. The
    /// words can also come from the screen, with numbers or by its rows.
    pub fn parse(text: &str) -> Result<Self, WordsError> {
        let words = in_order(text);
        if words.len() != WORDS {
            return Err(WordsError::Count(words.len()));
        }
        let list: Vec<&str> = LIST.lines().collect();
        let mut places = Zeroizing::new([0; WORDS]);
        for (at, word) in words.iter().enumerate() {
            let word = Zeroizing::new(word.to_ascii_lowercase());
            places[at] = list
                .binary_search(&word.as_str())
                .map_err(|_| WordsError::Unknown(at + 1))?;
        }
        Self::from_places(&places).or_else(|error| {
            // a copy of the screen goes by rows, the numbers by columns
            let rows = WORDS / SCREEN_COLUMNS;
            let mut turned = Zeroizing::new([0; WORDS]);
            for (at, place) in places.iter().enumerate() {
                let (row, column) =
                    (at / SCREEN_COLUMNS, at % SCREEN_COLUMNS);
                turned[column * rows + row] = *place;
            }
            Self::from_places(&turned).map_err(|_| error)
        })
    }

    fn from_places(places: &[usize; WORDS]) -> Result<Self, WordsError> {
        let mut bits = Zeroizing::new([0u8; 33]);
        for (place, index) in places.iter().enumerate() {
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
    fn words_copied_from_the_screen_are_read_by_their_numbers() {
        let made = RecoveryKey::generate().unwrap();
        let text = made.words();
        let words: Vec<&str> = text.split(' ').collect();
        // four columns, as the terminal shows them, with its frame
        let mut grid = String::new();
        for row in 0..6 {
            grid.push_str("│ ");
            for at in (row..24).step_by(6) {
                grid.push_str(&format!("{:>2} {:<10}", at + 1, words[at]));
            }
            grid.push_str(" │\n");
        }
        let read = RecoveryKey::parse(&grid).unwrap();
        assert_eq!(*read.words(), *text);
        // the same with the numbers taken out by hand
        let bare: String =
            grid.chars().filter(|c| !c.is_ascii_digit()).collect();
        let read = RecoveryKey::parse(&bare).unwrap();
        assert_eq!(*read.words(), *text);
        let list: String =
            (1..=24).map(|n| format!("{n}. {}\n", words[n - 1])).collect();
        let read = RecoveryKey::parse(&list).unwrap();
        assert_eq!(*read.words(), *text);
        let wrong = list.replacen(words[6], "zaphod", 1);
        let place = words.iter().position(|w| *w == words[6]).unwrap();
        assert_eq!(
            RecoveryKey::parse(&wrong).err().unwrap(),
            WordsError::Unknown(place + 1)
        );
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
