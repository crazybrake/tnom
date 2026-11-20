mod symbols;

pub use symbols::{
    request_symbols, symbols_of_code, verification_symbols, SYMBOLS,
};

use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};

/// SHA-256 over the domain and the two keys in byte order.
fn verification_hash(
    local: &[u8; 32],
    peer: &[u8; 32],
) -> Result<[u8; 32]> {
    ensure!(local != peer, "identical peer keys are invalid");
    let (first, second) =
        if local < peer { (local, peer) } else { (peer, local) };
    let mut hash = Sha256::new();
    hash.update(b"im-peer-verification-v1\0");
    hash.update(first);
    hash.update(second);
    Ok(hash.finalize().into())
}

pub fn verification_code(
    local: &[u8; 32],
    peer: &[u8; 32],
) -> Result<String> {
    let value = hex::encode(verification_hash(local, peer)?);
    Ok(value
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" "))
}
