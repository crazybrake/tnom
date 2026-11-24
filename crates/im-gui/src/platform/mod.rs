//! The part of the OS that the GUI needs: the Keychain with Touch ID.
use im_core::brand::APP_NAME;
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

/// Calls can wait for Touch ID, so the views run them on a background
/// task; the trait is `Send + Sync` for that.
pub trait Platform: Send + Sync + 'static {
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

/// The name of the app in the Dock, Cmd-Tab, and the window title:
/// `Trust No One: <profile>`, so that two clients of two profiles differ.
pub fn app_name(profile: &Path) -> String {
    match profile.file_name() {
        Some(name) => {
            format!("{APP_NAME}: {}", name.to_string_lossy())
        }
        None => APP_NAME.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_name_has_the_profile_name() {
        let profile = Path::new("/Users/a/.local/share/tnom/work");
        assert_eq!(app_name(profile), "Trust No One: work");
        assert_eq!(app_name(Path::new("/")), "Trust No One");
    }
}
