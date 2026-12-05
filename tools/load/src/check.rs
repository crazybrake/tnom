//! The check of a load run. The history of each profile is the truth;
//! the `jsonl` files are for times only.
//!
//! A text that is in the history of its sender (not queued, not failed)
//! must be in the history of each other member of the chat exactly once.
//! For each sender and chat, the received counters grow; a gap is
//! allowed (a skipped text, or a kill before the vault write). A text
//! that a receiver has and the sender has not is a ghost.
//!
//! Hash chains: the public client API shows no chain head. It shows only
//! `history_differs` of a chat (the server showed this member another
//! history); the check fails on that flag and compares nothing else.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, ensure, Result};
use im_core::client::{Client, ConnectionInfo, Delivery, MessageView};
use im_core::mailbox::Mailbox;
use im_core::vault::Vault;

use crate::setup::Manifest;

/// What one profile has for one chat (by manifest index).
#[derive(Debug, Default, Clone)]
pub struct ChatHistory {
    /// The own texts, in the order of the history, with their state.
    pub own: Vec<(String, Delivery)>,
    /// The texts of other people, in the order of the history.
    pub received: Vec<String>,
    /// The client says the server showed another group history.
    pub history_differs: bool,
}

/// The chats of one profile, by manifest index.
#[derive(Debug, Default, Clone)]
pub struct PersonHistory {
    pub chats: BTreeMap<usize, ChatHistory>,
}

/// The histories of all people; `None` is a profile that did not open.
#[derive(Debug, Default)]
pub struct Histories {
    pub people: Vec<Option<PersonHistory>>,
}

/// One finding: a person, a manifest chat, and a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub person: usize,
    pub chat: usize,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct Verdict {
    /// A sent text that a member does not have.
    pub lost: Vec<Finding>,
    /// A text that a member has more than once.
    pub doubled: Vec<Finding>,
    /// A text with a counter that is lower than an earlier one of the
    /// same sender.
    pub out_of_order: Vec<Finding>,
    /// A text that a member has and its sender has not.
    pub ghosts: Vec<Finding>,
    /// A profile that did not open, or that lacks a chat.
    pub unreadable: Vec<usize>,
    /// An own text that is still queued or failed at the end.
    pub queued: Vec<Finding>,
    /// A member that is readable but has no history of the chat.
    pub missing_chat: Vec<(usize, usize)>,
    /// A chat where the server showed another history.
    pub history_differs: Vec<(usize, usize)>,
}

impl Verdict {
    pub fn passed(&self) -> bool {
        self.lost.is_empty()
            && self.doubled.is_empty()
            && self.out_of_order.is_empty()
            && self.ghosts.is_empty()
            && self.unreadable.is_empty()
            && self.queued.is_empty()
            && self.missing_chat.is_empty()
            && self.history_differs.is_empty()
    }

    /// One line for each kind of finding that is not empty.
    pub fn summary(&self) -> String {
        let counts = [
            ("lost", self.lost.len()),
            ("doubled", self.doubled.len()),
            ("out of order", self.out_of_order.len()),
            ("ghosts", self.ghosts.len()),
            ("unreadable", self.unreadable.len()),
            ("queued", self.queued.len()),
            ("missing chat", self.missing_chat.len()),
            ("history differs", self.history_differs.len()),
        ];
        let bad: Vec<String> = counts
            .iter()
            .filter(|(_, count)| *count > 0)
            .map(|(name, count)| format!("{name} {count}"))
            .collect();
        if bad.is_empty() {
            "check passed".to_owned()
        } else {
            format!("check failed: {}", bad.join(", "))
        }
    }
}

/// The parts of a text `p{person}-c{chat}-n{n}`.
fn parse(text: &str) -> Option<(usize, usize, u64)> {
    let rest = text.strip_prefix('p')?;
    let (person, rest) = rest.split_once("-c")?;
    let (chat, counter) = rest.split_once("-n")?;
    Some((person.parse().ok()?, chat.parse().ok()?, counter.parse().ok()?))
}

