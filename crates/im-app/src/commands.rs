use crate::action::Action;
use im_core::backup::RecoveryKey;
use im_core::client::NewDirect;
use im_core::client::{check_bridges, BridgeProblem, Bridges};
use im_core::codes::{code_magic, family_of, CodeFamily};
use im_core::group::{Rights, Role};
use im_core::server_code::SERVER_CODE_PREFIX;
use im_net::TorStatus;
use zeroize::Zeroizing;

pub const LINK_USES: u32 = 50;
pub const LINK_DAYS: u32 = 7;
pub const MAX_LINK_USES: u32 = 1000;
pub const MAX_LINK_DAYS: u32 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Always,
    InChat,
    InGroup,
    WithDebug,
}

/// Where the user types: it decides which commands make sense.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub chat: bool,
    pub group: bool,
    /// The own rights in the group.
    pub rights: Rights,
    /// An owner, or an admin with `invite`: it may decide requests.
    pub approver: bool,
    pub debug: bool,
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
        "[access] [--server ID] NAME [| NOTE]",
        "create a code for a new direct chat named NAME; the receiver \
         sees NOTE; access adds a right",
        Availability::Always,
    ),
    spec(
        "join",
        "CODE [NOTE]",
        "accept an invitation",
        Availability::Always,
    ),
    spec(
        "verify",
        "[MEMBER]",
        "compare the identity code",
        Availability::InChat,
    ),
    spec("group", "[--server ID] NAME", "create a group", Availability::Always),
    spec(
        "invite",
        "",
        "create a one-time code for this group",
        Availability::InGroup,
    ),
    spec(
        "link",
        "[uses=N] [days=N]",
        "reusable link",
        Availability::InGroup,
    ),
    spec("invites", "", "show the invitations", Availability::InGroup),
    spec("revoke", "N", "revoke an invitation", Availability::InGroup),
    spec("requests", "", "show join requests", Availability::InGroup),
    spec("approve", "N", "add a join request", Availability::InGroup),
    spec("reject", "N", "drop a join request", Availability::InGroup),
    spec("members", "", "show members and roles", Availability::InGroup),
    spec("role", "MEMBER ROLE", "change a role", Availability::InGroup),
    spec(
        "rights",
        "+RIGHT -RIGHT",
        "change admin rights",
        Availability::InGroup,
    ),
    spec("remove", "MEMBER", "remove a member", Availability::InGroup),
    spec("title", "NAME", "set the group title", Availability::InGroup),
    spec(
        "name",
        "[NAME]",
        "set or remove your name here",
        Availability::InGroup,
    ),
    spec(
        "alias",
        "MEMBER [NAME]",
        "set or remove a local alias",
        Availability::InGroup,
    ),
    spec(
        "leave",
        "[here]",
        "leave this group, or delete this direct chat; here: on this \
         device only, when its server does not answer",
        Availability::InChat,
    ),
    spec(
        "rename",
        "[NAME]",
        "set or reset the local name of this chat",
        Availability::InChat,
    ),
    spec("search", "TEXT", "search in this chat", Availability::InChat),
    spec(
        "status",
        "",
        "show connection, profile, and version",
        Availability::Always,
    ),
    spec(
        "enroll",
        "",
        "enter a new enrollment secret of the service",
        Availability::Always,
    ),
    spec("devices", "", "show your devices", Availability::Always),
    spec("saved", "", "open saved messages", Availability::Always),
    spec(
        "backup",
        "[key | words | folder PATH | now | later]",
        "show the backup or change it",
        Availability::Always,
    ),
    spec(
        "restore",
        "",
        "what happens after a restore",
        Availability::Always,
    ),
    spec(
        "setup",
        "",
        "set up a server after a restore",
        Availability::Always,
    ),
    spec(
        "device",
        "link | join CODE NAME | confirm | reject",
        "link another device",
        Availability::Always,
    ),
    spec(
        "access",
        "ask [NAME] | offer [NAME] | accept [NAME] | refuse [NAME] | cancel",
        "ask for access or give it",
        Availability::InChat,
    ),
    spec(
        "set",
        "[code-warning on|off]",
        "show the settings or change one",
        Availability::Always,
    ),
    spec(
        "tor",
        "[snowflake | no-snowflake | no-bridges | bridge LINE]",
        "show Tor or set its bridges",
        Availability::Always,
    ),
    spec("debug", "", "show debug data", Availability::WithDebug),
    spec("quit", "", "quit", Availability::Always),
];

