use anyhow::Result;
use std::{
    fmt,
    fs::{File, OpenOptions},
    io,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

/// The name of the lock file in a profile.
pub const LOCK_FILE: &str = "profile.lock";

/// The profile is held by another client.
#[derive(Debug)]
pub struct ProfileBusy;

impl fmt::Display for ProfileBusy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "The profile is open in another client; close it first",
        )
    }
}

impl std::error::Error for ProfileBusy {}

/// Exclusive lock on a profile. The lock ends when the value is dropped.
#[derive(Debug)]
pub struct ProfileLock {
    _file: File,
}

impl ProfileLock {
    pub fn acquire(profile: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(profile.join(LOCK_FILE))?;
        // SAFETY: the descriptor is valid while `file` lives.
        let rc = unsafe {
            libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB)
        };
        if rc != 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::WouldBlock {
                return Err(ProfileBusy.into());
            }
            return Err(error.into());
        }
        Ok(Self { _file: file })
    }
}
