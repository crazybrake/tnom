//! The archive file: a header in clear, then sealed parts of a length
//! that is at most `MAX_RECORD` (docs/storage.md, "archive of a
//! profile"). The module does not know what a part holds.

use super::BackupKeys;
use anyhow::{anyhow, ensure, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use std::io::{ErrorKind, Read, Write};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"TNOMBKUP";
const VERSION: u16 = 1;
const FILE_LABEL: &[u8] = b"tnom-backup-file-v1";
const PART_LABEL: &[u8] = b"tnom-backup-part-v1";
const SALT: usize = 32;
const NONCE: usize = 24;
const TAG: usize = 16;

/// The most bytes of a record after its length.
const MAX_RECORD: usize = 1024 * 1024;
/// The most bytes that one part takes: the record also has a nonce, a
/// tag, and the byte that marks the last part.
pub const MAX_PART: usize = MAX_RECORD - NONCE - TAG - 1;

/// Why an archive does not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileError {
    NotABackup,
    /// A later version of the program made the file.
    Newer,
    /// The file belongs to another recovery key.
    OtherKey,
    /// The file was cut or changed.
    Damaged,
    /// The disk or the folder failed, not the file.
    Io,
}

impl FileError {
    pub fn description(self) -> &'static str {
        match self {
            Self::NotABackup => "Not a tnom backup file",
            Self::Newer => {
                "This backup is from a newer tnom. Update tnom first"
            }
            Self::OtherKey => "These words are of another backup",
            Self::Damaged => "The backup file is damaged or not complete",
            Self::Io => "The backup file could not be read",
        }
    }
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description())
    }
}

impl std::error::Error for FileError {}

/// Writes an archive. A file with no `finish` reads as damaged.
pub struct Writer<W> {
    out: W,
    seal: Seal,
}

impl<W: Write> Writer<W> {
    pub fn new(mut out: W, keys: &BackupKeys) -> Result<Self> {
        let salt: [u8; SALT] = crate::vault::random_bytes()?;
        let header =
            [MAGIC.as_slice(), &VERSION.to_be_bytes(), &keys.id, &salt]
                .concat();
        out.write_all(&header)?;
        Ok(Self { out, seal: Seal::new(keys, &header, &salt) })
    }

    pub fn part(&mut self, plain: &[u8]) -> Result<()> {
        ensure!(plain.len() <= MAX_PART, "a part is too large");
        self.record(false, plain)
    }

    /// Writes the end of the file and gives the output back.
    pub fn finish(mut self) -> Result<W> {
        self.record(true, &[])?;
        Ok(self.out)
    }

    fn record(&mut self, last: bool, plain: &[u8]) -> Result<()> {
        let mut marked =
            Zeroizing::new(Vec::with_capacity(plain.len() + 1));
        marked.push(u8::from(last));
        marked.extend_from_slice(plain);
        let nonce: [u8; NONCE] = crate::vault::random_bytes()?;
        let aad = self.seal.aad();
        let sealed = self
            .seal
            .cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload { msg: &marked, aad: &aad },
            )
            .map_err(|_| anyhow!("seal failed"))?;
        let size = u32::try_from(NONCE + sealed.len())?;
        self.out.write_all(&size.to_be_bytes())?;
        self.out.write_all(&nonce)?;
        self.out.write_all(&sealed)?;
        self.seal.number += 1;
        Ok(())
    }
}

/// The key of one file, and the number of the next part.
struct Seal {
    cipher: XChaCha20Poly1305,
    header: [u8; 32],
    number: u64,
}

impl Seal {
    fn new(keys: &BackupKeys, header: &[u8], salt: &[u8]) -> Self {
        let mut hash = Sha256::new();
        hash.update(FILE_LABEL);
        hash.update(keys.archive.bytes());
        hash.update(salt);
        let key = Zeroizing::new(<[u8; 32]>::from(hash.finalize()));
        Self {
            cipher: XChaCha20Poly1305::new((&*key).into()),
            header: Sha256::digest(header).into(),
            number: 0,
        }
    }

    /// Binds a part to its file and to its place in the file.
    fn aad(&self) -> Vec<u8> {
        [PART_LABEL, &self.header, &self.number.to_be_bytes()].concat()
    }
}