const JOIN: &str = "/join";

// White space and box-drawing characters, as in a copied panel. The
// range is the same as in the server code cleanup.
fn is_frame(c: char) -> bool {
    c.is_whitespace() || ('\u{2500}'..='\u{257F}').contains(&c)
}

// A copied code can start with white space or a panel border.
fn without_frame(input: &str) -> &str {
    input.trim_start_matches(is_frame)
}

/// The first code in a text: the byte offset of its first word and the
/// strictest kind of all codes in the text. A code starts at each word
/// that starts with the `tnom:`, the `imv1:`, or the `ims1:` prefix, at
/// the start of a line or inside a sentence. It can go on over the next
/// words (a code wrapped over lines, or a panel copy with a border), and
/// the words lose their frame. The magic of each code decides its kind,
/// so that a code of each `tnom:` form is seen, an old plain code too.
fn find_code(input: &str) -> Option<(usize, SecretKind)> {
    let mut found: Option<(usize, SecretKind)> = None;
    let mut before = None;
    for (start, c) in input.char_indices() {
        // A code can follow a quote, a bracket, a backtick, or a word
        // and a colon (`code:tnom:`), not a base64url character.
        let at_word = before.is_none_or(|b: char| !is_code_char(b));
        before = Some(c);
        if !at_word || !starts_a_prefix(c) {
            continue;
        }
        let Some(kind) = code_at(&input[start..]) else {
            continue;
        };
        found = match found {
            Some((first, old)) => Some((first, old.max(kind))),
            None => Some((start, kind)),
        };
        if kind == SecretKind::LinkCode {
            break;
        }
    }
    found
}

// True when `c` is the first character of a code prefix.
fn starts_a_prefix(c: char) -> bool {
    [
        im_wire::envelope::PREFIX,
        im_wire::voucher::VOUCHER_PREFIX,
        SERVER_CODE_PREFIX,
    ]
    .iter()
    .any(|prefix| prefix.starts_with(c))
}

// The kind of a code that starts at the first word of `rest`, if any.
fn code_at(rest: &str) -> Option<SecretKind> {
    if rest.starts_with(SERVER_CODE_PREFIX)
        || rest.starts_with(im_wire::voucher::VOUCHER_PREFIX)
    {
        // A server code or an old voucher: each holds a right.
        return Some(SecretKind::RightCode);
    }
    let body = rest.strip_prefix(im_wire::envelope::PREFIX)?;
    // The capacity never grows, so no partial copy stays in freed memory.
    let mut joined = Zeroizing::new(String::with_capacity(MAX_JOIN_CODE));
    joined.push_str(im_wire::envelope::PREFIX);
    let mut plain_read = false;
    for word in body.split(is_frame).filter(|word| !word.is_empty()) {
        let tail = word.trim_start_matches(is_code_char).len();
        let part = &word[..word.len() - tail];
        if part.is_empty() || joined.len() + part.len() > MAX_JOIN_CODE {
            break;
        }
        joined.push_str(part);
        let chars = joined.len() - im_wire::envelope::PREFIX.len();
        // An old plain code shows its magic in its first characters; a
        // sealed code opens only at its own lengths.
        if !plain_read && chars >= PLAIN_MAGIC_CHARS {
            plain_read = true;
            if let Some(kind) = kind_of(&joined) {
                return Some(kind);
            }
        }
        if im_wire::envelope::is_sealed_length(chars) {
            if let Some(kind) = kind_of(&joined) {
                return Some(kind);
            }
        }
        if tail > 0 {
            // The word ends in other text: the code ends here.
            break;
        }
    }
    // A damaged or cut code: it does not open, but a receiver can
    // repair a few characters (the tag tells when), so it is a secret.
    looks_like_code(rest).then_some(SecretKind::ChatCode)
}

// The base64url characters of the magic of an old plain code.
const PLAIN_MAGIC_CHARS: usize = 12;

