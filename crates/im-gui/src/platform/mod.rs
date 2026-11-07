//! The part of the OS that the GUI needs: the Keychain with Touch ID.
use std::path::Path;
use zeroize::Zeroizing;

pub mod fake;
pub mod macos;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeychainError {
    NotFound,
    Cancelled,
    Invalidated,
    Failed,
}

pub trait Platform: 'static {
    /// Shows the Touch ID prompt, then reads the saved password.
    fn read_password(
        &self,
        profile: &Path,
    ) -> Result<Zeroizing<String>, KeychainError>;
    fn save_password(
        &self,
        profile: &Path,
        password: &str,
    ) -> Result<(), KeychainError>;
    fn delete_password(&self, profile: &Path);
}
