//! What can come next in a command that a person types: the names, the
//! fixed words, and the names from the state. It never offers a code, a
//! bridge line, or another secret.

use crate::commands::{self, usage};
use crate::state::{find_member, AppState};
use crate::text::clean_text;
use im_core::client::{ChatView, MemberView};
use im_core::group::{GroupKind, InviteKind, Rights};

/// One text for the place at the end of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub text: String,
    /// The text on the screen: a command shows its arguments too.
    pub label: String,
    pub note: String,
    /// Another argument can follow.
    pub more: bool,
}

/// The choices for the text from `start` to the end of the line.
#[derive(Clone, Debug)]
pub struct Completion {
    pub start: usize,
    pub choices: Vec<Choice>,
}

fn choice(text: impl Into<String>, note: &str, more: bool) -> Choice {
    let text = text.into();
    Choice { label: text.clone(), text, note: note.to_owned(), more }
}

fn words(list: &[(&str, bool)]) -> Vec<Choice> {
    list.iter().map(|(word, more)| choice(*word, "", *more)).collect()
}

impl Completion {
    /// The line with the choice at `index` in its place.
    pub fn line(&self, input: &str, index: usize) -> String {
        let text = self.choices.get(index).map_or("", |c| &c.text);
        format!("{}{text}", &input[..self.start])
    }

    /// The line with the common start of the choices, when it is longer
    /// than the typed text.
    pub fn shared(&self, input: &str) -> Option<String> {
        let mut texts = self.choices.iter().map(|c| c.text.as_str());
        let mut common = texts.next()?;
        for text in texts {
            let end = common
                .char_indices()
                .zip(text.chars())
                .find(|((_, a), b)| a != b)
                .map_or(common.len().min(text.len()), |((at, _), _)| at);
            common = &common[..end];
        }
        let typed = input[self.start..].chars().count();
        (common.chars().count() > typed)
            .then(|| format!("{}{common}", &input[..self.start]))
    }

    /// The place of the choice that the person typed in full.
    pub fn typed(&self, input: &str) -> Option<usize> {
        let part = &input[self.start..];
        self.choices.iter().position(|c| c.text == part)
    }
}

/// The choices at the end of the line; none for a message, a secret, or
/// a free text.
pub fn completion(input: &str, state: &AppState) -> Option<Completion> {
    if commands::is_secret_text(input) {
        return None;
    }
    let place = state.place();
    let (start, mut choices) = match commands::typed(input, place) {
        Some((spec, rest)) => {
            let (at, choices) = arguments(spec.name, rest, state);
            (input.len() - rest.len() + at, choices)
        }
        None => {
            let names = commands::suggestions(input, place)
                .into_iter()
                .map(|spec| Choice {
                    text: spec.name.to_owned(),
                    label: usage(spec),
                    note: spec.summary.to_owned(),
                    more: !spec.args.is_empty(),
                })
                .collect();
            (1, names)
        }
    };
    let part = input.get(start..)?.to_lowercase();
    choices.retain(|c| c.text.to_lowercase().starts_with(&part));
    (!choices.is_empty()).then_some(Completion { start, choices })
}

// The place of the open argument in `rest`, and what can stand there.
fn arguments(
    name: &str,
    rest: &str,
    state: &AppState,
) -> (usize, Vec<Choice>) {
    let word_at = rest
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(at, c)| at + c.len_utf8());
    let done: Vec<&str> = rest[..word_at].split_whitespace().collect();
    // A name with spaces takes the rest of the line after `skip` words.
    let tail_at = |skip: usize| {
        let mut left = rest.trim_start();
        for _ in 0..skip {
            left = left
                .trim_start_matches(|c: char| !c.is_whitespace())
                .trim_start();
        }
        rest.len() - left.len()
    };
    let chat = state.active_chat();
    let group = chat.filter(|chat| chat.kind == GroupKind::Group);
    let choices = match (name, done.as_slice()) {
        ("open", _) => return (tail_at(0), chats(state)),
        ("access", ["ask" | "offer", ..]) => {
            let found = group.map(|chat| {
                others(chat)
                    .filter(|m| m.access)
                    .filter_map(|m| member_name(chat, m))
                    .map(|name| choice(name, "", false))
                    .collect()
            });
            return (tail_at(1), found.unwrap_or_default());
        }
        ("access", ["accept" | "refuse", ..]) => {
            return (tail_at(1), chat.map(asks).unwrap_or_default());
        }
        ("device", ["remove", ..]) => {
            return (tail_at(1), devices(state));
        }
        ("access", []) => words(&[
            ("ask", true),
            ("offer", true),
            ("accept", true),
            ("refuse", true),
            ("cancel", false),
        ]),
        ("device", []) => words(&[
            ("link", false),
            ("join", true),
            ("confirm", false),
            ("reject", false),
            ("remove", true),
            ("history", false),
        ]),
        ("tor", []) => words(&[
            ("snowflake", false),
            ("no-snowflake", false),
            ("no-bridges", false),
            ("bridge", true),
        ]),
        ("set", []) => words(&[("code-warning", true)]),
        ("set", ["code-warning"]) => {
            words(&[("on", false), ("off", false)])
        }
        ("leave", []) => words(&[("here", false)]),
        ("help", []) => commands::suggestions("/", state.place())
            .into_iter()
            .map(|spec| choice(spec.name, spec.summary, false))
            .collect(),
        ("contact", []) => {
            let mut found = words(&[("access", true)]);
            found.extend(server_word(state));
            found
        }
        ("contact", ["access"]) | ("group", []) => server_word(state),
        ("contact", ["--server"] | ["access", "--server"])
        | ("group", ["--server"]) => servers(state),
        ("verify" | "remove", []) => {
            group.map(|chat| first_names(chat, false)).unwrap_or_default()
        }
        ("role" | "alias", []) => {
            group.map(|chat| first_names(chat, true)).unwrap_or_default()
        }
        ("role", [_]) => words(&[
            ("owner", false),
            ("admin", false),
            ("member", false),
            ("reader", false),
        ]),
        ("rights", typed) => {
            group.map(|chat| rights(chat, typed)).unwrap_or_default()
        }
        ("link", typed) => ["uses=", "days="]
            .into_iter()
            .filter(|word| !typed.iter().any(|t| t.starts_with(word)))
            .map(|word| choice(word, "", false))
            .collect(),
        ("revoke", []) => group.map(invites).unwrap_or_default(),
        ("approve" | "reject", []) => {
            group.map(requests).unwrap_or_default()
        }
        _ => Vec::new(),
    };
    (word_at, choices)
}