// The chat magics of a code with no right: a contact or a group code,
// of this version or older. Each other chat magic can hold a right.
const NO_RIGHT_MAGICS: [&[u8; 8]; 4] =
    [b"IMINV005", b"IMINV006", b"IMINV008", b"IMINV009"];

// The kind of a text that is one whole code, by its magic.
fn kind_of(text: &str) -> Option<SecretKind> {
    let magic = code_magic(text)?;
    Some(match family_of(&magic)? {
        CodeFamily::Link => SecretKind::LinkCode,
        CodeFamily::Voucher => SecretKind::RightCode,
        CodeFamily::Chat if NO_RIGHT_MAGICS.contains(&&magic) => {
            SecretKind::ChatCode
        }
        // A personal code, or a newer one that can hold a right.
        CodeFamily::Chat => SecretKind::RightCode,
    })
}

// The fewest base64url characters after `tnom:` that make a word a code
// that does not open. A short `tnom:` word is text.
const MIN_CODE_CHARS: usize = 64;

fn is_code_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

// True when `rest` starts with `tnom:` and at least `MIN_CODE_CHARS`
// base64url characters. The code is the first word; it goes on over
// the next lines (without their frame) while it fills each line, as a
// wrapped code or a panel copy does.
fn looks_like_code(rest: &str) -> bool {
    let Some(body) = rest.strip_prefix(im_wire::envelope::PREFIX) else {
        return false;
    };
    let mut count = 0;
    for (index, line) in body.split('\n').enumerate() {
        let line = line.trim_matches(is_frame);
        let word = line.split(is_frame).next().unwrap_or("");
        let chars = word.chars().take_while(|c| is_code_char(*c)).count();
        count += chars;
        if count >= MIN_CODE_CHARS {
            return true;
        }
        if (chars == 0 && index > 0) || chars != line.chars().count() {
            return false;
        }
    }
    false
}

/// The invitation code in a text, with no frame, white space, or
/// `/join`. The code starts at the first word that starts a code (by
/// its magic) and can go on over the next lines; with no such word, all
/// the text is the code.
pub fn invitation_code(input: &str) -> Zeroizing<String> {
    code_from(join_rest(input).unwrap_or(input))
}

/// A pasted code with no frame and no white space.
pub fn code_from(rest: &str) -> Zeroizing<String> {
    let start = find_code(rest).map_or(0, |(start, _)| start);
    // The capacity never grows, so no partial copy stays in freed memory.
    let mut code = Zeroizing::new(String::with_capacity(rest.len()));
    for c in rest[start..].chars().filter(|c| !is_frame(*c)) {
        code.push(c);
    }
    code
}

/// The code of a join text and the note after it. The code starts at
/// the first word with the `tnom:` prefix and takes the next words until
/// they read as a code; the rest of the words is the note. With no such
/// code the whole text is the code and there is no note. An empty note
/// is no note.
pub fn code_and_note(rest: &str) -> (Zeroizing<String>, Option<String>) {
    use im_core::client::{preview_code, JoinProblem};
    let words: Vec<&str> =
        rest.split(is_frame).filter(|word| !word.is_empty()).collect();
    if let Some(first) =
        words.iter().position(|w| w.starts_with(im_wire::envelope::PREFIX))
    {
        // The capacity never grows, so no partial copy stays in freed
        // memory.
        let mut code = Zeroizing::new(String::with_capacity(
            rest.len().min(MAX_JOIN_CODE + 1),
        ));
        for (index, word) in words.iter().enumerate().skip(first) {
            if code.len() + word.len() > MAX_JOIN_CODE {
                break;
            }
            code.push_str(word);
            let end = match preview_code(&code) {
                Ok(_) => true,
                // The magic of a newer or older code or of a link code
                // shows at once, so the first word names the code and a wrapped code of
                // this kind is not joined; its problem shows.
                Err(
                    JoinProblem::Newer
                    | JoinProblem::Unsupported
                    | JoinProblem::LinkCode,
                ) => index == first,
                Err(_) => false,
            };
            if end {
                let note = words[index + 1..].join(" ");
                return (code, (!note.is_empty()).then_some(note));
            }
        }
    }
    (code_from(rest), None)
}

// The longest code that a person can paste.
const MAX_JOIN_CODE: usize = 4096;

