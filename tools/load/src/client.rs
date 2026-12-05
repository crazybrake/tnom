//! One person of run 1 with no screen. The process drives the worker of
//! `im-app` through its channels, as `tnom` does: it opens the profile,
//! sends texts on the schedule, and writes what it sends and gets.
//!
//! The lines of `D/p{N}.jsonl`:
//! `{"sent": text, "chat": index, "at": ms}` when the worker accepts a
//! send, and `{"got": text, "chat": index, "from": person, "at": ms}`
//! for each incoming text that the process did not write before, and
//! `{"skip": text, "chat": index, "reason": why, "at": ms}` for a text
//! that failed more than 5 times. `chat`
//! is the index of the chat in the manifest. After a restart the process
//! reads the file first, so it writes no "got" line two times.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, SyncSender, TrySendError,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use im_app::worker::{self, Command, Event};
use im_core::client::Snapshot;
use zeroize::Zeroizing;

use crate::setup::{Manifest, Rng};

/// The first text of a person comes in this time after the start.
const FIRST_MAX_MS: u64 = 10_000;
const GAP_MIN_MS: u64 = 10_000;
const GAP_MAX_MS: u64 = 30_000;
pub const BURST_EVERY_MS: u64 = 300_000;
pub const BURST_LENGTH_MS: u64 = 30_000;
pub const BURST_GAP_MS: u64 = 2_000;
/// The bounded quit of `tnom`.
const QUIT_LIMIT: Duration = Duration::from_secs(12);
const UNLOCK_WAIT: Duration = Duration::from_secs(60);
/// The longest wait for an event before the SIGTERM flag is read.
const POLL: Duration = Duration::from_millis(200);
const RETRY_AFTER: Duration = Duration::from_secs(1);
/// The sends again of one text after its first failure.
const MAX_RETRIES: u32 = 5;
/// A retry waits at most this long for a snapshot after the failure.
const CHECK_WAIT: Duration = Duration::from_secs(10);
/// The exit code when the worker did not stop in `QUIT_LIMIT`.
pub const QUIT_LATE: i32 = 2;
/// A client ends by itself this long after the end of the sends, so
/// that a run that died leaves no client that runs.
pub const LIFE_AFTER_UNTIL_MS: u64 = 600_000;

/// The text of a run: `p{person}-c{chat}-n{n}`.
pub fn text(person: usize, chat: usize, n: u64) -> String {
    format!("p{person}-c{chat}-n{n}")
}

/// The person, the chat, and the counter of a text of a run.
pub fn parse(text: &str) -> Option<(usize, usize, u64)> {
    let rest = text.strip_prefix('p')?;
    let (person, rest) = rest.split_once("-c")?;
    let (chat, n) = rest.split_once("-n")?;
    Some((person.parse().ok()?, chat.parse().ok()?, n.parse().ok()?))
}

/// One planned send: the time (UNIX ms) and the slot of the chat in the
/// own chat list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    pub at: u64,
    pub slot: usize,
}

/// The send times of one person. They come only from the seed, the
/// person, and the start time, so a restart keeps the same pace.
pub struct Schedule {
    pub seed: u64,
    pub person: usize,
    pub people: usize,
    pub chats: usize,
    pub start: u64,
}

fn mix(a: u64, b: u64, c: u64) -> u64 {
    a ^ b.wrapping_mul(0xD6E8_FEB8_6659_FD93)
        ^ c.wrapping_mul(0xA076_1D64_78BD_642F)
}

impl Schedule {
    /// The people that send each 2 s in burst `k` (from 1): a tenth of
    /// the people, at least one.
    pub fn burst(&self, k: u64) -> Vec<usize> {
        let mut rng = Rng(mix(self.seed, k, 1));
        let mut picked = rng.shuffled(self.people);
        picked.truncate((self.people / 10).max(1));
        picked
    }

    /// Each send time in `from..until`, in time order.
    pub fn ticks(&self, from: u64, until: u64) -> Vec<Tick> {
        let mut times = Vec::new();
        let mut rng = Rng(mix(self.seed, self.person as u64, 0));
        let mut at = self.start + rng.next() % FIRST_MAX_MS;
        while at < until {
            times.push(at);
            at += GAP_MIN_MS + rng.next() % (GAP_MAX_MS - GAP_MIN_MS + 1);
        }
        let mut k = 1;
        while self.start + k * BURST_EVERY_MS < until {
            if self.burst(k).contains(&self.person) {
                let begin = self.start + k * BURST_EVERY_MS;
                let mut at = begin;
                while at < begin + BURST_LENGTH_MS && at < until {
                    times.push(at);
                    at += BURST_GAP_MS;
                }
            }
            k += 1;
        }
        times.sort_unstable();
        times
            .into_iter()
            .filter(|&at| at >= from)
            .map(|at| Tick { at, slot: self.slot(at) })
            .collect()
    }

