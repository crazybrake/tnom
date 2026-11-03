use crate::action::Action;
use zeroize::Zeroizing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Always,
    InChat,
    WithDebug,
}

#[derive(Debug)]
pub struct CommandSpec {
    pub name: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
    pub availability: Availability,
}

const fn spec(
    name: &'static str,
    args: &'static str,
    summary: &'static str,
    availability: Availability,
) -> CommandSpec {
    CommandSpec { name, args, summary, availability }
}

/// The only definition of command names, arguments, and descriptions.
pub const REGISTRY: &[CommandSpec] = &[
    spec("help", "[CMD]", "show commands", Availability::Always),
    spec("chats", "", "open the chat list", Availability::Always),
    spec("open", "NAME", "open a chat", Availability::Always),
    spec(
        "contact",
        "",
        "create a code for a new direct chat",
        Availability::Always,
    ),
    spec("join", "CODE", "accept an invitation", Availability::Always),
    spec("verify", "", "compare the identity code", Availability::InChat),
    spec(
        "rename",
        "NAME",
        "set the local name of this chat",
        Availability::InChat,
    ),
    spec("search", "TEXT", "search in this chat", Availability::InChat),
    spec(
        "status",
        "",
        "show connection, profile, and version",
        Availability::Always,
    ),
    spec("debug", "", "show debug data", Availability::WithDebug),
    spec("quit", "", "quit", Availability::Always),
];

const JOIN: &str = "/join";
const CODE_PREFIX: &str = "im1:";

// A copied code can start with white space or a panel border.
fn without_frame(input: &str) -> &str {
    input.trim_start_matches(|c: char| c.is_whitespace() || c == '│')
}

// The text after the command name, if the input is a join command.
fn join_rest(input: &str) -> Option<&str> {
    let text = without_frame(input);
    let name = text.get(..JOIN.len())?;
    let rest = &text[JOIN.len()..];
    let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
    (name.eq_ignore_ascii_case(JOIN) && ends).then_some(rest)
}

/// True for text that holds an invitation code, on any number of lines.
/// Such text is never stored as a draft and never sent as a message.
pub fn is_secret_text(input: &str) -> bool {
    join_rest(input).is_some()
        || without_frame(input).starts_with(CODE_PREFIX)
}

// A code copied from a panel can hold line breaks and box characters.
fn parse_join(rest: &str) -> Parsed {
    let code: Zeroizing<String> = Zeroizing::new(
        rest.chars().filter(|c| !c.is_whitespace() && *c != '│').collect(),
    );
    if code.is_empty() {
        match find("join") {
            Some(spec) => Parsed::Usage(spec),
            None => Parsed::Empty,
        }
    } else {
        Parsed::Run(Action::Join(code))
    }
}

pub enum Parsed {
    Empty,
    Text(Zeroizing<String>),
    Run(Action),
    Unknown(String),
    Usage(&'static CommandSpec),
}

fn find(name: &str) -> Option<&'static CommandSpec> {
    REGISTRY.iter().find(|spec| spec.name == name)
}

fn run(spec: &'static CommandSpec, rest: &str) -> Parsed {
    let single = !rest.contains(char::is_whitespace);
    let action = match (spec.name, rest.is_empty()) {
        ("help", true) => Action::Help(None),
        ("help", false) if single => Action::Help(Some(rest.to_owned())),
        ("chats", true) => Action::ShowChats,
        ("open", false) => Action::Open(rest.to_owned()),
        ("contact", true) => Action::Contact,
        ("verify", true) => Action::ShowVerify,
        ("rename", false) => Action::Rename(rest.to_owned()),
        ("search", false) => Action::Search(rest.to_owned()),
        ("status", true) => Action::Status,
        ("debug", true) => Action::Debug,
        ("quit", true) => Action::Quit,
        _ => return Parsed::Usage(spec),
    };
    Parsed::Run(action)
}

/// Only one line of text can be a command. A text with line breaks that
/// starts with `/` is a message, so that a paste cannot run a command.
/// `/join` is the exception: its code is a secret that must never become a
/// message, and a copied code can have line breaks.
pub fn parse(input: &str) -> Parsed {
    if input.trim().is_empty() {
        return Parsed::Empty;
    }
    if let Some(rest) = join_rest(input) {
        return parse_join(rest);
    }
    if without_frame(input).starts_with(CODE_PREFIX) {
        return parse_join("");
    }
    if let Some(text) = input.strip_prefix("//") {
        return Parsed::Text(Zeroizing::new(format!("/{text}")));
    }
    let Some(command) = input.strip_prefix('/') else {
        return Parsed::Text(Zeroizing::new(input.to_owned()));
    };
    if input.contains('\n') {
        return Parsed::Text(Zeroizing::new(input.to_owned()));
    }
    let (name, rest) =
        command.split_once(char::is_whitespace).unwrap_or((command, ""));
    match find(name) {
        Some(spec) => run(spec, rest.trim()),
        None => Parsed::Unknown(name.to_owned()),
    }
}

/// Commands to show while the user types the command name.
pub fn suggestions(
    input: &str,
    in_chat: bool,
    debug: bool,
) -> Vec<&'static CommandSpec> {
    let Some(prefix) = input.strip_prefix('/') else {
        return Vec::new();
    };
    if prefix.contains(char::is_whitespace) {
        return Vec::new();
    }
    REGISTRY
        .iter()
        .filter(|spec| spec.name.starts_with(prefix))
        .filter(|spec| match spec.availability {
            Availability::Always => true,
            Availability::InChat => in_chat,
            Availability::WithDebug => debug,
        })
        .collect()
}

pub fn usage(spec: &CommandSpec) -> String {
    if spec.args.is_empty() {
        format!("/{}", spec.name)
    } else {
        format!("/{} {}", spec.name, spec.args)
    }
}

pub fn help_lines() -> Vec<String> {
    REGISTRY
        .iter()
        .map(|spec| format!("{:<16}{}", usage(spec), spec.summary))
        .collect()
}