// The text after the command name, if the input is a join command.
fn join_rest(input: &str) -> Option<&str> {
    let text = without_frame(input);
    let name = text.get(..JOIN.len())?;
    let rest = &text[JOIN.len()..];
    let ends = rest.is_empty() || rest.starts_with(char::is_whitespace);
    (name.eq_ignore_ascii_case(JOIN) && ends).then_some(rest)
}

/// The kind of secret that a text holds, from the weakest to the
/// strictest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SecretKind {
    /// A contact or a group code with no right, or a damaged or cut
    /// `tnom:` code. It can go into a chat after a warning.
    ChatCode,
    /// A code with a right to a server: a personal invitation, a
    /// voucher, or a server code. It can go into a chat after a
    /// stronger warning.
    RightCode,
    /// A device link code: it never goes into a chat.
    LinkCode,
    /// The 24 words of a recovery key: they never go into a chat.
    RecoveryWords,
}

/// The reason to refuse a command line that holds a code.
pub const COMMAND_CODE_REFUSED: &str =
    "A command cannot carry a code; use /join CODE";

/// The reason to refuse a bare device link code.
pub const LINK_CODE_REFUSED: &str =
    "This is a device link code. Use it on your new device.";

/// The strictest kind of code in a text, on any number of lines and at
/// any place in a sentence. Such text is never stored as a draft.
pub fn secret_kind(input: &str) -> Option<SecretKind> {
    if RecoveryKey::parse(input).is_ok() {
        return Some(SecretKind::RecoveryWords);
    }
    find_code(input).map(|(_, kind)| kind)
}

/// Why a text of this kind never goes into a chat, if it never goes.
pub fn never_sent(kind: SecretKind) -> Option<&'static str> {
    match kind {
        SecretKind::LinkCode => Some(LINK_CODE_REFUSED),
        SecretKind::RecoveryWords => Some(RECOVERY_WORDS_REFUSED),
        SecretKind::ChatCode | SecretKind::RightCode => None,
    }
}

pub const RECOVERY_WORDS_REFUSED: &str =
    "These are your recovery words. Never send them to a person";

/// The warning before a code goes into a chat, or none for a code that
/// never goes. `members` is the number of the other members of a group;
/// none for a direct chat. `chat` is a clean label.
pub fn code_warning(
    kind: SecretKind,
    chat: &str,
    members: Option<usize>,
) -> Option<String> {
    let chat = match members {
        Some(count) => format!("the {count} members of {chat}"),
        None => chat.to_owned(),
    };
    match kind {
        SecretKind::ChatCode => {
            Some(format!("This is an invitation code. Send it to {chat}?"))
        }
        SecretKind::RightCode => Some(format!(
            "This code gives access to your server. Anyone in {chat} \
             can use it first. Send it?"
        )),
        SecretKind::LinkCode | SecretKind::RecoveryWords => None,
    }
}

/// A text with a code, a `/join` line, or a `/device join` line. It is
/// never stored as a draft or kept in the input history.
pub fn is_secret_text(input: &str) -> bool {
    secret_kind(input).is_some()
        || join_rest(input).is_some()
        || device_join_rest(input).is_some()
}

const DEVICE_JOIN: &str = "/device";

// The text after `/device join`, which holds a link code.
fn device_join_rest(input: &str) -> Option<&str> {
    let text = without_frame(input);
    let name = text.get(..DEVICE_JOIN.len())?;
    let rest = &text[DEVICE_JOIN.len()..];
    if !name.eq_ignore_ascii_case(DEVICE_JOIN)
        || !rest.starts_with(char::is_whitespace)
    {
        return None;
    }
    let rest = rest.trim_start();
    let word = rest.split_whitespace().next()?;
    let tail = &rest[word.len()..];
    (word.eq_ignore_ascii_case("join")
        && (tail.is_empty() || tail.starts_with(char::is_whitespace)))
    .then_some(tail)
}

