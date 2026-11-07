//! A hash chain over a group log. Members compare chain points, so that a
//! server that shows them different histories is seen.

use super::state::Chat;
use im_wire::{Fixed, Hash, Record};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The chain points that a client keeps to check the claims of others.
const MAX_POINTS: usize = 1024;

/// The chain value after one record. The default is the value before
/// the first record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ChainPoint {
    pub seq: u64,
    pub hash: Hash,
}

impl Default for ChainPoint {
    fn default() -> Self {
        Self { seq: 0, hash: Fixed([0; 32]) }
    }
}

/// `h(n) = SHA-256(h(n-1) || n || digest(n))`.
pub(super) fn next(previous: &Hash, seq: u64, digest: &Hash) -> Hash {
    let mut hasher = Sha256::new();
    hasher.update(previous.0);
    hasher.update(seq.to_be_bytes());
    hasher.update(digest.0);
    Fixed(hasher.finalize().into())
}

/// True when the digest of a record with a payload is right.
pub(super) fn check_digest(record: &Record) -> bool {
    record.payload.as_ref().is_none_or(|payload| {
        Sha256::digest(payload.data()).as_slice() == record.digest.0
    })
}

/// Adds one record to the chain of a group.
pub(super) fn advance(chat: &mut Chat, record: &Record) {
    if !check_digest(record) {
        chat.history_differs = true;
    }
    let hash = next(&chat.chain.hash, record.seq, &record.digest);
    chat.chain = ChainPoint { seq: record.seq, hash };
    remember(chat);
}

/// Starts the chain of a new member at the point of its welcome.
pub(super) fn start(chat: &mut Chat, point: ChainPoint) {
    chat.chain = point;
    chat.chain_points.clear();
    remember(chat);
}

fn remember(chat: &mut Chat) {
    chat.chain_points.push(chat.chain.clone());
    if chat.chain_points.len() > MAX_POINTS {
        chat.chain_points.remove(0);
    }
}

/// Compares the chain point that the author of a record saw with the own
/// chain. A claim older than the kept points is not checked.
pub(super) fn check_claim(chat: &mut Chat, claim: &ChainPoint, seq: u64) {
    if claim.seq >= seq {
        chat.history_differs = true;
        return;
    }
    let Some(first) = chat.chain_points.first() else {
        return;
    };
    if claim.seq < first.seq {
        return;
    }
    let same = chat
        .chain_points
        .iter()
        .find(|point| point.seq == claim.seq)
        .is_some_and(|point| point.hash == claim.hash);
    if !same {
        chat.history_differs = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chain_matches_a_known_value() {
        let hash = next(&Fixed([0; 32]), 1, &Fixed([7; 32]));
        assert_eq!(
            hex::encode(hash.0),
            concat!(
                "704b191ecd5a8c781a0a1d64c4ff3137",
                "1e199df79a5597f7d68ee4469d8ad278"
            )
        );
    }
}