/// Reads the parts of an archive in their order. It ends after the last
/// part or after the first error; only an end with no error means that
/// the file is complete.
pub struct Reader<R> {
    input: R,
    seal: Seal,
    done: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(
        mut input: R,
        keys: &BackupKeys,
    ) -> Result<Self, FileError> {
        let (mut header, id) = read_start(&mut input)?;
        if id != keys.id {
            return Err(FileError::OtherKey);
        }
        let mut salt = [0; SALT];
        fill(&mut input, &mut salt)?;
        header.extend_from_slice(&salt);
        let seal = Seal::new(keys, &header, &salt);
        Ok(Self { input, seal, done: false })
    }

    // The plain part, or none for the last one.
    fn record(&mut self) -> Result<Option<Zeroizing<Vec<u8>>>, FileError> {
        let mut size = [0; 4];
        fill(&mut self.input, &mut size)?;
        let size = u32::from_be_bytes(size) as usize;
        if !(NONCE + TAG + 1..=MAX_RECORD).contains(&size) {
            return Err(FileError::Damaged);
        }
        let mut record = vec![0; size];
        fill(&mut self.input, &mut record)?;
        let (nonce, sealed) = record.split_at(NONCE);
        let aad = self.seal.aad();
        let mut plain = self
            .seal
            .cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload { msg: sealed, aad: &aad },
            )
            .map(Zeroizing::new)
            .map_err(|_| FileError::Damaged)?;
        self.seal.number += 1;
        match plain.first() {
            Some(0) => {
                plain.drain(..1);
                Ok(Some(plain))
            }
            Some(1) if plain.len() == 1 => self.at_end().map(|()| None),
            _ => Err(FileError::Damaged),
        }
    }

    fn at_end(&mut self) -> Result<(), FileError> {
        match fill(&mut self.input, &mut [0]) {
            Err(FileError::Damaged) => Ok(()),
            Err(error) => Err(error),
            Ok(()) => Err(FileError::Damaged),
        }
    }
}

impl<R: Read> Iterator for Reader<R> {
    type Item = Result<Zeroizing<Vec<u8>>, FileError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let part = self.record().transpose();
        self.done = !matches!(part, Some(Ok(_)));
        part
    }
}

/// The ID of the recovery key that a file belongs to.
pub fn read_key_id(input: &mut impl Read) -> Result<[u8; 8], FileError> {
    read_start(input).map(|(_, id)| id)
}

// The header up to the salt, and the key ID in it.
fn read_start(
    input: &mut impl Read,
) -> Result<(Vec<u8>, [u8; 8]), FileError> {
    let mut magic = [0; 8];
    fill(input, &mut magic).map_err(|error| match error {
        FileError::Damaged => FileError::NotABackup,
        error => error,
    })?;
    if magic != *MAGIC {
        return Err(FileError::NotABackup);
    }
    let mut version = [0; 2];
    fill(input, &mut version)?;
    match u16::from_be_bytes(version) {
        VERSION => {}
        0 => return Err(FileError::Damaged),
        _ => return Err(FileError::Newer),
    }
    let mut id = [0; 8];
    fill(input, &mut id)?;
    Ok(([magic.as_slice(), &version, &id].concat(), id))
}