// `/device` words: the code is the first word, the name is the rest.
fn device_action(rest: &str) -> Option<Action> {
    let trimmed = rest.trim();
    match trimmed {
        "link" => return Some(Action::StartLink),
        "confirm" => return Some(Action::ConfirmLink(true)),
        "reject" => return Some(Action::ConfirmLink(false)),
        "history" => return Some(Action::AskHistory),
        _ => {}
    }
    if let Some(name) = trimmed.strip_prefix("remove ") {
        let name = name.trim();
        return (!name.is_empty())
            .then(|| Action::StartRemove(name.into()));
    }
    let tail = trimmed.strip_prefix("join")?;
    if !tail.starts_with(char::is_whitespace) {
        return None;
    }
    let tail = tail.trim_start();
    let word = tail.split_whitespace().next()?;
    let name = tail[word.len()..].trim();
    if name.is_empty() {
        return None;
    }
    Some(Action::JoinDevice {
        code: code_from(word),
        name: name.to_owned(),
    })
}

// A pasted `/device join` line can end with line breaks.
fn parse_device_join(rest: &str) -> Parsed {
    let words: Vec<&str> = rest.split_whitespace().collect();
    match device_action(&format!("join {}", words.join(" "))) {
        Some(action) => Parsed::Run(action),
        None => match find("device") {
            Some(spec) => Parsed::Usage(spec),
            None => Parsed::Empty,
        },
    }
}

// A code copied from a panel can hold line breaks and box characters.
fn parse_join(rest: &str) -> Parsed {
    let (code, note) = code_and_note(rest);
    if code.is_empty() {
        match find("join") {
            Some(spec) => Parsed::Usage(spec),
            None => Parsed::Empty,
        }
    } else {
        Parsed::Run(Action::Join(code, note))
    }
}

pub enum Parsed {
    Empty,
    Text(Zeroizing<String>),
    Run(Action),
    Unknown(String),
    Usage(&'static CommandSpec),
    /// A text that is never a message or a command; the reason is for
    /// the user.
    Refused(&'static str),
}

fn find(name: &str) -> Option<&'static CommandSpec> {
    REGISTRY.iter().find(|spec| spec.name == name)
}

fn number(text: &str) -> Option<usize> {
    text.parse().ok().filter(|value| *value > 0)
}

fn role(text: &str) -> Option<Role> {
    match text.to_ascii_lowercase().as_str() {
        "owner" => Some(Role::Owner),
        "admin" => Some(Role::Admin),
        "member" => Some(Role::Member),
        "reader" => Some(Role::Reader),
        _ => None,
    }
}

fn right(text: &str) -> Option<u8> {
    Some(match text.to_ascii_lowercase().as_str() {
        "send" => Rights::SEND,
        "invite" => Rights::INVITE,
        "remove" => Rights::REMOVE,
        "delete" => Rights::DELETE,
        "grant" => Rights::GRANT,
        "edit" => Rights::EDIT,
        _ => return None,
    })
}

fn link(rest: &str) -> Option<Action> {
    let (mut uses, mut days) = (LINK_USES, LINK_DAYS);
    for word in rest.split_whitespace() {
        if let Some(value) = word.strip_prefix("uses=") {
            uses = value.parse().ok()?;
        } else if let Some(value) = word.strip_prefix("days=") {
            days = value.parse().ok()?;
        } else if word != "approve" {
            // "approve" is an old word: each link needs approval now.
            return None;
        }
    }
    let valid = (1..=MAX_LINK_USES).contains(&uses)
        && (1..=MAX_LINK_DAYS).contains(&days);
    valid.then_some(Action::Link { uses, days })
}

fn rights(rest: &str) -> Option<Action> {
    let changes = rest
        .split_whitespace()
        .map(|word| {
            let (add, name) = match word.split_at_checked(1)? {
                ("+", name) => (true, name),
                ("-", name) => (false, name),
                _ => return None,
            };
            Some((add, right(name)?))
        })
        .collect::<Option<Vec<_>>>()?;
    (!changes.is_empty()).then_some(Action::Rights(changes))
}

// Commands of groups, which take arguments with their own forms.
fn group_action(name: &str, rest: &str) -> Option<Option<Action>> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    Some(match (name, words.as_slice()) {
        ("group", [_, ..]) => {
            server_option(rest).and_then(|(server, title)| {
                if title.is_empty() {
                    return None;
                }
                Some(match server {
                    Some(id) => {
                        Action::CreateGroupOn(id, title.to_owned())
                    }
                    None => Action::CreateGroup(title.to_owned()),
                })
            })
        }
        ("invite", []) => Some(Action::Invite),
        ("link", _) => link(rest),
        ("invites", []) => Some(Action::ShowInvites),
        ("revoke", [n]) => number(n).map(Action::Revoke),
        ("requests", []) => Some(Action::ShowRequests),
        ("approve", [n]) => number(n).map(Action::Approve),
        ("reject", [n]) => number(n).map(Action::Reject),
        ("members", []) => Some(Action::ShowMembers),
        ("role", [member, value]) => role(value)
            .map(|role| Action::SetRole((*member).to_owned(), role)),
        ("rights", _) => rights(rest),
        ("remove", [member]) => Some(Action::Remove((*member).to_owned())),
        ("title", [_, ..]) => Some(Action::Title(rest.trim().to_owned())),
        ("name", []) => Some(Action::SetName(None)),
        ("name", [_, ..]) => {
            Some(Action::SetName(Some(rest.trim().to_owned())))
        }
        ("alias", [member]) => {
            Some(Action::Alias((*member).to_owned(), None))
        }
        ("alias", [member, ..]) => {
            let name = rest.trim()[member.len()..].trim().to_owned();
            Some(Action::Alias((*member).to_owned(), Some(name)))
        }
        ("leave", []) => Some(Action::Leave { confirmed: false }),
        ("leave", ["here"]) => Some(Action::DeleteHere),
        ("verify", []) => Some(Action::ShowVerify(None)),
        ("verify", [member]) => {
            Some(Action::ShowVerify(Some((*member).to_owned())))
        }
        (
            "group" | "invite" | "invites" | "revoke" | "requests"
            | "approve" | "reject" | "members" | "role" | "remove"
            | "leave" | "verify" | "title" | "alias",
            _,
        ) => None,
        _ => return None,
    })
}

