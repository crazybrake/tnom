//! Run 1: real clients with crashes on a timetable.
//!
//! The run directory `D` has `tnomd/` (the server, its password file,
//! and `tnomd.log`), `people/` (the profiles, the manifest, and for each
//! person `p{N}.jsonl` and the stderr in `p{N}.log`), and `report.md`.

use std::collections::HashMap;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};

use crate::check;
use crate::client::Schedule;
use crate::relay::Relay;
use crate::report::{self, Kill, Recovery, Window};
use crate::sample::Sampler;
use crate::server::Tnomd;
use crate::setup::{self, Plan, Rng};

/// The server is down this long after a kill.
const SERVER_DOWN_MS: u64 = 10_000;
/// A client is down 5 to 30 s after a kill.
const CLIENT_DOWN_MIN_MS: u64 = 5_000;
const CLIENT_DOWN_MAX_MS: u64 = 30_000;
/// A kill at a send comes up to this many ms after the send time.
const SEND_JITTER_MS: u64 = 50;
/// The longest cut of the network.
const CUT_MS: u64 = 60_000;
/// No new texts for this time at the end, so each pass ends.
const QUIET_MS: u64 = 120_000;
/// The time from the start of the clients to their first sends, so that
/// each profile opens first.
const LEAD_MS: u64 = 10_000;
/// A client quits in 12 s after SIGTERM; a little more for the exit.
const CLIENT_QUIT_WAIT: Duration = Duration::from_secs(15);
/// A wall clock that runs ahead of the monotonic clock by more than
/// this between two checks means the machine slept.
const SLEEP_GAP_MS: u64 = 5_000;
/// A wait for a planned time checks the clients this often.
const WATCH_EVERY: Duration = Duration::from_secs(1);
/// The clients whose CPU and memory are sampled.
const SAMPLED_CLIENTS: usize = 3;
/// The most findings of the check that the report names.
const MAX_FINDINGS: usize = 20;

pub struct Args {
    pub people: usize,
    pub minutes: u64,
    pub seed: u64,
    pub dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    KillServer,
    StartServer,
    /// SIGKILL to a person; true when the timetable put it 0 to 50 ms
    /// after a send of the person, so that it can hit the vault write.
    KillClient(usize, bool),
    StartClient(usize),
    /// Cut the network of the people behind relay B for this many ms.
    Cut(u64),
}

/// One action at a time in ms from the start of the sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub at: u64,
    pub action: Action,
}

/// The crashes of a run. Only the seed, the number of people, and the
/// minutes of sends give them. Each crash comes in the time of the
/// sends; the last restart comes before the end of the quiet time.
pub fn timetable(people: usize, minutes: u64, seed: u64) -> Vec<Step> {
    let load = minutes.max(1) * 60_000;
    let mut rng = Rng(seed ^ 0x7A11_7AB1_E000_0001);
    // a value in from..to (at least `from`)
    let mut pick = |from: u64, to: u64| {
        from + rng.next() % to.saturating_sub(from).max(1)
    };
    let begin = load / 10;
    let end = load * 9 / 10;
    let mut steps = Vec::new();
    // two server kills in a run of 20 minutes, one in a short run; each
    // in its own part of the time, so that they do not overlap
    let kills = (minutes / 10).clamp(1, 2);
    let span = end.saturating_sub(SERVER_DOWN_MS + begin) / kills;
    for part in 0..kills {
        let from = begin + part * span;
        let at = pick(from, from + span);
        steps.push(Step { at, action: Action::KillServer });
        steps.push(Step {
            at: at + SERVER_DOWN_MS,
            action: Action::StartServer,
        });
    }
    let cut = CUT_MS.min(load / 2);
    let at = pick(begin, load - cut);
    steps.push(Step { at, action: Action::Cut(cut) });
    let mut order = Rng(seed ^ 0x7A11_7AB1_E000_0002).shuffled(people);
    order.truncate((people / 10).clamp(1, people));
    for (index, person) in order.into_iter().enumerate() {
        // each second kill comes just after a send of the person: the
        // client has the same schedule (seed, person, people; the times
        // do not depend on the chats)
        let ticks = if index % 2 == 0 {
            let schedule =
                Schedule { seed, person, people, chats: 1, start: 0 };
            schedule.ticks(begin, end)
        } else {
            Vec::new()
        };
        let (at, at_send) = if ticks.is_empty() {
            (pick(begin, end), false)
        } else {
            let tick = ticks[pick(0, ticks.len() as u64) as usize];
            (tick.at + pick(0, SEND_JITTER_MS + 1), true)
        };
        let down = pick(CLIENT_DOWN_MIN_MS, CLIENT_DOWN_MAX_MS + 1);
        steps.push(Step {
            at,
            action: Action::KillClient(person, at_send),
        });
        steps.push(Step {
            at: at + down,
            action: Action::StartClient(person),
        });
    }
    steps.sort_by_key(|step| step.at);
    steps
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// The `tnom-load` binary for the clients: `TNOM_LOAD_BIN`, this
/// process, or for a test binary the one next to it.
fn tool_binary() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("TNOM_LOAD_BIN") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe()?;
    if exe.file_name().is_some_and(|name| name == "tnom-load") {
        return Ok(exe);
    }
    exe.ancestors()
        .skip(1)
        .take(2)
        .map(|dir| dir.join("tnom-load"))
        .find(|path| path.is_file())
        .context("tnom-load not found: build it with --release")
}