// An early end is damage; another failure is of the disk.
fn fill(input: &mut impl Read, room: &mut [u8]) -> Result<(), FileError> {
    input.read_exact(room).map_err(|error| match error.kind() {
        ErrorKind::UnexpectedEof => FileError::Damaged,
        _ => FileError::Io,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::RecoveryKey;

    const HEADER: usize = 8 + 2 + 8 + 32;

    fn keys(byte: u8) -> BackupKeys {
        RecoveryKey::from_bytes([byte; 32]).keys()
    }

    fn file(parts: &[&[u8]]) -> Vec<u8> {
        let mut writer = Writer::new(Vec::new(), &keys(1)).unwrap();
        for part in parts {
            writer.part(part).unwrap();
        }
        writer.finish().unwrap()
    }

    fn read(bytes: &[u8]) -> Result<Vec<Vec<u8>>, FileError> {
        Reader::new(bytes, &keys(1))?
            .map(|part| part.map(|part| part.to_vec()))
            .collect()
    }

    // The ranges of the records in a file, the length included.
    fn records(bytes: &[u8]) -> Vec<std::ops::Range<usize>> {
        let (mut at, mut found) = (HEADER, Vec::new());
        while at < bytes.len() {
            let size: [u8; 4] = bytes[at..at + 4].try_into().unwrap();
            let end = at + 4 + u32::from_be_bytes(size) as usize;
            found.push(at..end);
            at = end;
        }
        found
    }

    #[test]
    fn a_file_reads_back() {
        for parts in [vec![], vec!["one"], vec!["one", "", "three"]] {
            let bytes: Vec<&[u8]> =
                parts.iter().map(|part| part.as_bytes()).collect();
            let file = file(&bytes);
            assert_eq!(read(&file).unwrap(), bytes);
            assert_eq!(read_key_id(&mut &file[..]), Ok(keys(1).id));
            assert_eq!(records(&file).len(), parts.len() + 1);
        }
    }

    #[test]
    fn a_file_shows_no_text_and_two_files_differ() {
        let text = b"a text that nobody may read".as_slice();
        let (one, two) = (file(&[text]), file(&[text]));
        assert!(!one.windows(text.len()).any(|part| part == text));
        assert_ne!(one[18..], two[18..]);
    }

    #[test]
    fn the_largest_part_fits_and_a_larger_one_does_not() {
        let largest = vec![7; MAX_PART];
        assert_eq!(read(&file(&[&largest])).unwrap(), [largest]);
        let mut writer = Writer::new(Vec::new(), &keys(1)).unwrap();
        assert!(writer.part(&vec![7; MAX_PART + 1]).is_err());
    }

    #[test]
    fn a_changed_byte_is_damage() {
        let good = file(&[b"one", b"two"]);
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 2;
            let expected = match at {
                0..=7 => FileError::NotABackup,
                8..=9 => FileError::Newer,
                10..=17 => FileError::OtherKey,
                _ => FileError::Damaged,
            };
            assert_eq!(read(&bad), Err(expected), "byte {at}");
        }
    }

    #[test]
    fn a_cut_file_is_damage() {
        let good = file(&[b"one", b"two"]);
        for length in 0..good.len() {
            let expected = match length {
                0..=7 => FileError::NotABackup,
                _ => FileError::Damaged,
            };
            let cut = read(&good[..length]);
            assert_eq!(cut, Err(expected), "length {length}");
        }
    }

    #[test]
    fn data_after_the_end_is_damage() {
        let mut bytes = file(&[b"one"]);
        bytes.push(0);
        assert_eq!(read(&bytes), Err(FileError::Damaged));
    }

    #[test]
    fn parts_cannot_change_places() {
        let good = file(&[b"one", b"two"]);
        let place = records(&good);
        let swapped = [
            &good[..HEADER],
            &good[place[1].clone()],
            &good[place[0].clone()],
            &good[place[2].clone()],
        ]
        .concat();
        assert_eq!(read(&swapped), Err(FileError::Damaged));
    }

    #[test]
    fn a_part_of_another_file_does_not_open() {
        let (one, two) = (file(&[b"one"]), file(&[b"two"]));
        let place = records(&one);
        assert_eq!(place, records(&two));
        let mixed = [
            &one[..HEADER],
            &two[place[0].clone()],
            &one[place[1].clone()],
        ]
        .concat();
        assert_eq!(read(&mixed), Err(FileError::Damaged));
    }

    #[test]
    fn a_huge_length_allocates_nothing() {
        let mut bytes = file(&[]);
        bytes.truncate(HEADER);
        bytes.extend_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(read(&bytes), Err(FileError::Damaged));
    }

    #[test]
    fn the_reader_stops_after_an_error() {
        let mut bytes = file(&[b"one", b"two"]);
        let place = records(&bytes);
        bytes[place[0].end - 1] ^= 1;
        let mut reader = Reader::new(&bytes[..], &keys(1)).unwrap();
        assert!(matches!(reader.next(), Some(Err(FileError::Damaged))));
        assert!(reader.next().is_none());
    }

    #[test]
    fn a_read_error_is_no_damage() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("a disk"))
            }
        }
        let good = file(&[b"one"]);
        let input = good[..HEADER + 2].chain(Broken);
        let mut reader = Reader::new(input, &keys(1)).unwrap();
        assert!(matches!(reader.next(), Some(Err(FileError::Io))));
        assert_eq!(read_key_id(&mut Broken), Err(FileError::Io));
    }
}