fn no_network() -> Box<dyn im_core::client::Connector> {
    Box::new(|_: &ConnectionInfo| -> Result<Box<dyn Mailbox>> {
        Err(anyhow!("the check does not use the network"))
    })
}

fn read_person(
    profile: &Path,
    password: &str,
    chats: &[(usize, String)],
) -> Result<PersonHistory> {
    let vault = Vault::open_read_only(profile, password.as_bytes())?;
    let client = Client::open(vault, no_network())?;
    let snapshot = client.snapshot()?;
    let mut person = PersonHistory::default();
    for (number, id) in chats {
        let chat = snapshot
            .chats
            .iter()
            .find(|chat| &chat.id == id)
            .ok_or_else(|| anyhow!("chat {number} is missing"))?;
        let mut history = ChatHistory {
            history_differs: chat.history_differs,
            ..ChatHistory::default()
        };
        for message in &chat.messages {
            add_message(&mut history, message);
        }
        person.chats.insert(*number, history);
    }
    Ok(person)
}

fn add_message(history: &mut ChatHistory, message: &MessageView) {
    if message.event.is_some() || message.deleted {
        return;
    }
    if message.outgoing {
        history.own.push((message.text.clone(), message.delivery));
    } else {
        history.received.push(message.text.clone());
    }
}

/// Opens each profile of the manifest one at a time (open, snapshot,
/// close), so that the memory stays small. A profile that does not open
/// is `None`: the verdict fails on it.
pub fn read(manifest: &Manifest) -> Result<Histories> {
    let mut histories = Histories::default();
    for person in &manifest.people {
        let chats: Vec<(usize, String)> = person
            .chats
            .iter()
            .map(|own| (own.chat, own.id.clone()))
            .collect();
        let read = read_person(&person.profile, &person.password, &chats);
        if let Err(error) = &read {
            // the password is not in the error text
            eprintln!("person {}: unreadable: {error:#}", person.index);
        }
        histories.people.push(read.ok());
    }
    Ok(histories)
}

pub fn verify(manifest: &Manifest, histories: &Histories) -> Verdict {
    let mut verdict = Verdict::default();
    let readable = |person: usize| -> Option<&PersonHistory> {
        histories.people.get(person)?.as_ref()
    };
    for person in &manifest.people {
        if readable(person.index).is_none() {
            verdict.unreadable.push(person.index);
        }
    }
    for chat in &manifest.chats {
        // the texts that each sender has sent in this chat
        let mut sent: HashMap<usize, HashSet<&str>> = HashMap::new();
        for &sender in &chat.members {
            let Some(person) = readable(sender) else { continue };
            let Some(history) = person.chats.get(&chat.number) else {
                verdict.missing_chat.push((sender, chat.number));
                continue;
            };
            let set = sent.entry(sender).or_default();
            let mut own_seen: HashSet<&str> = HashSet::new();
            for (text, delivery) in &history.own {
                if !own_seen.insert(text) {
                    verdict.doubled.push(Finding {
                        person: sender,
                        chat: chat.number,
                        text: text.clone(),
                    });
                }
                match delivery {
                    Delivery::Queued | Delivery::Failed => {
                        verdict.queued.push(Finding {
                            person: sender,
                            chat: chat.number,
                            text: text.clone(),
                        });
                    }
                    _ => {
                        set.insert(text);
                    }
                }
            }
        }
        for &receiver in &chat.members {
            let Some(person) = readable(receiver) else { continue };
            let Some(history) = person.chats.get(&chat.number) else {
                // the sender loop has listed it
                if !verdict.missing_chat.contains(&(receiver, chat.number))
                {
                    verdict.missing_chat.push((receiver, chat.number));
                }
                continue;
            };
            let finding = |text: &str| Finding {
                person: receiver,
                chat: chat.number,
                text: text.to_owned(),
            };
            if history.history_differs {
                verdict.history_differs.push((receiver, chat.number));
            }
            let mut seen: HashMap<&str, usize> = HashMap::new();
            let mut last: HashMap<usize, u64> = HashMap::new();
            for text in &history.received {
                // a text of another form is not a text of the run
                let Some((author, number, counter)) = parse(text) else {
                    continue;
                };
                *seen.entry(text).or_default() += 1;
                if number != chat.number
                    || author == receiver
                    || !chat.members.contains(&author)
                {
                    verdict.ghosts.push(finding(text));
                    continue;
                }
                // the author is unreadable: only the verdict says so
                if readable(author).is_some()
                    && !sent
                        .get(&author)
                        .is_some_and(|s| s.contains(&**text))
                {
                    verdict.ghosts.push(finding(text));
                }
                let before = last.insert(author, counter).unwrap_or(0);
                if counter < before {
                    verdict.out_of_order.push(finding(text));
                    last.insert(author, before);
                }
            }
            for (text, count) in &seen {
                if *count > 1 {
                    verdict.doubled.push(finding(text));
                }
            }
            for &sender in chat.members.iter().filter(|m| **m != receiver)
            {
                let Some(texts) = sent.get(&sender) else { continue };
                for text in texts {
                    if !seen.contains_key(text) {
                        verdict.lost.push(finding(text));
                    }
                }
            }
        }
    }
    verdict.lost.sort_by(|a, b| key(a).cmp(&key(b)));
    verdict.doubled.sort_by(|a, b| key(a).cmp(&key(b)));
    verdict
}