// `/access` words. A name is the rest of the line.
fn access_action(rest: &str) -> Option<Action> {
    let (word, tail) =
        rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let name = tail.trim();
    let named = (!name.is_empty()).then(|| name.to_owned());
    match word {
        // No name: the other person of a direct chat.
        "ask" => Some(Action::AskAccess(name.to_owned())),
        "offer" => Some(Action::OfferAccess(name.to_owned())),
        "accept" => Some(Action::AnswerAsk(named, true)),
        "refuse" => Some(Action::AnswerAsk(named, false)),
        "cancel" => name.is_empty().then_some(Action::CancelAsk),
        _ => None,
    }
}

fn server_option(text: &str) -> Option<(Option<u32>, &str)> {
    let text = text.trim();
    let (word, rest) =
        text.split_once(char::is_whitespace).unwrap_or((text, ""));
    if word != "--server" {
        return Some((None, text));
    }
    let (id, rest) = rest.trim_start().split_once(char::is_whitespace)?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((Some(id.parse().ok()?), rest.trim_start()))
}

/// `/contact [access] NAME [| NOTE]`: the name is the text before a
/// `|` with spaces on both sides, the note the text after it. No name
/// is no command. An empty note is no note.
fn contact_action(rest: &str) -> Option<Action> {
    let (word, tail) =
        rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let (access, text) =
        if word == "access" { (true, tail) } else { (false, rest) };
    let (server, text) = server_option(text)?;
    let (name, note) = match text.trim().split_once(" | ") {
        Some((name, note)) => (name.trim(), note.trim()),
        None => (text.trim(), ""),
    };
    if name.is_empty() || name.starts_with("| ") {
        return None;
    }
    let new = NewDirect {
        name: name.to_owned(),
        note: (!note.is_empty()).then(|| note.to_owned()),
    };
    Some(match (server, access) {
        (Some(id), true) => Action::ContactAccessOn(id, new),
        (Some(id), false) => Action::ContactOn(id, new),
        (None, true) => Action::ContactAccess(new),
        (None, false) => Action::Contact(new),
    })
}

// `/set NAME VALUE`: the one setting is `code-warning on|off`.
fn setting(rest: &str) -> Option<Action> {
    match rest.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["code-warning", "on"] => Some(Action::SetCodeWarning(true)),
        ["code-warning", "off"] => Some(Action::SetCodeWarning(false)),
        _ => None,
    }
}