    fn slot(&self, at: u64) -> usize {
        Rng(mix(self.seed, self.person as u64, at))
            .below(self.chats.max(1))
    }
}

/// The last counter of each chat (by manifest index) in the own texts
/// of `person`. `own` is the chat index and the text of each own message.
pub fn last_counters<'a>(
    person: usize,
    own: impl IntoIterator<Item = (usize, &'a str)>,
) -> BTreeMap<usize, u64> {
    let mut last = BTreeMap::new();
    for (chat, body) in own {
        if let Some((who, of, n)) = parse(body) {
            if who == person && of == chat {
                let entry = last.entry(chat).or_insert(0);
                *entry = (*entry).max(n);
            }
        }
    }
    last
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The JSON lines file of one person.
struct Log {
    file: File,
    /// (chat, text) of each "got" line in the file.
    seen: HashSet<(usize, String)>,
}

/// The "got" lines that a file has. A line that a kill cut is skipped.
fn read_seen(content: &str) -> HashSet<(usize, String)> {
    let mut seen = HashSet::new();
    for line in content.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line)
        else {
            continue;
        };
        if let (Some(got), Some(chat)) =
            (value["got"].as_str(), value["chat"].as_u64())
        {
            seen.insert((chat as usize, got.to_owned()));
        }
    }
    seen
}

impl Log {
    fn open(path: &Path) -> Result<Log> {
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        let mut content = String::new();
        file.seek(SeekFrom::Start(0))?;
        file.read_to_string(&mut content)?;
        // a kill can cut the last line: the next line starts clean
        if !content.is_empty() && !content.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        Ok(Log { file, seen: read_seen(&content) })
    }

    fn line(&mut self, value: serde_json::Value) -> Result<()> {
        let mut line = serde_json::to_vec(&value)?;
        line.push(b'\n');
        // one write for each line, so a kill cuts at most one line
        self.file.write_all(&line)?;
        Ok(())
    }

    fn sent(&mut self, body: &str, chat: usize) -> Result<()> {
        self.line(serde_json::json!({
            "sent": body, "chat": chat, "at": now_ms(),
        }))
    }

    /// A text that failed more than `MAX_RETRIES` times; the next send
    /// takes the next counter.
    fn skip(&mut self, body: &str, chat: usize, why: &str) -> Result<()> {
        // the log has no text of a message: only the chat
        eprintln!("skip a text of chat {chat} after {MAX_RETRIES} retries: {why}");
        self.line(serde_json::json!({
            "skip": body, "chat": chat, "reason": why, "at": now_ms(),
        }))
    }

    /// Writes a "got" line for each incoming text of a run that is new.
    fn scan(
        &mut self,
        snapshot: &Snapshot,
        index: &HashMap<String, usize>,
    ) -> Result<()> {
        for chat in &snapshot.chats {
            let Some(&number) = index.get(&chat.id) else {
                continue;
            };
            for message in &chat.messages {
                if message.outgoing
                    || message.deleted
                    || message.event.is_some()
                {
                    continue;
                }
                let Some((from, _, _)) = parse(&message.text) else {
                    continue;
                };
                if self.seen.insert((number, message.text.clone())) {
                    self.line(serde_json::json!({
                        "got": message.text, "chat": number,
                        "from": from, "at": now_ms(),
                    }))?;
                }
            }
        }
        Ok(())
    }
}

