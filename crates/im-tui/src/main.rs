use clap::{Command, CommandFactory, Parser};
use im_cli::{
    color_enabled, init_logs, parse_args, print_meta, read_password_fd,
    CommonArgs, Exit, VERSION,
};
use im_core::paths::{client_profile, ensure_parent, Env, ProfileError};
use im_core::{brand, client::Bridges, vault::harden_process};
use im_tui::app::{self, RunOptions};
use im_tui::setup::SetupPresets;
use std::ffi::OsString;
use std::io::IsTerminal;
use zeroize::Zeroizing;

/// Trust No One Messenger: the terminal client
#[derive(Parser, Debug)]
#[command(name = brand::NAME, version = VERSION)]
struct Cli {
    /// Profile name or path. A name stays visible on disk, so do not use
    /// a personal name
    #[arg(
        short,
        long,
        env = brand::PROFILE_ENV,
        value_name = "NAME-OR-PATH",
        hide_env_values = true
    )]
    profile: Option<OsString>,
    /// Enable the /debug panel, and take the endpoint, TLS pin, and
    /// enrollment secret of a new profile from TNOM_DEBUG_ENDPOINT,
    /// TNOM_DEBUG_PIN, and TNOM_DEBUG_ENROLLMENT
    #[arg(long)]
    debug: bool,
    /// Report terminal capabilities and exit
    #[arg(long)]
    check_terminal: bool,
    /// Reach onion servers through the built-in Snowflake bridge; the
    /// profile keeps this choice
    #[arg(long, conflicts_with = "bridges")]
    snowflake: bool,
    /// Reach onion servers through the bridges of FILE: one obfs4 or
    /// webtunnel line each, # starts a comment; the profile keeps them
    #[arg(long, value_name = "FILE")]
    bridges: Option<std::path::PathBuf>,
    /// Make a new profile from a backup FILE and come back into its
    /// chats; the program then asks for the 24 recovery words
    #[arg(long, value_name = "FILE")]
    restore: Option<std::path::PathBuf>,
    #[command(flatten)]
    common: CommonArgs,
}

fn command(env: &Env) -> Command {
    let default = match client_profile(None, env) {
        Ok(path) => path.display().to_string(),
        Err(_) => "unknown; set HOME or use --profile".to_owned(),
    };
    Cli::command().after_help(format!("Default profile: {default}"))
}

// The setup values of debug mode. An empty value counts as none.
fn presets() -> SetupPresets {
    let read = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    SetupPresets {
        endpoint: read(brand::DEBUG_ENDPOINT_ENV),
        pin: read(brand::DEBUG_PIN_ENV).map(Zeroizing::new),
        enrollment: read(brand::DEBUG_ENROLLMENT_ENV).map(Zeroizing::new),
    }
}

fn run() -> Exit {
    let env = Env::current();
    let cli: Cli = parse_args(command(&env));
    if print_meta(&cli.common, command(&env)) {
        return Exit::Ok;
    }
    let bridges = if cli.snowflake {
        Some(Bridges::Snowflake)
    } else if let Some(file) = &cli.bridges {
        let Ok(text) = std::fs::read_to_string(file) else {
            eprintln!("The bridges file could not be read");
            return Exit::Usage;
        };
        match im_app::commands::read_bridges(&text) {
            Ok(bridges) => Some(bridges),
            Err(problem) => {
                eprintln!("{}", problem.description());
                return Exit::Usage;
            }
        }
    } else {
        None
    };
    let unread = |file: &std::path::PathBuf| {
        !file.is_file() || std::fs::File::open(file).is_err()
    };
    if cli.restore.as_ref().is_some_and(unread) {
        eprintln!("The backup file could not be read");
        return Exit::Usage;
    }
    let profile = match client_profile(cli.profile.as_deref(), &env) {
        Ok(profile) => profile,
        Err(ProfileError::MissingHome) => {
            eprintln!("HOME is not set; set HOME or use --profile PATH");
            return Exit::Config;
        }
        Err(ProfileError::BadName) => {
            eprintln!("Invalid profile name");
            return Exit::Usage;
        }
    };
    let stderr_free = !std::io::stderr().is_terminal();
    let _logs = match init_logs(&cli.common, brand::LOG_ENV, stderr_free) {
        Ok(guard) => guard,
        Err(Exit::Usage) => {
            eprintln!("Use --log-file with -v on a terminal");
            return Exit::Usage;
        }
        Err(exit) => {
            eprintln!("The log file could not open");
            return exit;
        }
    };
    if harden_process().is_err() {
        eprintln!("Process protection could not start");
        return Exit::Internal;
    }
    let is_terminal =
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if !is_terminal {
        eprintln!("This program needs a terminal");
        return Exit::Unavailable;
    }
    if cli.check_terminal {
        return match im_tui::terminal::report() {
            Ok(report) => {
                print!("{report}");
                Exit::Ok
            }
            Err(_) => Exit::Unavailable,
        };
    }
    #[cfg(debug_assertions)]
    if let Some(value) = std::env::var_os("IM_TEST_PANIC") {
        app::install_panic_hook();
        let _guard = im_tui::terminal::TerminalGuard::start();
        panic!("{}", value.to_string_lossy());
    }
    let password = match cli.common.password_fd {
        Some(fd) => match read_password_fd(fd) {
            Ok(password) => Some(password),
            Err(exit) => {
                eprintln!("The password descriptor could not be read");
                return exit;
            }
        },
        None => None,
    };
    if ensure_parent(&profile).is_err() {
        eprintln!("The profile directory could not be created");
        return Exit::NoPermission;
    }
    let color = color_enabled(
        cli.common.color,
        true,
        std::env::var_os("NO_COLOR").is_some(),
    );
    let presets = if cli.debug { presets() } else { Default::default() };
    let options = RunOptions {
        debug: cli.debug,
        color,
        password,
        presets,
        bridges,
        restore: cli.restore,
    };
    match app::run(profile, options) {
        Ok(()) => Exit::Ok,
        Err(_) => {
            eprintln!(
                "Client failed; check profile and terminal settings"
            );
            Exit::Internal
        }
    }
}

fn main() {
    run().exit();
}