/// The lines of `/set` with no words: one setting on each line.
pub fn setting_lines(code_warning: bool) -> Vec<String> {
    let word = if code_warning { "on" } else { "off" };
    vec![format!("code-warning: {word}")]
}

// `/tor snowflake`, `/tor no-snowflake`, `/tor no-bridges`, or
// `/tor bridge LINE`. `/tor off` only says that Tor stays: an onion
// server needs it, and the command changes only the bridges.
fn tor_action(rest: &str) -> Option<Action> {
    let (word, line) =
        rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let line = line.trim();
    match (word, line.is_empty()) {
        ("off", true) => Some(Action::TorStaysOn),
        ("no-snowflake", true) => Some(Action::DropSnowflake),
        ("no-bridges", true) => Some(Action::SetBridges(Bridges::Off)),
        ("snowflake", true) => {
            Some(Action::SetBridges(Bridges::Snowflake))
        }
        ("bridge", false) => Some(Action::AddBridge(line.to_owned())),
        _ => None,
    }
}

/// The state of Tor in a few words; none while Tor is off.
pub fn tor_text(status: &TorStatus) -> Option<String> {
    match status {
        TorStatus::Off => None,
        TorStatus::Connecting(percent) => {
            Some(format!("Tor: connecting {percent}%"))
        }
        TorStatus::Ready => Some("Tor: ready".to_owned()),
        TorStatus::Failed(reason) => {
            Some(format!("Tor: failed: {reason}"))
        }
    }
}

/// The lines of `/tor`: the state of Tor and the bridges.
pub fn tor_lines(status: &TorStatus, bridges: &Bridges) -> Vec<String> {
    let bridges = match bridges {
        Bridges::Off => {
            "bridges: none (Snowflake if Tor is blocked)".to_owned()
        }
        Bridges::Snowflake => "bridges: snowflake".to_owned(),
        Bridges::Lines(lines) => {
            format!("bridges: {} own lines", lines.len())
        }
    };
    vec![
        tor_text(status).unwrap_or_else(|| {
            "Tor: not in use (no onion server)".to_owned()
        }),
        bridges,
    ]
}

/// The bridges of a file: one line each; empty lines and lines that
/// start with `#` are skipped.
pub fn read_bridges(text: &str) -> Result<Bridges, BridgeProblem> {
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let bridges = Bridges::Lines(lines);
    check_bridges(&bridges)?;
    Ok(bridges)
}

// `/backup` with key, words, folder PATH, now, or later.
fn backup_action(rest: &str) -> Option<Action> {
    let (word, tail) =
        rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let tail = tail.trim();
    match (word, tail.is_empty()) {
        ("key", true) => Some(Action::StartRecoveryKey),
        ("words", true) => Some(Action::StartTakeRoots),
        ("now", true) => Some(Action::BackupNow),
        ("later", true) => Some(Action::BackupLater),
        ("folder", false) => Some(Action::BackupFolder(typed_path(tail))),
        _ => None,
    }
}

/// A typed path: `~/` is the home directory, and a relative path starts
/// at the current directory. A terminal gives a dropped file in quotes
/// or with a backslash before each space.
pub fn typed_path(text: &str) -> std::path::PathBuf {
    let text = text.trim();
    let bare = text.trim_matches(['\'', '"']);
    let mut plain = String::with_capacity(bare.len());
    let mut marks = bare.chars();
    while let Some(mark) = marks.next() {
        let escape = mark == '\\' && bare.len() == text.len();
        plain.extend(if escape { marks.next() } else { Some(mark) });
    }
    let text = plain.as_str();
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let (Some(rest), Some(home)) = (text.strip_prefix("~/"), home) {
        return home.join(rest);
    }
    std::path::absolute(text).unwrap_or_else(|_| text.into())
}

