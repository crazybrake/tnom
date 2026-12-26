//! The recovery key and the archive of a profile. This module knows
//! nothing of the client: `client/backup.rs` joins the two.

pub mod file;
pub mod words;

pub use file::{read_key_id, FileError, Reader, Writer};
pub use words::{BackupKeys, RecoveryKey, Secret32, WordsError};
