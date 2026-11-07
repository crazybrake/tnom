//! The only definition of user-visible product names.
//!
//! Format identifiers such as `im1:` are not product names.
//! A rename keeps them, so existing data stays valid.

pub const NAME: &str = "im";
pub const SERVER_NAME: &str = "imd";
pub const DISPLAY_NAME: &str = "im";
pub const PROFILE_ENV: &str = "IM_PROFILE";
pub const LOG_ENV: &str = "IM_LOG";
/// Setup values that the client takes only with `--debug`.
pub const DEBUG_ENDPOINT_ENV: &str = "IM_DEBUG_ENDPOINT";
pub const DEBUG_PIN_ENV: &str = "IM_DEBUG_PIN";
pub const DEBUG_ENROLLMENT_ENV: &str = "IM_DEBUG_ENROLLMENT";
pub const SERVER_PROFILE_ENV: &str = "IMD_PROFILE";
pub const SERVER_LOG_ENV: &str = "IMD_LOG";
pub const LISTEN_ENV: &str = "IMD_LISTEN";
pub const PUBLIC_ENDPOINT_ENV: &str = "IMD_PUBLIC_ENDPOINT";
pub const DEFAULT_LISTEN: &str = "127.0.0.1:7443";