fn key(finding: &Finding) -> (usize, usize, &str) {
    (finding.person, finding.chat, &finding.text)
}

/// Runs `PRAGMA integrity_check` on the vault of each person and on the
/// server vault `server`. Returns one line for each vault that
/// is not `ok`. `tnomd` must be stopped: its vault is then at rest. A
/// missing server directory is an error.
pub fn integrity(dir: &Path, server: &Path) -> Result<Vec<String>> {
    let manifest = Manifest::load(dir)?;
    let mut bad = Vec::new();
    for person in &manifest.people {
        let name = format!("person {}", person.index);
        check_vault(&name, &person.profile, &person.password, &mut bad);
    }
    ensure!(server.is_dir(), "no server profile {}", server.display());
    check_vault("server", server, crate::server::PASSWORD, &mut bad);
    Ok(bad)
}

fn check_vault(
    name: &str,
    path: &Path,
    password: &str,
    bad: &mut Vec<String>,
) {
    let result = Vault::open_read_only(path, password.as_bytes())
        .and_then(|mut vault| {
            vault.transaction(|conn| {
                let mut statement =
                    conn.prepare("PRAGMA integrity_check")?;
                let rows = statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            })
        });
    match result {
        Ok(rows) if rows == ["ok"] => {}
        Ok(rows) => bad.push(format!("{name}: {}", rows.join("; "))),
        Err(error) => bad.push(format!("{name}: {error:#}")),
    }
}