/// Raises the soft limit of open files to `want` if it is lower:
/// `tnomd` and the relays hold a descriptor for each connection. The
/// children get the same limit. Gives the soft limit after the change.
/// When the kernel refuses `want` (over `kern.maxfilesperproc`), the
/// next try is `OPEN_MAX`, 10 240.
pub(crate) fn raise_open_files(want: u64) -> u64 {
    const OPEN_MAX: libc::rlim_t = 10_240;
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: the calls only read and write this struct.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return 0;
        }
        let want = (want as libc::rlim_t).min(limit.rlim_max);
        if limit.rlim_cur < want {
            let old = limit.rlim_cur;
            limit.rlim_cur = want;
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                limit.rlim_cur = OPEN_MAX.min(want).max(old);
                libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
            }
        }
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return 0;
        }
    }
    limit.rlim_cur
}

/// Makes the run directory with mode 0700. A directory with files in it
/// is refused: a run starts clean.
pub(crate) fn prepare(dir: &Path) -> Result<PathBuf> {
    if dir.exists() {
        ensure!(
            std::fs::read_dir(dir)?.next().is_none(),
            "{} is not empty: delete it and run again",
            dir.display()
        );
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    // the clients run with this path; it must not depend on the cwd
    Ok(dir.canonicalize()?)
}

/// SIGTERM or SIGINT to the tool: the run stops, and each child stops
/// with it (the clients, then `tnomd`).
pub(crate) static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_stop(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

pub(crate) fn catch_stop() {
    let handler = on_stop as extern "C" fn(libc::c_int);
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
        libc::signal(libc::SIGINT, handler as libc::sighandler_t);
    }
}

/// Runs run 1 and writes `D/report.md`. Returns true on a pass. Only a
/// directory that is not empty, or a report that cannot be written,
/// gives an error.
pub fn run(args: &Args) -> Result<bool> {
    ensure!(args.people >= 2, "a run needs at least 2 people");
    ensure!(args.minutes >= 1, "a run needs at least 1 minute");
    let dir = prepare(&args.dir)?;
    raise_open_files(10_240);
    catch_stop();
    let mut found = report::Run1 {
        people: args.people,
        minutes: args.minutes,
        seed: args.seed,
        load_seconds: args.minutes * 60,
        ..report::Run1::default()
    };
    // a panic still gives a report; the children stop in the unwind
    let result =
        catch_unwind(AssertUnwindSafe(|| drive(args, &dir, &mut found)));
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => found.error = Some(format!("{error:#}")),
        Err(panic) => {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    panic.downcast_ref::<&str>().map(|s| s.to_string())
                })
                .unwrap_or_default();
            found.error = Some(format!("panic: {text}"));
        }
    }
    let path = dir.join("report.md");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    std::io::Write::write_all(&mut file, report::run1(&found).as_bytes())?;
    let verdict = if found.passed() { "pass" } else { "fail" };
    println!("Run 1: {verdict}; report: {}", path.display());
    Ok(found.passed())
}

