//! The only definition of user-visible product names.
//!
//! Format identifiers such as the key domains (`im-code-envelope-v1`),
//! the code magics, and the crate names are not product names. A rename
//! keeps them, so the formats stay valid.

pub const NAME: &str = "tnom";
pub const SERVER_NAME: &str = "tnomd";
pub const GUI_NAME: &str = "tnom-gui";
pub const DISPLAY_NAME: &str = "tnom";
pub const FULL_NAME: &str = "Trust No One Messenger";
/// The name of the macOS app in the Dock, in Cmd-Tab, and in the title
/// of its window.
pub const APP_NAME: &str = "Trust No One";
pub const PROFILE_ENV: &str = "TNOM_PROFILE";
pub const LOG_ENV: &str = "TNOM_LOG";
/// Setup values that the client takes only with `--debug`.
pub const DEBUG_ENDPOINT_ENV: &str = "TNOM_DEBUG_ENDPOINT";
pub const DEBUG_PIN_ENV: &str = "TNOM_DEBUG_PIN";
pub const DEBUG_ENROLLMENT_ENV: &str = "TNOM_DEBUG_ENROLLMENT";
pub const SERVER_PROFILE_ENV: &str = "TNOMD_PROFILE";
pub const SERVER_LOG_ENV: &str = "TNOMD_LOG";
pub const LISTEN_ENV: &str = "TNOMD_LISTEN";
pub const PUBLIC_ENDPOINT_ENV: &str = "TNOMD_PUBLIC_ENDPOINT";
pub const PASSWORD_FILE_ENV: &str = "TNOMD_PASSWORD_FILE";
/// The systemd credential that holds the password of the server.
pub const CREDENTIAL: &str = "tnomd-password";
/// The macOS Keychain service of the saved profile passwords.
pub const KEYCHAIN_SERVICE: &str = "tnom";
pub const DEFAULT_LISTEN: &str = "127.0.0.1:7443";