/// The log files (`*.log`) under `dir` that hold a text of the run.
/// A log never has a text of a message.
pub fn no_text_in_logs(dir: &Path, histories: &Histories) -> Vec<PathBuf> {
    let mut texts: HashSet<&str> = HashSet::new();
    for person in histories.people.iter().flatten() {
        for chat in person.chats.values() {
            texts.extend(chat.own.iter().map(|(text, _)| text.as_str()));
            texts.extend(chat.received.iter().map(String::as_str));
        }
    }
    let mut found = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(path) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                todo.push(path);
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "log")
                && file_has_text(&path, &texts)
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn file_has_text(path: &Path, texts: &HashSet<&str>) -> bool {
    let Ok(bytes) = std::fs::read(path) else { return false };
    let text = String::from_utf8_lossy(&bytes);
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .any(|word| texts.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{ChatPlan, Kind, Own, Person};

    // people 0, 1, 2 in chat 0 (a group); chat 1 is direct, 0 and 1
    fn manifest() -> Manifest {
        let person = |index: usize, chats: Vec<usize>| Person {
            index,
            profile: PathBuf::from(format!("p{index}")),
            password: "x".repeat(12),
            cut: false,
            chats: chats
                .into_iter()
                .map(|chat| Own { chat, id: format!("id{chat}") })
                .collect(),
        };
        Manifest {
            waits: 0,
            reconnects: 0,
            seed: 1,
            people: vec![
                person(0, vec![0, 1]),
                person(1, vec![0, 1]),
                person(2, vec![0]),
            ],
            chats: vec![
                ChatPlan {
                    number: 0,
                    kind: Kind::Group,
                    members: vec![0, 1, 2],
                },
                ChatPlan {
                    number: 1,
                    kind: Kind::Direct,
                    members: vec![0, 1],
                },
            ],
        }
    }

    fn text(person: usize, chat: usize, n: u64) -> String {
        format!("p{person}-c{chat}-n{n}")
    }

    fn own(
        person: usize,
        chat: usize,
        counters: &[u64],
    ) -> Vec<(String, Delivery)> {
        counters
            .iter()
            .map(|n| (text(person, chat, *n), Delivery::ServerAccepted))
            .collect()
    }

    fn got(from: usize, chat: usize, counters: &[u64]) -> Vec<String> {
        counters.iter().map(|n| text(from, chat, *n)).collect()
    }

    // every text of 0 and 1 reaches the others; 2 sends nothing
    fn clean() -> Histories {
        let mut p0 = PersonHistory::default();
        let mut p1 = PersonHistory::default();
        let mut p2 = PersonHistory::default();
        let chat = ChatHistory {
            own: own(0, 0, &[1, 2, 3]),
            received: got(1, 0, &[1, 2]),
            ..ChatHistory::default()
        };
        p0.chats.insert(0, chat);
        let chat = ChatHistory {
            own: own(1, 0, &[1, 2]),
            received: got(0, 0, &[1, 2, 3]),
            ..ChatHistory::default()
        };
        p1.chats.insert(0, chat);
        let chat = ChatHistory {
            received: [got(0, 0, &[1, 2, 3]), got(1, 0, &[1, 2])].concat(),
            ..ChatHistory::default()
        };
        p2.chats.insert(0, chat);
        let chat =
            ChatHistory { own: own(0, 1, &[1]), ..ChatHistory::default() };
        p0.chats.insert(1, chat);
        let chat = ChatHistory {
            received: got(0, 1, &[1]),
            ..ChatHistory::default()
        };
        p1.chats.insert(1, chat);
        Histories { people: vec![Some(p0), Some(p1), Some(p2)] }
    }

    #[test]
    fn a_clean_run_passes() {
        let verdict = verify(&manifest(), &clean());
        assert!(verdict.passed(), "{}", verdict.summary());
    }

    #[test]
    fn a_lost_text_fails() {
        let mut histories = clean();
        let chat = histories.people[2]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.received.retain(|t| t != "p0-c0-n2");
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(
            verdict.lost,
            [Finding { person: 2, chat: 0, text: "p0-c0-n2".into() }]
        );
    }

    #[test]
    fn a_doubled_text_fails() {
        let mut histories = clean();
        let chat = histories.people[1]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.received.push("p0-c0-n3".into());
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.doubled.len(), 1);
        assert_eq!(verdict.doubled[0].text, "p0-c0-n3");
    }

    #[test]
    fn a_text_out_of_order_fails() {
        let mut histories = clean();
        let chat = histories.people[2]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.received =
            [got(0, 0, &[2, 1, 3]), got(1, 0, &[1, 2])].concat();
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.out_of_order.len(), 1);
        assert_eq!(verdict.out_of_order[0].text, "p0-c0-n1");
        assert!(verdict.lost.is_empty() && verdict.doubled.is_empty());
    }

    #[test]
    fn a_gap_in_the_counters_is_allowed() {
        // the sender has n1 and n3 only: n2 never left the worker
        let mut histories = clean();
        let chat = histories.people[0]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.own = own(0, 0, &[1, 3]);
        for person in [1, 2] {
            let chat = histories.people[person]
                .as_mut()
                .unwrap()
                .chats
                .get_mut(&0)
                .unwrap();
            chat.received.retain(|t| t != "p0-c0-n2");
        }
        let verdict = verify(&manifest(), &histories);
        assert!(verdict.passed(), "{}", verdict.summary());
    }

    #[test]
    fn a_ghost_text_fails() {
        let mut histories = clean();
        let chat = histories.people[1]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.received.push("p0-c0-n9".into());
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.ghosts.len(), 1);
    }

    #[test]
    fn an_unreadable_profile_fails() {
        let mut histories = clean();
        histories.people[2] = None;
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.unreadable, [2]);
    }

    #[test]
    fn a_queued_text_at_the_end_fails() {
        let mut histories = clean();
        let chat = histories.people[0]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.own.push((text(0, 0, 4), Delivery::Queued));
        chat.own.push((text(0, 0, 5), Delivery::Failed));
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.queued.len(), 2);
        assert!(verdict.lost.is_empty());
    }

    #[test]
    fn a_different_server_history_fails() {
        let mut histories = clean();
        let chat = histories.people[1]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.history_differs = true;
        let verdict = verify(&manifest(), &histories);
        assert_eq!(verdict.history_differs, [(1, 0)]);
        assert!(!verdict.passed());
    }

    #[test]
    fn a_text_in_a_log_is_found() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("a.log"),
            "start\nmsg p0-c0-n2 x\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("b.log"), "p0-c0-n22 is another\n")
            .unwrap();
        std::fs::write(dir.path().join("c.jsonl"), "p0-c0-n2\n").unwrap();
        let found = no_text_in_logs(dir.path(), &clean());
        assert_eq!(found, [dir.path().join("a.log")]);
    }

    #[test]
    fn a_vault_passes_integrity_and_a_wrong_password_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile");
        let password = "a password of 12+";
        drop(Vault::create(&path, password.as_bytes()).unwrap());
        let mut bad = Vec::new();
        check_vault("one", &path, password, &mut bad);
        assert!(bad.is_empty(), "{bad:?}");
        check_vault("two", &path, "wrong password!!", &mut bad);
        assert_eq!(bad.len(), 1);
    }

    #[test]
    fn a_text_of_another_form_is_not_a_ghost() {
        let mut histories = clean();
        let chat = histories.people[1]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.received.push("hello".into());
        let verdict = verify(&manifest(), &histories);
        assert!(verdict.passed(), "{}", verdict.summary());
    }

    #[test]
    fn a_member_without_the_chat_fails() {
        let mut histories = clean();
        histories.people[2].as_mut().unwrap().chats.remove(&0);
        let verdict = verify(&manifest(), &histories);
        assert!(!verdict.passed());
        assert_eq!(verdict.missing_chat, [(2, 0)]);
        // a sender without the chat fails too
        let mut histories = clean();
        histories.people[0].as_mut().unwrap().chats.remove(&1);
        let verdict = verify(&manifest(), &histories);
        assert_eq!(verdict.missing_chat, [(0, 1)]);
    }

    #[test]
    fn a_doubled_own_text_fails() {
        let mut histories = clean();
        let chat = histories.people[0]
            .as_mut()
            .unwrap()
            .chats
            .get_mut(&0)
            .unwrap();
        chat.own.push((text(0, 0, 3), Delivery::ServerAccepted));
        let verdict = verify(&manifest(), &histories);
        assert_eq!(verdict.doubled.len(), 1);
        assert_eq!(verdict.doubled[0].person, 0);
    }
}
