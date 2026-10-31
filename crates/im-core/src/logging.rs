//! Log support with no dependency on a log writer.

use crate::vault::random_bytes;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

const HASH_BYTES: usize = 6;

static KEY: OnceLock<[u8; 16]> = OnceLock::new();

/// A short hash for one value and one key.
pub fn hash_with(key: &[u8], bytes: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(key);
    hash.update(bytes);
    hex::encode(&hash.finalize()[..HASH_BYTES])
}

/// A short hash for logs. The key is new in each process, so that two runs
/// cannot be linked and a known name cannot be tested against a log.
pub fn id_hash(bytes: &[u8]) -> String {
    let key = KEY.get_or_init(|| random_bytes().unwrap_or([0; 16]));
    hash_with(key, bytes)
}