/// The snapshot that an event carries, if it has one.
fn snapshot_of(event: &Event) -> Option<&Snapshot> {
    match event {
        Event::Opened(_, s)
        | Event::Ready(s)
        | Event::Update(s, _)
        | Event::Invitation(_, s)
        | Event::LinkCode(_, _, s)
        | Event::LinkSas(_, s)
        | Event::LinkDone(_, _, s)
        | Event::Imported(_, s)
        | Event::Sent(_, _, s)
        | Event::PreviewSent(_, _, s)
        | Event::Verified(s)
        | Event::Renamed(s)
        | Event::Read(s)
        | Event::Changed(_, s)
        | Event::ChatLeft(_, _, s)
        | Event::Named(_, s)
        | Event::Created(_, s) => Some(s),
        _ => None,
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_term(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

fn catch_term() {
    let handler = on_term as extern "C" fn(libc::c_int);
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
        libc::signal(libc::SIGINT, handler as libc::sighandler_t);
    }
}

pub struct Args {
    pub dir: PathBuf,
    pub person: usize,
    pub seed: u64,
    /// The start of the run, UNIX ms.
    pub start: u64,
    /// The end of the sends, UNIX ms. The process then only receives
    /// until SIGTERM.
    pub until: u64,
}

/// A text that the worker refused. It goes again before a new one.
struct Retry {
    chat: usize,
    body: Zeroizing<String>,
    /// The earliest time of the next send.
    at: Instant,
    /// The time of the failure; `CHECK_WAIT` after it the text goes
    /// again with no snapshot.
    failed_at: Instant,
    /// The failures of this text so far.
    failures: u32,
    /// A snapshot after the failure did not have the text.
    checked: bool,
}

/// The sends of one person: the queue of due ticks and the counters.
struct Sender {
    person: usize,
    /// (manifest index, chat ID) of each own chat, by slot.
    chats: Vec<(usize, String)>,
    counters: BTreeMap<usize, u64>,
    queue: VecDeque<usize>,
    retry: Option<Retry>,
    /// A send waits for its `Sent` or `SendFailed`: one at a time keeps
    /// the counter order.
    waiting: bool,
}

impl Sender {
    /// Gives the next send to the worker if it can take it now.
    fn push(&mut self, commands: &SyncSender<Command>) -> Result<()> {
        if self.waiting {
            return Ok(());
        }
        let (slot_chat, body, fresh) = match &self.retry {
            Some(retry) if retry.due(Instant::now()) => {
                (retry.chat, retry.body.clone(), false)
            }
            Some(_) => return Ok(()),
            None => {
                let Some(&slot) = self.queue.front() else {
                    return Ok(());
                };
                let chat = self.chats[slot].0;
                let n = self.counters.get(&chat).copied().unwrap_or(0) + 1;
                (chat, Zeroizing::new(text(self.person, chat, n)), true)
            }
        };
        let id = self
            .chats
            .iter()
            .find(|(chat, _)| *chat == slot_chat)
            .map(|(_, id)| id.clone())
            .context("the chat is not in the profile")?;
        match commands.try_send(Command::Send(id, body)) {
            Ok(()) => {
                if fresh {
                    self.queue.pop_front();
                    *self.counters.entry(slot_chat).or_insert(0) += 1;
                }
                self.waiting = true;
                Ok(())
            }
            Err(TrySendError::Full(_)) => Ok(()),
            Err(TrySendError::Disconnected(_)) => {
                bail!("the profile worker ended")
            }
        }
    }

    /// A send failed. The text goes again after a new snapshot, at most
    /// `MAX_RETRIES` times; then it is returned as skipped and the next
    /// send takes the next counter.
    fn failed(
        &mut self,
        chat: usize,
        body: Zeroizing<String>,
    ) -> Option<Zeroizing<String>> {
        self.waiting = false;
        let failures = match self.retry.take() {
            Some(retry) if retry.chat == chat && retry.body == body => {
                retry.failures + 1
            }
            _ => 1,
        };
        if failures > MAX_RETRIES {
            return Some(body);
        }
        let now = Instant::now();
        self.retry = Some(Retry {
            chat,
            body,
            at: now + RETRY_AFTER,
            failed_at: now,
            failures,
            checked: false,
        });
        None
    }

    /// Reads the own texts of a new snapshot. A failed send can still be
    /// in the history: then it counts as sent and is returned, with no
    /// retry.
    fn see<'a>(
        &mut self,
        own: impl IntoIterator<Item = (usize, &'a str)>,
    ) -> Option<(usize, Zeroizing<String>)> {
        // a retry on its way gets its own `Sent` or `SendFailed`
        if self.waiting {
            return None;
        }
        let retry = self.retry.as_mut()?;
        let found = own.into_iter().any(|(chat, body)| {
            chat == retry.chat && body == retry.body.as_str()
        });
        if !found {
            retry.checked = true;
            return None;
        }
        self.retry.take().map(|retry| (retry.chat, retry.body))
    }

    /// Takes one event: `own` is the own texts of its snapshot, if it
    /// has one. Returns the lines to write; each text gets one `sent`
    /// line in each path.
    fn on_event<'a>(
        &mut self,
        own: Option<impl IntoIterator<Item = (usize, &'a str)>>,
        outcome: Outcome,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        if let Some(own) = own {
            if let Some((chat, body)) = self.see(own) {
                lines.push(Line::Sent(chat, body));
            }
        }
        match outcome {
            Outcome::Sent(chat, body) => {
                self.waiting = false;
                if self.retry.as_ref().is_some_and(|retry| {
                    chat == Some(retry.chat) && body == retry.body
                }) {
                    self.retry = None;
                }
                if let Some(chat) = chat {
                    lines.push(Line::Sent(chat, body));
                }
            }
            Outcome::Failed(chat, body, why) => {
                self.waiting = false;
                if let Some(chat) = chat {
                    if let Some(body) = self.failed(chat, body) {
                        lines.push(Line::Skip(chat, body, why));
                    }
                }
            }
            Outcome::Other => {}
        }
        lines
    }
}

impl Retry {
    fn due(&self, now: Instant) -> bool {
        now >= self.at
            && (self.checked || now >= self.failed_at + CHECK_WAIT)
    }
}

/// The result of a send in an event; the chat is the manifest index.
enum Outcome {
    Sent(Option<usize>, Zeroizing<String>),
    Failed(Option<usize>, Zeroizing<String>, &'static str),
    Other,
}

/// A line of the file that an event gives.
#[derive(Debug, PartialEq, Eq)]
enum Line {
    Sent(usize, Zeroizing<String>),
    Skip(usize, Zeroizing<String>, &'static str),
}

/// The own texts of a snapshot: the manifest index and the text.
fn own_texts<'a>(
    snapshot: &'a Snapshot,
    index: &'a HashMap<String, usize>,
) -> impl Iterator<Item = (usize, &'a str)> {
    snapshot.chats.iter().flat_map(move |chat| {
        let number = index.get(&chat.id).copied();
        chat.messages
            .iter()
            .filter(|message| message.outgoing)
            .filter_map(move |m| Some((number?, m.text.as_str())))
    })
}

/// Waits for the open profile. SIGTERM ends the wait.
fn wait_ready(events: &Receiver<Event>) -> Result<Option<Snapshot>> {
    let deadline = Instant::now() + UNLOCK_WAIT;
    while Instant::now() < deadline {
        if STOP.load(Ordering::SeqCst) {
            return Ok(None);
        }
        match events.recv_timeout(POLL) {
            Ok(Event::Ready(snapshot)) => return Ok(Some(snapshot)),
            Ok(Event::UnlockFailed(failure)) => {
                bail!("the profile did not open: {failure}")
            }
            Ok(Event::Failed(_, problem)) => bail!("{problem}"),
            Ok(Event::NeedsSetup) => bail!("the profile has no server"),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                bail!("the profile worker ended")
            }
        }
    }
    bail!("the profile did not open in {} s", UNLOCK_WAIT.as_secs())
}

/// Sends the quit and waits for the worker to stop and close the vault.
/// Returns false when the worker did not stop in `QUIT_LIMIT`.
fn quit(
    commands: &SyncSender<Command>,
    events: &Receiver<Event>,
    log: &mut Log,
    index: &HashMap<String, usize>,
) -> Result<bool> {
    let deadline = Instant::now() + QUIT_LIMIT;
    let mut asked = false;
    while Instant::now() < deadline {
        if !asked {
            match commands.try_send(Command::Quit) {
                Ok(()) => asked = true,
                Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => return Ok(true),
            }
        }
        // the worker drops the client before its event channel
        match events.recv_timeout(POLL) {
            Ok(event) => {
                if let Some(snapshot) = snapshot_of(&event) {
                    log.scan(snapshot, index)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(true),
        }
    }
    Ok(false)
}

/// Why a client must end by itself, if it must: the run that started
/// it is gone (the parent pid changed from `parent`), or the time is
/// `LIFE_AFTER_UNTIL_MS` past `until`.
fn orphaned(
    parent: u32,
    now_parent: u32,
    now: u64,
    until: u64,
) -> Option<String> {
    if now_parent != parent {
        return Some(format!("the parent {parent} is gone"));
    }
    (now >= until.saturating_add(LIFE_AFTER_UNTIL_MS)).then(|| {
        format!(
            "{} s past the end of the sends",
            LIFE_AFTER_UNTIL_MS / 1000
        )
    })
}

/// Runs one person until SIGTERM, or until its run is gone. Returns the
/// exit code.
pub fn run(args: &Args) -> Result<i32> {
    catch_term();
    let parent = std::os::unix::process::parent_id();
    let manifest = Manifest::load(&args.dir)?;
    let people = manifest.people.len();
    let me = manifest
        .people
        .into_iter()
        .find(|person| person.index == args.person)
        .context("the person is not in the manifest")?;
    let chats: Vec<(usize, String)> =
        me.chats.iter().map(|own| (own.chat, own.id.clone())).collect();
    let index: HashMap<String, usize> =
        chats.iter().map(|(chat, id)| (id.clone(), *chat)).collect();
    let mut log =
        Log::open(&args.dir.join(format!("p{}.jsonl", args.person)))?;
    let (commands, events) = worker::spawn()?;
    commands
        .send(Command::Unlock {
            path: me.profile.clone(),
            password: Zeroizing::new(me.password),
            setup: None,
        })
        .context("the profile worker ended")?;
    let Some(snapshot) = wait_ready(&events)? else {
        return finish(&commands, &events, &mut log, &index);
    };
    let counters =
        last_counters(args.person, own_texts(&snapshot, &index));
    log.scan(&snapshot, &index)?;
    drop(snapshot);
    let schedule = Schedule {
        seed: args.seed,
        person: args.person,
        people,
        chats: chats.len(),
        start: args.start,
    };
    let mut ticks: VecDeque<Tick> =
        schedule.ticks(now_ms(), args.until).into();
    let mut sender = Sender {
        person: args.person,
        chats,
        counters,
        queue: VecDeque::new(),
        retry: None,
        waiting: false,
    };
    while !STOP.load(Ordering::SeqCst) {
        let now = now_ms();
        let now_parent = std::os::unix::process::parent_id();
        if let Some(why) = orphaned(parent, now_parent, now, args.until) {
            eprintln!("p{}: ends by itself: {why}", args.person);
            break;
        }
        if now >= args.until {
            // no new texts after the end of the sends
            ticks.clear();
            sender.queue.clear();
            sender.retry = None;
        }
        while ticks.front().is_some_and(|tick| tick.at <= now) {
            let tick = ticks.pop_front().expect("a due tick");
            sender.queue.push_back(tick.slot);
        }
        sender.push(&commands)?;
        let next = ticks.front().map_or(POLL, |tick| {
            Duration::from_millis(tick.at.saturating_sub(now))
        });
        match events.recv_timeout(next.min(POLL)) {
            Ok(event) => {
                if let Some(snapshot) = snapshot_of(&event) {
                    log.scan(snapshot, &index)?;
                }
                let own = snapshot_of(&event)
                    .map(|snapshot| own_texts(snapshot, &index));
                let chat_of = |id: &String| index.get(id).copied();
                let outcome = match &event {
                    Event::Sent(id, body, _) => {
                        Outcome::Sent(chat_of(id), body.clone())
                    }
                    Event::SendFailed(id, body, problem) => {
                        eprintln!(
                            "p{}: a send failed: {problem}",
                            args.person
                        );
                        Outcome::Failed(chat_of(id), body.clone(), problem)
                    }
                    Event::Stopped => bail!("the profile worker stopped"),
                    _ => Outcome::Other,
                };
                for line in sender.on_event(own, outcome) {
                    match line {
                        Line::Sent(chat, body) => log.sent(&body, chat)?,
                        Line::Skip(chat, body, why) => {
                            log.skip(&body, chat, why)?
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                bail!("the profile worker ended")
            }
        }
    }
    finish(&commands, &events, &mut log, &index)
}

fn finish(
    commands: &SyncSender<Command>,
    events: &Receiver<Event>,
    log: &mut Log,
    index: &HashMap<String, usize>,
) -> Result<i32> {
    if quit(commands, events, log, index)? {
        Ok(0)
    } else {
        eprintln!("the profile worker did not stop in the quit limit");
        Ok(QUIT_LATE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000_000;

    fn schedule(seed: u64, person: usize, people: usize) -> Schedule {
        Schedule { seed, person, people, chats: 4, start: START }
    }

    #[test]
    fn the_schedule_is_the_same_for_a_seed() {
        let until = START + 20 * 60_000;
        let a = schedule(7, 3, 100).ticks(START, until);
        assert_eq!(a, schedule(7, 3, 100).ticks(START, until));
        assert_ne!(a, schedule(8, 3, 100).ticks(START, until));
        assert_ne!(a, schedule(7, 4, 100).ticks(START, until));
        assert!(a[0].at < START + FIRST_MAX_MS);
        assert!(a.iter().all(|tick| tick.slot < 4));
        // outside a burst a person sends each 10 to 30 s
        let quiet = (0..100)
            .find(|&p| {
                (1..=4).all(|k| !schedule(7, 0, 100).burst(k).contains(&p))
            })
            .unwrap();
        let ticks = schedule(7, quiet, 100).ticks(START, until);
        for pair in ticks.windows(2) {
            let gap = pair[1].at - pair[0].at;
            assert!((GAP_MIN_MS..=GAP_MAX_MS).contains(&gap), "{gap}");
        }
        // a later start of the process gives the rest of the same plan
        let later = START + 7 * 60_000 + 123;
        let rest = schedule(7, 3, 100).ticks(later, until);
        let tail: Vec<Tick> =
            a.iter().copied().filter(|tick| tick.at >= later).collect();
        assert_eq!(rest, tail);
    }

    #[test]
    fn a_burst_sends_each_two_seconds() {
        let plan = schedule(5, 0, 100);
        let picked = plan.burst(1);
        assert_eq!(picked.len(), 10);
        assert_eq!(plan.burst(1), picked);
        let begin = START + BURST_EVERY_MS;
        let end = begin + BURST_LENGTH_MS;
        let inside = |person: usize| -> Vec<u64> {
            schedule(5, person, 100)
                .ticks(START, START + 20 * 60_000)
                .into_iter()
                .map(|tick| tick.at)
                .filter(|&at| (begin..end).contains(&at))
                .collect()
        };
        let sender = picked[0];
        let times = inside(sender);
        for k in 0..BURST_LENGTH_MS / BURST_GAP_MS {
            assert!(times.contains(&(begin + k * BURST_GAP_MS)), "{k}");
        }
        let other = (0..100).find(|p| !picked.contains(p)).unwrap();
        // 30 s at a gap of 10 s or more: at most 3 texts
        assert!(inside(other).len() <= 3);
    }

    #[test]
    fn a_restart_goes_on_with_the_counter() {
        let history = [
            (2, "p3-c2-n1"),
            (2, "p3-c2-n2"),
            (2, "p3-c2-n5"),
            (2, "p3-c2-n4"),
            (4, "p3-c4-n2"),
            (4, "p1-c4-n9"),
            (4, "p3-c2-n8"),
            (5, "hello"),
        ];
        let counters = last_counters(3, history);
        assert_eq!(counters, BTreeMap::from([(2, 5), (4, 2)]));
        let (commands, incoming) = std::sync::mpsc::sync_channel(4);
        let mut sender = Sender {
            person: 3,
            chats: vec![(2, "two".into()), (4, "four".into())],
            counters,
            queue: VecDeque::from([0, 1, 1]),
            retry: None,
            waiting: false,
        };
        let mut sent = Vec::new();
        for _ in 0..3 {
            sender.push(&commands).unwrap();
            let Ok(Command::Send(id, body)) = incoming.try_recv() else {
                panic!("no send");
            };
            sent.push((id, body.to_string()));
            sender.waiting = false;
        }
        assert_eq!(
            sent,
            [
                ("two".to_owned(), "p3-c2-n6".to_owned()),
                ("four".to_owned(), "p3-c4-n3".to_owned()),
                ("four".to_owned(), "p3-c4-n4".to_owned()),
            ]
        );
    }

    fn sender() -> Sender {
        Sender {
            person: 3,
            chats: vec![(2, "two".into())],
            counters: BTreeMap::from([(2, 6)]),
            queue: VecDeque::new(),
            retry: None,
            waiting: true,
        }
    }

    #[test]
    fn a_failed_send_in_the_history_counts_as_sent() {
        let (commands, incoming) = std::sync::mpsc::sync_channel(4);
        let mut sender = sender();
        let body = Zeroizing::new("p3-c2-n6".to_owned());
        assert!(sender.failed(2, body).is_none());
        // no retry before a snapshot shows that the text is not stored
        sender.retry.as_mut().unwrap().at = Instant::now();
        sender.push(&commands).unwrap();
        assert!(incoming.try_recv().is_err());
        let found = sender.see([(2, "p3-c2-n5"), (2, "p3-c2-n6")]);
        let (chat, body) = found.expect("the text is in the history");
        assert_eq!((chat, body.as_str()), (2, "p3-c2-n6"));
        assert!(sender.retry.is_none());
        sender.push(&commands).unwrap();
        assert!(incoming.try_recv().is_err(), "no retry");
    }

    #[test]
    fn a_client_ends_when_its_run_is_gone() {
        let until = START + 60_000;
        assert_eq!(orphaned(40, 40, until, until), None);
        let late = until + LIFE_AFTER_UNTIL_MS;
        assert_eq!(orphaned(40, 40, late - 1, until), None);
        // the parent died: the client now has another parent
        let gone = orphaned(40, 1, START, until).expect("parent gone");
        assert!(gone.contains("parent"), "{gone}");
        let old = orphaned(40, 40, late, until).expect("too late");
        assert!(old.contains("end of the sends"), "{old}");
    }

    #[test]
    fn a_text_is_skipped_after_five_retries() {
        let (commands, incoming) = std::sync::mpsc::sync_channel(4);
        let mut sender = sender();
        sender.queue.push_back(0);
        let body = || Zeroizing::new("p3-c2-n6".to_owned());
        for _ in 0..MAX_RETRIES {
            assert!(sender.failed(2, body()).is_none());
            assert!(sender.see([(2, "p3-c2-n5")]).is_none());
            sender.retry.as_mut().unwrap().at = Instant::now();
            sender.push(&commands).unwrap();
            let Ok(Command::Send(_, again)) = incoming.try_recv() else {
                panic!("no retry");
            };
            assert_eq!(again.as_str(), "p3-c2-n6");
        }
        let skipped = sender.failed(2, body()).expect("skipped");
        assert_eq!(skipped.as_str(), "p3-c2-n6");
        assert!(sender.retry.is_none());
        sender.push(&commands).unwrap();
        let Ok(Command::Send(_, next)) = incoming.try_recv() else {
            panic!("no next send");
        };
        assert_eq!(next.as_str(), "p3-c2-n7");
    }

    #[test]
    fn a_retry_that_goes_through_writes_one_sent_line() {
        let (commands, incoming) = std::sync::mpsc::sync_channel(4);
        let mut sender = sender();
        let body = || Zeroizing::new("p3-c2-n6".to_owned());
        let failed = Outcome::Failed(Some(2), body(), "no");
        assert!(sender
            .on_event(None::<[(usize, &str); 0]>, failed)
            .is_empty());
        let lines =
            sender.on_event(Some([(2, "p3-c2-n5")]), Outcome::Other);
        assert!(lines.is_empty());
        sender.retry.as_mut().unwrap().at = Instant::now();
        sender.push(&commands).unwrap();
        assert!(incoming.try_recv().is_ok());
        // the `Sent` snapshot has the text: still one line
        let lines = sender.on_event(
            Some([(2, "p3-c2-n5"), (2, "p3-c2-n6")]),
            Outcome::Sent(Some(2), body()),
        );
        assert_eq!(lines, [Line::Sent(2, body())]);
        assert!(sender.retry.is_none());
        // a later snapshot writes no line either
        let lines =
            sender.on_event(Some([(2, "p3-c2-n6")]), Outcome::Other);
        assert!(lines.is_empty());
    }

    #[test]
    fn a_retry_goes_with_no_snapshot_after_the_check_wait() {
        let mut sender = sender();
        sender.failed(2, Zeroizing::new("p3-c2-n6".to_owned()));
        let retry = sender.retry.as_ref().unwrap();
        assert!(!retry.due(retry.failed_at + RETRY_AFTER));
        assert!(retry.due(retry.failed_at + CHECK_WAIT));
    }

    #[test]
    fn a_text_parses() {
        assert_eq!(parse(&text(12, 3, 45)), Some((12, 3, 45)));
        assert_eq!(parse("p1-c2"), None);
        assert_eq!(parse("hello"), None);
    }

    #[test]
    fn the_log_skips_a_cut_line() {
        let content =
            "{\"got\":\"p1-c0-n1\",\"chat\":0,\"from\":1,\"at\":5}\n\
            {\"sent\":\"p0-c0-n1\",\"chat\":0,\"at\":6}\n\
            {\"got\":\"p1-c0-n2\",\"ch";
        let seen = read_seen(content);
        assert_eq!(seen, HashSet::from([(0, "p1-c0-n1".to_owned())]));
    }

    /// The `tnom-load` binary next to the test binary.
    fn tool() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        exe.ancestors()
            .skip(1)
            .take(2)
            .map(|dir| dir.join("tnom-load"))
            .find(|path| path.is_file())
            .expect("build tnom-load with --release first")
    }

    fn lines(path: &Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Each text that `from` sent is a "got" line of `to`.
    fn all_got(dir: &Path, from: usize, to: usize) -> (usize, bool) {
        let sent: HashSet<(u64, String)> =
            lines(&dir.join(format!("p{from}.jsonl")))
                .iter()
                .filter_map(|v| {
                    Some((v["chat"].as_u64()?, v["sent"].as_str()?.into()))
                })
                .collect();
        let got: HashSet<(u64, String)> =
            lines(&dir.join(format!("p{to}.jsonl")))
                .iter()
                .filter_map(|v| {
                    Some((v["chat"].as_u64()?, v["got"].as_str()?.into()))
                })
                .collect();
        (sent.len(), sent.is_subset(&got))
    }

    #[test]
    #[ignore = "starts tnomd and two clients for 30 s; release build"]
    fn two_clients_exchange_texts() {
        use crate::relay::Relay;
        use crate::server::Tnomd;
        use crate::setup::{make, Plan, Vouchers};
        let dir = tempfile::tempdir().unwrap();
        let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        let flags: Vec<String> =
            ["--daily-registrations", "1000"].map(String::from).to_vec();
        let mut tnomd =
            Tnomd::start(&dir.path().join("s"), any, any, &flags).unwrap();
        let relay_a = Relay::start(any, tnomd.listen()).unwrap();
        let relay_b = Relay::start(any, tnomd.listen()).unwrap();
        let plan = Plan::new(2, 4);
        let cut = plan.cut.len() as u32;
        let vouchers = Vouchers {
            open: tnomd.vouchers(2 - cut, relay_a.addr()).unwrap(),
            cut: tnomd.vouchers(cut, relay_b.addr()).unwrap(),
        };
        let run = dir.path().join("run");
        make(&plan, &run, &vouchers).unwrap();
        let start = now_ms();
        let until = start + 30_000;
        let mut children: Vec<std::process::Child> = (0..2)
            .map(|person| {
                std::process::Command::new(tool())
                    .args(["client", "--dir"])
                    .arg(&run)
                    .args(["--person", &person.to_string()])
                    .args(["--seed", "4"])
                    .args(["--start", &start.to_string()])
                    .args(["--until", &until.to_string()])
                    .spawn()
                    .unwrap()
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(90);
        let done = || {
            now_ms() > until
                && [(0, 1), (1, 0)].iter().all(|&(a, b)| {
                    let (count, got) = all_got(&run, a, b);
                    count > 0 && got
                })
        };
        while !done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(500));
        }
        for child in &children {
            // SAFETY: the pid is of our own running child.
            unsafe {
                libc::kill(child.id() as libc::pid_t, libc::SIGTERM)
            };
        }
        let stop = Instant::now() + QUIT_LIMIT + Duration::from_secs(3);
        let mut codes = Vec::new();
        for child in &mut children {
            let code = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break status.code();
                }
                if Instant::now() > stop {
                    let _ = child.kill();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            codes.push(code);
        }
        tnomd.stop();
        for (a, b) in [(0, 1), (1, 0)] {
            let (count, got) = all_got(&run, a, b);
            assert!(count > 0, "p{a} sent nothing");
            assert!(got, "p{b} did not get each text of p{a}");
        }
        // each sent text follows the counter of its chat from 1
        for person in 0..2 {
            let mut last: HashMap<u64, u64> = HashMap::new();
            for line in lines(&run.join(format!("p{person}.jsonl"))) {
                let Some(body) = line["sent"].as_str() else { continue };
                let (who, chat, n) = parse(body).unwrap();
                assert_eq!(who, person);
                let entry = last.entry(chat as u64).or_insert(0);
                assert_eq!(n, *entry + 1, "{body}");
                *entry = n;
            }
        }
        assert_eq!(codes, [Some(0), Some(0)], "the bounded quit");
        // the check of the histories, after the clients ended
        let manifest = Manifest::load(&run).unwrap();
        let histories = crate::check::read(&manifest).unwrap();
        let verdict = crate::check::verify(&manifest, &histories);
        assert!(verdict.passed(), "{}", verdict.summary());
        assert!(crate::check::integrity(&run, &tnomd.profile())
            .unwrap()
            .is_empty());
    }
}