/// The client processes of a run.
struct Clients {
    tool: PathBuf,
    dir: PathBuf,
    seed: u64,
    start: u64,
    until: u64,
    /// The running child of each person; `None` while it is down.
    children: Vec<Option<Child>>,
    /// The monotonic and the wall clock (UNIX ms) at the last check.
    clock: (Instant, u64),
}

/// The ms that the machine slept between two checks: the wall clock
/// ran `wall_ms` and the monotonic clock `mono` (which stops in a sleep
/// on macOS). A difference of `SLEEP_GAP_MS` or less is jitter.
pub(crate) fn slept(wall_ms: u64, mono: Duration) -> Option<u64> {
    let gap = wall_ms.saturating_sub(mono.as_millis() as u64);
    (gap > SLEEP_GAP_MS).then_some(gap)
}

impl Clients {
    fn spawn(&mut self, person: usize) -> Result<u32> {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.dir.join(format!("p{person}.log")))?;
        // the password comes from the manifest, not from this line
        let child = Command::new(&self.tool)
            .arg("client")
            .arg("--dir")
            .arg(&self.dir)
            .args(["--person", &person.to_string()])
            .args(["--seed", &self.seed.to_string()])
            .args(["--start", &self.start.to_string()])
            .args(["--until", &self.until.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .with_context(|| format!("client p{person} did not start"))?;
        let pid = child.id();
        self.children[person] = Some(child);
        Ok(pid)
    }

    /// SIGKILL: no cleanup, as a crash.
    fn kill(&mut self, person: usize) -> bool {
        let Some(mut child) = self.children[person].take() else {
            return false;
        };
        let _ = child.kill();
        let _ = child.wait();
        true
    }

    /// Each client that ended by itself is a problem; it stays down.
    fn ended(&mut self, start: u64, problems: &mut Vec<String>) {
        for (person, slot) in self.children.iter_mut().enumerate() {
            let Some(child) = slot else { continue };
            if let Ok(Some(status)) = child.try_wait() {
                let at = now_ms().saturating_sub(start) as f64 / 1000.0;
                problems.push(format!(
                    "client p{person} ended by itself at {at:.1} s \
                     ({status}); see p{person}.log"
                ));
                *slot = None;
            }
        }
    }

    /// Waits until the planned time `at` (UNIX ms) and watches the
    /// clients on the way. A SIGTERM or SIGINT to the tool ends the wait
    /// with an error. A sleep of the machine goes into `sleeps`: the
    /// events that were due then came together, so the run is invalid.
    fn wait_until(
        &mut self,
        at: u64,
        problems: &mut Vec<String>,
        sleeps: &mut Vec<String>,
    ) -> Result<()> {
        loop {
            self.ended(self.start, problems);
            let (mono, wall) = (Instant::now(), now_ms());
            let (last_mono, last_wall) = self.clock;
            let wall_ms = wall.saturating_sub(last_wall);
            if let Some(gap) = slept(wall_ms, mono - last_mono) {
                let at = last_wall.saturating_sub(self.start) as f64;
                sleeps.push(format!(
                    "the machine slept for {:.0} s at {:.1} s",
                    gap as f64 / 1000.0,
                    at / 1000.0
                ));
            }
            self.clock = (mono, wall);
            if STOP.load(Ordering::SeqCst) {
                bail!("the run was stopped by a signal");
            }
            let now = now_ms();
            if now >= at {
                return Ok(());
            }
            let left = Duration::from_millis(at - now);
            std::thread::sleep(left.min(WATCH_EVERY));
        }
    }

    /// SIGTERM to each client, then waits for each exit. A client that
    /// does not end in time, or ends with another code than 0, is a
    /// problem.
    fn stop_all(&mut self, problems: &mut Vec<String>) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut waiting = Vec::new();
        for (person, slot) in self.children.iter_mut().enumerate() {
            let Some(mut child) = slot.take() else { continue };
            // SAFETY: the pid is of our own running child.
            unsafe {
                libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
            }
            waiting.push((person, child.id()));
            let sender = sender.clone();
            std::thread::spawn(move || {
                let _ = sender.send((person, child.wait()));
            });
        }
        drop(sender);
        let deadline = Instant::now() + CLIENT_QUIT_WAIT;
        let mut done = std::collections::HashSet::new();
        while done.len() < waiting.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok((person, status)) = receiver.recv_timeout(left) else {
                break;
            };
            done.insert(person);
            match status {
                Ok(status) if status.success() => {}
                Ok(status) => problems.push(format!(
                    "client p{person} quit with {status}; see \
                     p{person}.log"
                )),
                Err(error) => problems
                    .push(format!("client p{person}: no exit: {error}")),
            }
        }
        for (person, pid) in waiting {
            if !done.contains(&person) {
                problems.push(format!(
                    "client p{person} did not end in {} s after SIGTERM",
                    CLIENT_QUIT_WAIT.as_secs()
                ));
                // SAFETY: the thread has not reaped it: it still runs.
                unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
            }
        }
    }
}

