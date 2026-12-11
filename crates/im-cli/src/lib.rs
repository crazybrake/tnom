//! Support that only executables need: options, logs, exit codes, and
//! password input. A later GUI does not depend on this crate.

mod args;
mod exit;
mod logging;
mod password;

pub use args::{
    color_enabled, parse_args, print_meta, ColorChoice, CommonArgs,
    LogFormat, VERSION,
};
pub use exit::Exit;
pub use logging::{init_logs, init_logs_from, level_filter, LogGuard};
pub use password::read_password_fd;