fn run(spec: &'static CommandSpec, rest: &str) -> Parsed {
    if let Some(found) = group_action(spec.name, rest) {
        return match found {
            Some(action) => Parsed::Run(action),
            None => Parsed::Usage(spec),
        };
    }
    let single = !rest.contains(char::is_whitespace);
    let action = match (spec.name, rest.is_empty()) {
        ("help", true) => Action::Help(None),
        ("help", false) if single => Action::Help(Some(rest.to_owned())),
        ("chats", true) => Action::ShowChats,
        ("open", false) => Action::Open(rest.to_owned()),
        ("contact", _) => match contact_action(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
        ("rename", _) => Action::Rename(rest.to_owned()),
        ("search", false) => Action::Search(rest.to_owned()),
        ("status", true) => Action::Status,
        // The secret is typed in a hidden field, never on the command line.
        ("enroll", true) => Action::ShowEnroll,
        ("devices", true) => Action::ShowDevices,
        ("saved", true) => Action::OpenSaved,
        ("setup", true) => Action::ShowSetup,
        ("restore", true) => Action::ShowGuide,
        ("backup", true) => Action::ShowBackup,
        ("backup", false) => match backup_action(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
        ("device", _) => match device_action(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
        ("access", _) => match access_action(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
        ("set", true) => Action::ShowSettings,
        ("set", false) => match setting(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
        ("tor", true) => Action::ShowTor,
        ("tor", false) => match tor_action(rest) {
            Some(action) => action,
            None => return Parsed::Usage(spec),
        },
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
    if let Some(rest) = device_join_rest(input) {
        return parse_device_join(rest);
    }
    let kind = secret_kind(input);
    if let Some(reason) = kind.and_then(never_sent) {
        return Parsed::Refused(reason);
    }
    match kind {
        // A one-line command never carries a code: it is refused, and
        // it is never a message.
        Some(_)
            if input.starts_with('/')
                && !input.starts_with("//")
                && !input.contains('\n') =>
        {
            return Parsed::Refused(COMMAND_CODE_REFUSED);
        }
        // Any other text with a code is a message: the state warns
        // before it goes.
        Some(_) => {
            let text = input.strip_prefix("//").map(|t| format!("/{t}"));
            return Parsed::Text(Zeroizing::new(
                text.unwrap_or_else(|| input.to_owned()),
            ));
        }
        None => {}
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

/// The right that a group command needs, if any.
fn needs(name: &str) -> u8 {
    match name {
        "invite" | "link" | "invites" | "revoke" | "requests"
        | "approve" | "reject" => Rights::INVITE,
        "role" | "rights" => Rights::GRANT,
        "remove" => Rights::REMOVE,
        "title" => Rights::EDIT,
        _ => 0,
    }
}

// A group command is usable only in a group and only with its right.
fn usable(spec: &CommandSpec, place: Place) -> bool {
    match spec.availability {
        Availability::Always => true,
        Availability::InChat => place.chat,
        Availability::InGroup => {
            let decides = matches!(spec.name, "approve" | "reject");
            place.group
                && place.rights.has(needs(spec.name))
                && (!decides || place.approver)
        }
        Availability::WithDebug => place.debug,
    }
}

/// Commands to show while the user types the command name.
pub fn suggestions(
    input: &str,
    place: Place,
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
        .filter(|spec| usable(spec, place))
        .collect()
}

/// The command whose arguments the user types now, and the text after
/// its name. A text with line breaks is a message.
pub fn typed(
    input: &str,
    place: Place,
) -> Option<(&'static CommandSpec, &str)> {
    if input.contains('\n') {
        return None;
    }
    let (name, rest) =
        input.strip_prefix('/')?.split_once(char::is_whitespace)?;
    let spec = find(name).filter(|spec| usable(spec, place))?;
    Some((spec, rest))
}

pub fn usage(spec: &CommandSpec) -> String {
    if spec.args.is_empty() {
        format!("/{}", spec.name)
    } else {
        format!("/{} {}", spec.name, spec.args)
    }
}

fn help_line(spec: &CommandSpec) -> String {
    format!("{:<16} {}", usage(spec), spec.summary)
}

pub fn help_lines() -> Vec<String> {
    REGISTRY.iter().map(help_line).collect()
}

/// Help for the commands that make sense here, so that the list fits a
/// small terminal.
pub fn help_lines_for(place: Place) -> Vec<String> {
    let usable = suggestions("/", place);
    REGISTRY
        .iter()
        .filter(|spec| usable.iter().any(|found| found.name == spec.name))
        .map(help_line)
        .collect()
}