impl Drop for Clients {
    fn drop(&mut self) {
        for person in 0..self.children.len() {
            self.kill(person);
        }
    }
}

fn describe(action: Action, cut_people: usize) -> String {
    match action {
        Action::KillServer => "kill tnomd (SIGKILL)".to_owned(),
        Action::StartServer => "start tnomd".to_owned(),
        Action::KillClient(person, at_send) => {
            let when = if at_send { " at a send" } else { "" };
            format!("kill client p{person} (SIGKILL){when}")
        }
        Action::StartClient(person) => format!("start client p{person}"),
        Action::Cut(ms) => format!(
            "cut the network of {cut_people} people for {} s",
            ms / 1000
        ),
    }
}

fn drive(args: &Args, dir: &Path, found: &mut report::Run1) -> Result<()> {
    let any = "127.0.0.1:0".parse()?;
    // debug logs give a line with the code of each refused request
    let flags: Vec<String> = [
        "-vv",
        "--daily-registrations",
        "10000",
        "--max-connections",
        "11000",
    ]
    .map(String::from)
    .to_vec();
    let mut tnomd = Tnomd::start(&dir.join("tnomd"), any, any, &flags)?;
    let relay_a = Relay::start(any, tnomd.listen())?;
    let relay_b = Relay::start(any, tnomd.listen())?;
    tnomd.set_public(relay_a.addr());
    let plan = Plan::new(args.people, args.seed);
    let cut = plan.cut.len() as u32;
    let open = args.people as u32 - cut;
    // the first call starts tnomd again with relay A as its endpoint
    let vouchers = setup::Vouchers {
        open: tnomd.vouchers(open, relay_a.addr())?,
        cut: tnomd.vouchers(cut, relay_b.addr())?,
    };
    let people_dir = dir.join("people");
    let began = Instant::now();
    let manifest = setup::make(&plan, &people_dir, &vouchers)
        .context("setup failed")?;
    found.setup_seconds = Some(began.elapsed().as_secs_f64());
    found.setup_waits = manifest.waits;
    found.setup_reconnects = manifest.reconnects;

    let steps = timetable(args.people, args.minutes, args.seed);
    let sampler = Sampler::start(tnomd.profile());
    sampler.watch("tnomd", tnomd.pid());
    let start = now_ms() + LEAD_MS;
    let until = start + args.minutes * 60_000;
    let mut clients = Clients {
        tool: tool_binary()?,
        dir: people_dir.clone(),
        seed: args.seed,
        start,
        until,
        children: (0..args.people).map(|_| None).collect(),
        clock: (Instant::now(), now_ms()),
    };
    let killed: Vec<usize> = steps
        .iter()
        .filter_map(|step| match step.action {
            Action::KillClient(person, _) => Some(person),
            _ => None,
        })
        .collect();
    let mut sampled = 0;
    for person in 0..args.people {
        let pid = clients.spawn(person)?;
        // the sampled clients are not killed: their pid stays
        if sampled < SAMPLED_CLIENTS && !killed.contains(&person) {
            sampler.watch(&format!("client p{person}"), pid);
            sampled += 1;
        }
    }
    // UNIX ms of the last kill of a person, or of tnomd (`None`)
    let mut killed_at: HashMap<Option<usize>, u64> = HashMap::new();
    // (the person or none for tnomd, UNIX ms of the kill and restart)
    let mut restarts: Vec<(Option<usize>, u64, u64)> = Vec::new();
    // (person, UNIX ms, at a send) of each client kill
    let mut kills: Vec<(usize, u64, bool)> = Vec::new();
    // UNIX ms of the start and the end of each cut
    let mut cuts: Vec<(u64, u64)> = Vec::new();
    let problems = &mut found.client_problems;
    let sleeps = &mut found.sleeps;
    for step in &steps {
        clients.wait_until(start + step.at, problems, sleeps)?;
        match step.action {
            Action::KillServer => {
                killed_at.insert(None, now_ms());
                tnomd.kill();
            }
            Action::StartServer => {
                tnomd.restart()?;
                sampler.watch("tnomd", tnomd.pid());
                let kill = killed_at.get(&None).copied().unwrap_or(0);
                restarts.push((None, kill, now_ms()));
            }
            Action::KillClient(person, at_send) => {
                let now = now_ms();
                if clients.kill(person) {
                    killed_at.insert(Some(person), now);
                    kills.push((person, now, at_send));
                }
            }
            Action::StartClient(person) => {
                // a client that ended by itself stays down
                if let Some(kill) = killed_at.get(&Some(person)).copied() {
                    clients.spawn(person)?;
                    restarts.push((Some(person), kill, now_ms()));
                }
            }
            Action::Cut(ms) => {
                relay_b.cut_all(Duration::from_millis(ms));
                let now = now_ms();
                cuts.push((now, now + ms));
            }
        }
        let at = now_ms().saturating_sub(start);
        found.events.push((at, describe(step.action, plan.cut.len())));
    }
    clients.wait_until(until, problems, sleeps)?;
    found.events.push((until - start, "end of the sends".to_owned()));
    clients.wait_until(until + QUIET_MS, problems, sleeps)?;
    clients.stop_all(problems);
    found
        .events
        .push((now_ms().saturating_sub(start), "stop each client".into()));
    found.samples = Some(sampler.stop());
    tnomd.stop();
    relay_a.stop();
    relay_b.stop();

    let lines = report::read_lines(&people_dir, args.people);
    found.skips = report::read_skips(&people_dir, args.people);
    found.planned = planned(args.people, args.seed, start, until);
    let receipts = report::receipts(&lines);
    found.latencies = receipts.iter().map(|r| r.latency()).collect();
    let mut windows = Vec::new();
    for (person, kill, restart) in restarts {
        let (what, after) = match person {
            Some(person) => (
                format!("client p{person}"),
                report::recovery(&lines, restart, person),
            ),
            None => (
                "tnomd".to_owned(),
                report::server_recovery(&lines, restart),
            ),
        };
        // with no recovery the window lasts to the end of the run
        let to = after.map_or(u64::MAX, |after| restart + after);
        windows.push(Window { from: kill, to, person });
        found.recoveries.push(Recovery {
            what,
            at: restart.saturating_sub(start),
            after,
        });
    }
    for (from, to) in cuts {
        for &person in &plan.cut {
            windows.push(Window { from, to, person: Some(person) });
        }
    }
    found.calm_latencies = report::outside(&receipts, &windows);
    for (person, at, at_send) in kills {
        let sent_before = lines.iter().any(|line| {
            line.sent
                && line.person == person
                && line.at <= at
                && at - line.at <= report::SENT_BEFORE_MS
        });
        found.kills.push(Kill {
            person,
            at: at.saturating_sub(start),
            at_send,
            sent_before,
        });
    }
    let log = dir.join("tnomd").join("tnomd.log");
    found.refusals = report::refusals(
        &std::fs::read_to_string(log).unwrap_or_default(),
    );

    let histories = check::read(&manifest)?;
    let verdict = check::verify(&manifest, &histories);
    found.check = Some(verdict.summary());
    found.check_passed = verdict.passed();
    found.findings = findings(&verdict);
    found.texts = Some(own_texts(&histories));
    found.integrity =
        Some(check::integrity(&people_dir, &tnomd.profile())?);
    found.logs_with_text = Some(
        check::no_text_in_logs(dir, &histories)
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
    );
    Ok(())
}

