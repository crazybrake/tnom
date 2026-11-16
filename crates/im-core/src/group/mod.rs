//! Groups: an identity and a server log for each chat.

pub mod contact;
pub mod device;
pub mod extension;
pub mod identity;
pub mod link_code;
pub mod rules;
pub mod self_state;

pub use device::{DeviceChange, Roster};
pub use extension::{
    valid_title, GroupKind, GroupState, InviteKind, InviteRecord, Rights,
    Role, EXTENSION_TYPE,
};
pub use identity::{forget_signer, load_signer, new_identity, MemberId};
pub use rules::{check, may_approve, Change, RuleError};
pub use self_state::{DeviceEntry, SelfState, SELF_EXTENSION_TYPE};

use im_wire::{LogId, Token};
use serde::{Deserialize, Serialize};

/// The place of an answer in a join box: the box, the number of the
/// post, and the read token that hashes to the `answer_hash` of the
/// post. The number is 0 until the server took the post.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerRef {
    pub join_box: LogId,
    pub number: u64,
    pub read: Token,
}

impl Default for AnswerRef {
    /// All zero: the form that a stored join of before the answer slots
    /// loads as. A zero read token is never a real one.
    fn default() -> Self {
        Self {
            join_box: im_wire::Fixed([0; 32]),
            number: 0,
            read: im_wire::Fixed([0; 32]),
        }
    }
}

/// The address and tokens of one server log.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogRef {
    pub log: LogId,
    pub read: Token,
    pub write: Token,
}