// A name with a control character shows in another form than it has, so
// the person could not see what the line holds.
fn plain(name: &str) -> bool {
    !name.trim().is_empty() && clean_text(name) == name
}

fn others(chat: &ChatView) -> impl Iterator<Item = &MemberView> {
    chat.members.iter().filter(|member| !member.own)
}

// The name on the screen, when a command finds this member by it.
fn member_name<'a>(
    chat: &ChatView,
    member: &'a MemberView,
) -> Option<&'a str> {
    let name = member.alias.as_deref().unwrap_or(&member.name);
    let found = find_member(chat, name).is_ok_and(|id| id == member.id);
    (plain(name) && found).then_some(name)
}

// These commands take a member as one word. The first word of a name with
// spaces stands for it when no other member fits.
fn first_names(chat: &ChatView, more: bool) -> Vec<Choice> {
    others(chat)
        .filter_map(|member| {
            let name = member_name(chat, member)?;
            let word = name.split_whitespace().next()?;
            let found = find_member(chat, word).ok()?;
            (found == member.id).then(|| {
                let note = if word == name { "" } else { name };
                choice(word, note, more)
            })
        })
        .collect()
}

fn chats(state: &AppState) -> Vec<Choice> {
    let chats = &state.snapshot.chats;
    let twice = |label: &str| {
        chats.iter().filter(|chat| chat.label == label).count() > 1
    };
    chats
        .iter()
        .filter(|chat| plain(&chat.label) && !twice(&chat.label))
        .map(|chat| choice(&chat.label, "", false))
        .collect()
}

// The persons whose ask or offer waits for an answer in this chat.
fn asks(chat: &ChatView) -> Vec<Choice> {
    let mut names: Vec<&str> = chat
        .asks
        .iter()
        .filter(|ask| ask.end.is_none() && ask.offer == ask.mine)
        .map(|ask| ask.from_name.as_str())
        .filter(|name| plain(name))
        .collect();
    names.sort_unstable();
    names.dedup();
    names.into_iter().map(|name| choice(name, "", false)).collect()
}

fn devices(state: &AppState) -> Vec<Choice> {
    let list = &state.snapshot.devices;
    list.iter()
        .filter(|device| !device.this && plain(&device.name))
        .filter(|device| {
            let same = |d: &&_| {
                let d: &im_core::client::DeviceView = d;
                !d.this && d.name == device.name
            };
            list.iter().filter(same).count() == 1
        })
        .map(|device| choice(&device.name, "", false))
        .collect()
}

fn servers(state: &AppState) -> Vec<Choice> {
    state
        .snapshot
        .gateways
        .iter()
        .filter(|gateway| gateway.can_create)
        .map(|gateway| {
            let name = clean_text(&gateway.name);
            choice(gateway.id.to_string(), &name, true)
        })
        .collect()
}

// One server needs no choice.
fn server_word(state: &AppState) -> Vec<Choice> {
    if servers(state).len() > 1 {
        words(&[("--server", true)])
    } else {
        Vec::new()
    }
}

// A right that the admins have can go, and another can come.
fn rights(chat: &ChatView, typed: &[&str]) -> Vec<Choice> {
    [
        ("send", Rights::SEND),
        ("invite", Rights::INVITE),
        ("remove", Rights::REMOVE),
        ("delete", Rights::DELETE),
        ("grant", Rights::GRANT),
        ("edit", Rights::EDIT),
    ]
    .into_iter()
    .filter(|(name, _)| !typed.iter().any(|t| t.get(1..) == Some(*name)))
    .map(|(name, right)| {
        let sign = if chat.admin_rights.has(right) { '-' } else { '+' };
        choice(format!("{sign}{name}"), "", false)
    })
    .collect()
}

fn invites(chat: &ChatView) -> Vec<Choice> {
    (1_usize..)
        .zip(&chat.invites)
        .map(|(number, invite)| {
            let note = match invite.kind {
                InviteKind::Once => "one-time code",
                InviteKind::Link => "link",
            };
            choice(number.to_string(), note, false)
        })
        .collect()
}

fn requests(chat: &ChatView) -> Vec<Choice> {
    (1_usize..)
        .zip(&chat.requests)
        .map(|(number, request)| {
            choice(number.to_string(), &clean_text(&request.name), false)
        })
        .collect()
}