/// The sends of the schedules of all people from `start` to `until`.
/// A client that is down misses its sends, so the run sends fewer.
fn planned(people: usize, seed: u64, start: u64, until: u64) -> u64 {
    (0..people)
        .map(|person| {
            let schedule =
                Schedule { seed, person, people, chats: 1, start };
            schedule.ticks(start, until).len() as u64
        })
        .sum()
}

/// The own texts that left their sender (not queued, not failed).
fn own_texts(histories: &check::Histories) -> u64 {
    use im_core::client::Delivery;
    histories
        .people
        .iter()
        .flatten()
        .flat_map(|person| person.chats.values())
        .flat_map(|chat| chat.own.iter())
        .filter(|(_, delivery)| {
            !matches!(delivery, Delivery::Queued | Delivery::Failed)
        })
        .count() as u64
}

/// The first findings of the check, one line each.
fn findings(verdict: &check::Verdict) -> Vec<String> {
    let mut lines = Vec::new();
    let kinds = [
        ("lost", &verdict.lost),
        ("doubled", &verdict.doubled),
        ("out of order", &verdict.out_of_order),
        ("ghost", &verdict.ghosts),
        ("queued", &verdict.queued),
    ];
    for (name, list) in kinds {
        for finding in list {
            lines.push(format!(
                "{name}: person {}, chat {}, {}",
                finding.person, finding.chat, finding.text
            ));
        }
    }
    for person in &verdict.unreadable {
        lines.push(format!("unreadable: person {person}"));
    }
    for (person, chat) in &verdict.missing_chat {
        lines.push(format!("missing chat: person {person}, chat {chat}"));
    }
    for (person, chat) in &verdict.history_differs {
        lines.push(format!(
            "history differs: person {person}, chat {chat}"
        ));
    }
    lines.truncate(MAX_FINDINGS);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(steps: &[Step], test: impl Fn(&Action) -> bool) -> usize {
        steps.iter().filter(|step| test(&step.action)).count()
    }

    #[test]
    fn the_timetable_is_the_same_for_a_seed() {
        let a = timetable(100, 20, 7);
        assert_eq!(a, timetable(100, 20, 7));
        assert_ne!(a, timetable(100, 20, 8));
        let load = 20 * 60_000;
        assert_eq!(count(&a, |x| *x == Action::KillServer), 2);
        assert_eq!(count(&a, |x| *x == Action::StartServer), 2);
        assert_eq!(count(&a, |x| matches!(x, Action::KillClient(..))), 10);
        assert_eq!(count(&a, |x| matches!(x, Action::Cut(60_000))), 1);
        assert!(a.windows(2).all(|w| w[0].at <= w[1].at));
        for step in &a {
            match step.action {
                Action::KillServer => {
                    assert!(step.at < load);
                    assert!(a.contains(&Step {
                        at: step.at + SERVER_DOWN_MS,
                        action: Action::StartServer,
                    }));
                }
                Action::KillClient(person, _) => {
                    assert!(step.at < load && person < 100);
                    let start = a
                        .iter()
                        .find(|s| s.action == Action::StartClient(person))
                        .unwrap();
                    let down = start.at - step.at;
                    assert!(
                        (CLIENT_DOWN_MIN_MS..=CLIENT_DOWN_MAX_MS)
                            .contains(&down),
                        "{down}"
                    );
                }
                Action::Cut(length) => assert!(step.at + length <= load),
                _ => {}
            }
        }
        // ten people, each killed one time
        let mut killed: Vec<usize> = a
            .iter()
            .filter_map(|s| match s.action {
                Action::KillClient(p, _) => Some(p),
                _ => None,
            })
            .collect();
        killed.sort();
        killed.dedup();
        assert_eq!(killed.len(), 10);
        // the short run: one crash of each kind
        let short = timetable(5, 2, 1);
        assert_eq!(count(&short, |x| *x == Action::KillServer), 1);
        assert_eq!(
            count(&short, |x| matches!(x, Action::KillClient(..))),
            1
        );
        assert_eq!(count(&short, |x| matches!(x, Action::Cut(_))), 1);
        assert!(short.iter().all(|s| s.at < 2 * 60_000 + QUIET_MS));
    }

    #[test]
    fn half_the_client_kills_come_just_after_a_send() {
        let (people, minutes, seed) = (100, 20, 7);
        let steps = timetable(people, minutes, seed);
        let load = minutes * 60_000;
        let mut at_send = 0;
        for step in &steps {
            let Action::KillClient(person, true) = step.action else {
                continue;
            };
            at_send += 1;
            let schedule =
                Schedule { seed, person, people, chats: 1, start: 0 };
            let ticks = schedule.ticks(0, load);
            assert!(
                ticks.iter().any(|tick| tick.at <= step.at
                    && step.at - tick.at <= SEND_JITTER_MS),
                "p{person} at {}",
                step.at
            );
        }
        assert_eq!(at_send, 5);
        // the one kill of the short run is at a send
        let short = timetable(5, 2, 1);
        assert!(short
            .iter()
            .any(|s| matches!(s.action, Action::KillClient(_, true))));
    }

    #[test]
    fn the_plan_has_the_texts_of_each_schedule() {
        let start = 1_800_000_000_000;
        let found = planned(100, 1, start, start + 20 * 60_000);
        // about one text each 20 s for each person, and the bursts
        assert!((5_000..9_000).contains(&found), "{found}");
        assert_eq!(planned(100, 1, start, start), 0);
    }

    #[test]
    fn a_client_lives_past_the_end_of_a_whole_run() {
        // the run stops its clients after the quiet time; a client
        // must not end by itself before that
        let stop = QUIET_MS + CLIENT_QUIT_WAIT.as_millis() as u64;
        assert!(crate::client::LIFE_AFTER_UNTIL_MS > 2 * stop);
    }

    #[test]
    fn a_sleep_is_a_wall_clock_ahead_of_the_monotonic_one() {
        let second = Duration::from_secs(1);
        // no gap
        assert_eq!(slept(1_000, second), None);
        // a small jitter of the clocks
        assert_eq!(slept(1_300, second), None);
        assert_eq!(slept(900, second), None);
        // the machine slept 10 s
        assert_eq!(slept(11_000, second), Some(10_000));
    }

    #[test]
    #[ignore = "a run of about 5 minutes with tnomd and 5 clients; release"]
    fn a_short_run1_passes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run");
        let args =
            Args { people: 5, minutes: 2, seed: 1, dir: path.clone() };
        let passed = run(&args).unwrap();
        let report =
            std::fs::read_to_string(path.join("report.md")).unwrap();
        println!("{report}");
        assert!(passed, "{report}");
        assert!(report.contains("- verdict: pass"));
        // each client and tnomd wrote its stderr under the run
        assert!(path.join("tnomd").join("tnomd.log").is_file());
        assert!(path.join("people").join("p0.log").is_file());
        // a second run in the same directory is refused
        assert!(run(&args).is_err());
    }
}
