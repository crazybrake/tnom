use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};

pub fn verification_code(
    local: &[u8; 32],
    peer: &[u8; 32],
) -> Result<String> {
    ensure!(local != peer, "identical peer keys are invalid");
    let (first, second) =
        if local < peer { (local, peer) } else { (peer, local) };
    let mut hash = Sha256::new();
    hash.update(b"im-peer-verification-v1\0");
    hash.update(first);
    hash.update(second);
    let value = hex::encode(hash.finalize());
    Ok(value
        .as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join(" "))
}
