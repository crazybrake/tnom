use crate::Exit;
use clap::{error::ErrorKind, ArgAction, Args, Command, FromArgMatches};

pub const VERSION: &str =
    concat!(env!("CARGO_PKG_VERSION"), " (", env!("IM_COMMIT"), ")");

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum LogFormat {
    Text,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

#[derive(Args, Debug)]
pub struct CommonArgs {
    /// More log output: info, debug, or trace. Logs have no user data
    #[arg(short, long, action = ArgAction::Count)]
    pub verbose: u8,
    /// Log only errors
    #[arg(short, long, conflicts_with = "verbose")]
    pub quiet: bool,
    /// Write the log to this file, with mode 0600
    #[arg(long, value_name = "PATH")]
    pub log_file: Option<std::path::PathBuf>,
    /// Log format
    #[arg(
        long,
        value_enum,
        default_value = "text",
        value_name = "FORMAT"
    )]
    pub log_format: LogFormat,
    /// When to use color. NO_COLOR is also respected
    #[arg(long, value_enum, default_value = "auto", value_name = "WHEN")]
    pub color: ColorChoice,
    /// Read the password from this file descriptor
    #[arg(long, value_name = "N")]
    pub password_fd: Option<i32>,
    /// Print shell completion and exit
    #[arg(long, value_name = "SHELL")]
    pub completions: Option<clap_complete::Shell>,
    /// Print the manual page and exit
    #[arg(long)]
    pub man: bool,
}

fn reason(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::UnknownArgument => "unknown option",
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            "invalid value"
        }
        ErrorKind::MissingRequiredArgument => "missing option",
        ErrorKind::ArgumentConflict => "conflicting options",
        ErrorKind::InvalidSubcommand => "unknown argument",
        _ => "invalid arguments",
    }
}

/// Parses options. An error message never repeats a value, because the
/// value can be a secret that was typed by mistake.
pub fn parse_args<T: FromArgMatches>(command: Command) -> T {
    let parsed = command
        .try_get_matches()
        .and_then(|matches| T::from_arg_matches(&matches));
    match parsed {
        Ok(value) => value,
        Err(error) => match error.kind() {
            ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                let _ = error.print();
                Exit::Ok.exit()
            }
            kind => {
                eprintln!(
                    "Invalid arguments: {}; use --help",
                    reason(kind)
                );
                Exit::Usage.exit()
            }
        },
    }
}

/// Prints completion or the manual page, if the options ask for it.
pub fn print_meta(common: &CommonArgs, mut command: Command) -> bool {
    let mut out = std::io::stdout();
    if let Some(shell) = common.completions {
        let name = command.get_name().to_owned();
        clap_complete::generate(shell, &mut command, name, &mut out);
        return true;
    }
    if common.man {
        let page = clap_mangen::Man::new(command).render(&mut out);
        if page.is_err() {
            Exit::Internal.exit();
        }
        return true;
    }
    false
}

pub fn color_enabled(
    choice: ColorChoice,
    is_terminal: bool,
    no_color: bool,
) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => is_terminal && !no_color,
    }
}
