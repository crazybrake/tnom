//! The people and the chats of run 1. `Plan` says who is in which chat.
//! `make` makes the profiles with the client code of `tnom`, over the
//! real network, and writes the `Manifest` that the later steps read.
//!
//! Gateways: a profile has one gateway for each server pin. A person on
//! relay B joins a chat whose code names relay A with the same gateway,
//! because the client finds the gateway by the pin, not by the endpoint.
//! So one tnomd behind two relays needs no second gateway.

use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{ensure, Context, Result};
use im_core::client::{
    Client, ConnectionInfo, Connector, InviteOptions, NewDirect, Setup,
};
use im_core::group::InviteKind;
use im_core::mailbox::{Mailbox, ServiceError};
use im_core::vault::Vault;
use im_net::RemoteMailbox;
use im_wire::{Code, Operation, Reply};
use rand::RngCore;
use serde::{Deserialize, Serialize};

const MANIFEST: &str = "manifest.json";
/// Time for a chat to settle before it counts as stuck: a base, and
/// more for each member, because each round syncs each member.
const SETTLE_BASE: Duration = Duration::from_secs(60);
const SETTLE_PER_MEMBER: Duration = Duration::from_secs(3);
/// A group log takes at most 300 appends a minute. A refused step
/// waits for the next window: the pause between tries, and the time
/// that each wait of a step may take at most.
const QUOTA_PAUSE: Duration = Duration::from_secs(2);
const QUOTA_WINDOW: Duration = Duration::from_secs(70);
const MAX_CHATS_OF_PERSON: usize = 6;
const MIN_CHATS_OF_PERSON: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Direct,
    Group,
}

/// One chat of the plan. The first member makes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatPlan {
    pub number: usize,
    pub kind: Kind,
    pub members: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub people: usize,
    pub seed: u64,
    pub chats: Vec<ChatPlan>,
    /// The people behind the cut relay, sorted.
    pub cut: Vec<usize>,
}

/// A small fixed generator: the plan must not change with a library.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub(crate) fn shuffled(&mut self, n: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            all.swap(i, self.below(i + 1));
        }
        all
    }
}

impl Plan {
    /// For 100 people: 4 groups of 10 and 2 groups of 50, direct chats up
    /// to 3 to 6 chats for each person, and 20 people behind the cut
    /// relay. Fewer people scale these numbers down.
    pub fn new(people: usize, seed: u64) -> Plan {
        let mut rng = Rng(seed);
        let mut cut = rng.shuffled(people);
        cut.truncate((people / 5).max(1).min(people));
        cut.sort();
        let small = (people * 4 / 100).max(1);
        let big = people * 2 / 100;
        let mut sizes = vec![people.min(10); small];
        sizes.extend(vec![(people / 2).min(50); big]);
        let mut chats = Vec::new();
        let mut count = vec![0usize; people];
        for size in sizes {
            let members: Vec<usize> =
                rng.shuffled(people).into_iter().take(size).collect();
            for &member in &members {
                count[member] += 1;
            }
            chats.push(ChatPlan {
                number: chats.len(),
                kind: Kind::Group,
                members,
            });
        }
        let mut need: Vec<usize> = count
            .iter()
            .map(|&have| {
                let target = MIN_CHATS_OF_PERSON
                    + rng.below(MAX_CHATS_OF_PERSON - 2);
                target.saturating_sub(have)
            })
            .collect();
        let mut pairs = BTreeSet::new();
        // first the wish of each person, then the minimum
        for floor in [true, false] {
            for person in rng.shuffled(people) {
                while if floor {
                    count[person] < MIN_CHATS_OF_PERSON
                } else {
                    need[person] > 0
                } {
                    let others: Vec<usize> = (0..people)
                        .filter(|&other| {
                            other != person
                                && count[other] < MAX_CHATS_OF_PERSON
                                && (floor || need[other] > 0)
                                && !pairs.contains(&pair(person, other))
                        })
                        .collect();
                    if others.is_empty() {
                        break;
                    }
                    let other = others[rng.below(others.len())];
                    pairs.insert(pair(person, other));
                    for who in [person, other] {
                        count[who] += 1;
                        need[who] = need[who].saturating_sub(1);
                    }
                    let (first, second) = if rng.below(2) == 0 {
                        (person, other)
                    } else {
                        (other, person)
                    };
                    chats.push(ChatPlan {
                        number: chats.len(),
                        kind: Kind::Direct,
                        members: vec![first, second],
                    });
                }
            }
        }
        Plan { people, seed, chats, cut }
    }

    pub fn is_cut(&self, person: usize) -> bool {
        self.cut.binary_search(&person).is_ok()
    }
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Own {
    pub chat: usize,
    /// The chat ID inside the profile of this person.
    pub id: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Person {
    pub index: usize,
    pub profile: PathBuf,
    pub password: String,
    pub cut: bool,
    pub chats: Vec<Own>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub seed: u64,
    pub people: Vec<Person>,
    pub chats: Vec<ChatPlan>,
    /// Pauses of setup for the rate of a group log.
    #[serde(default)]
    pub waits: u32,
    /// Pauses of setup after a lost connection: the server closes one
    /// with no frame for `--idle-timeout`.
    #[serde(default)]
    pub reconnects: u32,
}

/// The pauses of setup, by the reason.
#[derive(Debug, Default)]
pub struct Waits {
    /// The server refused for the rate of a group log.
    pub quota: u32,
    /// A connection was lost: the next try makes a new one.
    pub reconnects: u32,
}

impl Manifest {
    pub fn load(dir: &Path) -> Result<Manifest> {
        let path = dir.join(MANIFEST);
        let text = std::fs::read(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        Ok(serde_json::from_slice(&text)?)
    }

    fn save(&self, dir: &Path) -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(dir.join(MANIFEST))?;
        // `mode` counts only for a new file
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// A TLS connection with the pin of the code that makes a new one after
/// a transport error, as the worker of `tnom` does. `RemoteMailbox`
/// alone gives no connection after it: the failed request took it.
struct Redial {
    connection: ConnectionInfo,
    remote: Option<RemoteMailbox>,
    deadline: Option<Instant>,
}

impl Redial {
    fn remote(&mut self) -> Result<&mut RemoteMailbox> {
        if self.remote.is_none() {
            self.remote = Some(RemoteMailbox::connect_with_deadline(
                &self.connection.endpoint,
                self.connection.pin.clone(),
                self.deadline,
            )?);
        }
        let deadline = self.deadline;
        let remote = self.remote.as_mut().context("no connection")?;
        remote.set_deadline(deadline);
        Ok(remote)
    }
}

impl Mailbox for Redial {
    fn request(&mut self, operation: Operation) -> Result<Reply> {
        let result = self.remote()?.request(operation);
        if result.as_ref().is_err_and(|e| !e.is::<ServiceError>()) {
            self.remote = None;
        }
        result
    }

    fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.deadline = deadline;
    }
}

/// The connector of `tnom`: a TLS connection with the pin of the code.
fn connector() -> Box<dyn Connector> {
    Box::new(|connection: &ConnectionInfo| {
        let mut mailbox = Redial {
            connection: connection.clone(),
            remote: None,
            deadline: None,
        };
        mailbox.remote()?;
        Ok(Box::new(mailbox) as Box<dyn Mailbox>)
    })
}

fn once() -> InviteOptions {
    InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    }
}

/// True when the server refused for the rate of a log: a real client
/// tries again at a later pass.
fn is_quota(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Quota))
    )
}

/// True when a connection failed (read, write, closed, or none): the
/// server closes an idle connection, and the next try makes a new one.
fn is_transport(error: &anyhow::Error) -> bool {
    if error.downcast_ref::<ServiceError>().is_some() {
        return false;
    }
    error.chain().any(|cause| {
        cause.is::<std::io::Error>() || {
            let text = cause.to_string();
            [
                "could not read service response",
                "request write failed",
                "connection unavailable",
            ]
            .iter()
            .any(|known| text.contains(known))
        }
    })
}

/// Runs `step`; a `Quota` refusal or a lost connection counts in
/// `waits`, pauses, and tries again until `limit` after the start.
/// Another error ends it.
fn patient<T>(
    waits: &mut Waits,
    limit: Duration,
    mut step: impl FnMut() -> Result<T>,
) -> Result<T> {
    let deadline = Instant::now() + limit;
    loop {
        match step() {
            Err(error) if is_quota(&error) || is_transport(&error) => {
                ensure!(
                    Instant::now() < deadline,
                    "still failing after {} s: {error:#}",
                    limit.as_secs()
                );
                if is_quota(&error) {
                    waits.quota += 1;
                } else {
                    waits.reconnects += 1;
                }
                std::thread::sleep(QUOTA_PAUSE);
            }
            other => return other,
        }
    }
}

fn chat_ids(client: &Client) -> Result<BTreeSet<String>> {
    Ok(client.snapshot()?.chats.into_iter().map(|chat| chat.id).collect())
}

/// Syncs the clients in rounds until each chat is ready and, for a
/// group, has all `size` members.
fn settle(
    clients: &mut [Client],
    chats: &[(usize, String)],
    size: Option<usize>,
    waits: &mut Waits,
) -> Result<()> {
    let wait = SETTLE_BASE
        + QUOTA_WINDOW
        + SETTLE_PER_MEMBER * chats.len() as u32;
    let deadline = Instant::now() + wait;
    loop {
        for (person, _) in chats {
            match clients[*person].sync() {
                Err(error) if is_quota(&error) => {
                    waits.quota += 1;
                    std::thread::sleep(QUOTA_PAUSE);
                }
                Err(error) if is_transport(&error) => {
                    waits.reconnects += 1;
                    std::thread::sleep(QUOTA_PAUSE);
                }
                other => other?,
            }
        }
        let mut done = true;
        for (person, id) in chats {
            let snapshot = clients[*person].snapshot()?;
            let view = snapshot.chats.iter().find(|chat| &chat.id == id);
            done &= view.is_some_and(|chat| {
                chat.setup == Setup::Ready
                    && size.is_none_or(|size| chat.members.len() == size)
            });
        }
        if done {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "a chat did not settle in {} s",
            wait.as_secs()
        );
    }
}

/// The voucher codes of a run, by the relay that they name. Each person
/// behind the cut relay takes the next code of `cut`; each other person
/// takes the next code of `open`, both in person order.
pub struct Vouchers {
    pub open: Vec<String>,
    pub cut: Vec<String>,
}

/// The codes in a text file: one for each line, no blank lines.
pub fn read_codes(path: &Path) -> Result<Vec<String>> {
    Ok(std::fs::read_to_string(path)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

fn random_password() -> Result<String> {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.try_fill_bytes(&mut bytes)?;
    Ok(hex::encode(bytes))
}

fn private_dir(path: &Path) -> Result<()> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    std::fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(0o700),
    )?;
    Ok(())
}

/// Makes the profiles under `dir` (`p0`, `p1`, ...), redeems one voucher
/// for each person, makes the chats of the plan, and
/// writes the manifest. Each profile is closed at the end.
pub fn make(
    plan: &Plan,
    dir: &Path,
    vouchers: &Vouchers,
) -> Result<Manifest> {
    ensure!(
        vouchers.cut.len() == plan.cut.len()
            && vouchers.open.len() == plan.people - plan.cut.len(),
        "need {} cut and {} open vouchers",
        plan.cut.len(),
        plan.people - plan.cut.len()
    );
    // no resume: a failed setup is deleted and made again
    if dir.exists() {
        ensure!(
            std::fs::read_dir(dir)?.next().is_none(),
            "{} is not empty: delete it and run setup again",
            dir.display()
        );
    }
    private_dir(dir)?;
    let (mut open, mut cut) = (vouchers.open.iter(), vouchers.cut.iter());
    let mut people = Vec::new();
    let mut clients = Vec::new();
    for index in 0..plan.people {
        let voucher =
            if plan.is_cut(index) { &mut cut } else { &mut open }
                .next()
                .context("too few vouchers")?;
        let profile = dir.join(format!("p{index}"));
        let password = random_password()?;
        // `Vault::create` refuses a path that exists, so the directory
        // cannot be made first; it makes the profile in a 0700 stage
        // directory, and this call only confirms the mode
        let vault = Vault::create(&profile, password.as_bytes())?;
        private_dir(&profile)?;
        let client = Client::initialize_with_voucher(
            vault,
            connector(),
            voucher,
        )
        .with_context(|| format!("person {index} did not register"))?;
        clients.push(client);
        people.push(Person {
            index,
            profile,
            password,
            cut: plan.is_cut(index),
            chats: Vec::new(),
        });
    }
    let mut waits = Waits::default();
    for chat in &plan.chats {
        let ids = match chat.kind {
            Kind::Group => make_group(&mut clients, chat, &mut waits),
            Kind::Direct => make_direct(&mut clients, chat, &mut waits),
        }
        .with_context(|| format!("chat {} not made", chat.number))?;
        ensure!(
            ids.len() == chat.members.len(),
            "chat {}: {} ids for {} members",
            chat.number,
            ids.len(),
            chat.members.len()
        );
        for (&person, id) in chat.members.iter().zip(ids) {
            people[person].chats.push(Own { chat: chat.number, id });
        }
    }
    let manifest = Manifest {
        seed: plan.seed,
        people,
        chats: plan.chats.clone(),
        waits: waits.quota,
        reconnects: waits.reconnects,
    };
    manifest.save(dir)?;
    println!(
        "setup: {} waits on the log rate, {} reconnects",
        waits.quota, waits.reconnects
    );
    drop(clients);
    Ok(manifest)
}

/// The chat IDs of the members, in the order of `chat.members`.
fn make_group(
    clients: &mut [Client],
    chat: &ChatPlan,
    waits: &mut Waits,
) -> Result<Vec<String>> {
    // a step may wait for one rate window, and more in a large group
    let limit =
        QUOTA_WINDOW + SETTLE_PER_MEMBER * chat.members.len() as u32;
    let owner = chat.members[0];
    let title = format!("Group {}", chat.number);
    // a lost request may have made the group: take the chat that the
    // lost call made instead of a second one
    let group = patient(waits, limit, || {
        let before = chat_ids(&clients[owner])?;
        match clients[owner].create_group(&title) {
            Err(error) if is_transport(&error) => {
                let made = chat_ids(&clients[owner])?
                    .difference(&before)
                    .next()
                    .cloned();
                made.ok_or(error)
            }
            other => other,
        }
    })?;
    let mut ids = vec![group];
    for &member in &chat.members[1..] {
        let code = patient(waits, limit, || {
            clients[owner].create_invite(ids[0].clone(), once())
        })?;
        ids.push(patient(waits, limit, || clients[member].join(&code))?);
        // the owner adds one member at a time: a new invitation waits
        // for the commit of the last one
        for _ in 0..2 {
            patient(waits, limit, || clients[member].sync())?;
            patient(waits, limit, || clients[owner].sync())?;
        }
    }
    let all: Vec<(usize, String)> =
        chat.members.iter().copied().zip(ids.iter().cloned()).collect();
    settle(clients, &all, Some(chat.members.len()), waits)?;
    Ok(ids)
}

fn make_direct(
    clients: &mut [Client],
    chat: &ChatPlan,
    waits: &mut Waits,
) -> Result<Vec<String>> {
    let limit = QUOTA_WINDOW;
    let (first, second) = (chat.members[0], chat.members[1]);
    let name = NewDirect { name: format!("c{}", chat.number), note: None };
    // the code of a lost call is lost too, so a retry makes a second
    // chat (the first stays unused); `before` is taken at each try, so
    // the new chat is the one of the call that worked
    let mut before = BTreeSet::new();
    let code = patient(waits, limit, || {
        before = chat_ids(&clients[first])?;
        clients[first].create_contact(&name)
    })?;
    let second_id = patient(waits, limit, || clients[second].join(&code))?;
    let first_id = chat_ids(&clients[first])?
        .difference(&before)
        .next()
        .cloned()
        .context("the chat of the maker is missing")?;
    settle(
        clients,
        &[(first, first_id.clone()), (second, second_id.clone())],
        None,
        waits,
    )?;
    Ok(vec![first_id, second_id])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(plan: &Plan) -> Vec<usize> {
        let mut sizes: Vec<usize> = plan
            .chats
            .iter()
            .filter(|chat| chat.kind == Kind::Group)
            .map(|chat| chat.members.len())
            .collect();
        sizes.sort();
        sizes
    }

    #[test]
    fn only_the_log_rate_is_a_wait() {
        let quota =
            anyhow::Error::new(ServiceError(Code::Quota)).context("sync");
        assert!(is_quota(&quota));
        let other = anyhow::Error::new(ServiceError(Code::Unauthorized));
        assert!(!is_quota(&other));
        assert!(!is_quota(&anyhow::anyhow!("quota")));
        let mut waits = Waits::default();
        let mut tries = 0;
        let done = patient(&mut waits, Duration::from_secs(30), || {
            tries += 1;
            if tries < 2 {
                Err(anyhow::Error::new(ServiceError(Code::Quota)))
            } else {
                Ok(tries)
            }
        });
        assert_eq!((done.unwrap(), waits.quota), (2, 1));
        let failed: Result<()> = patient(&mut waits, QUOTA_WINDOW, || {
            Err(anyhow::Error::new(ServiceError(Code::Unauthorized)))
        });
        assert!(failed.is_err());
        assert_eq!(waits.quota, 1);
        assert_eq!(waits.reconnects, 0);
    }

    #[test]
    fn a_lost_connection_is_a_reconnect() {
        let lost = anyhow::anyhow!("peer closed")
            .context("could not read service response");
        assert!(is_transport(&lost));
        assert!(is_transport(&anyhow::Error::new(std::io::Error::from(
            std::io::ErrorKind::BrokenPipe
        ))));
        let code = anyhow::Error::new(ServiceError(Code::Unauthorized))
            .context("could not read service response");
        assert!(!is_transport(&code));
        assert!(!is_transport(&anyhow::anyhow!("bad invite code")));
        let mut waits = Waits::default();
        let mut tries = 0;
        let done = patient(&mut waits, Duration::from_secs(30), || {
            tries += 1;
            if tries < 3 {
                Err(anyhow::anyhow!("connection unavailable"))
            } else {
                Ok(tries)
            }
        });
        assert_eq!(
            (done.unwrap(), waits.reconnects, waits.quota),
            (3, 2, 0)
        );
    }

    #[test]
    fn the_plan_is_the_same_for_a_seed() {
        let a = Plan::new(100, 7);
        let b = Plan::new(100, 7);
        assert_eq!(a.chats, b.chats);
        assert_eq!(a.cut, b.cut);
        let c = Plan::new(100, 8);
        assert_ne!(a.chats, c.chats);
    }

    #[test]
    fn each_group_has_its_size() {
        let plan = Plan::new(100, 1);
        assert_eq!(sizes(&plan), [10, 10, 10, 10, 50, 50]);
        assert_eq!(plan.cut.len(), 20);
        let mut count = vec![0; 100];
        for chat in &plan.chats {
            let mut members = chat.members.clone();
            members.sort();
            members.dedup();
            assert_eq!(members.len(), chat.members.len(), "{chat:?}");
            if chat.kind == Kind::Direct {
                assert_eq!(members.len(), 2);
            }
            for &member in &members {
                count[member] += 1;
            }
        }
        for (person, chats) in count.iter().enumerate() {
            assert!((3..=6).contains(chats), "p{person}: {chats}");
        }
    }

    #[test]
    fn a_small_plan_scales_down() {
        let plan = Plan::new(5, 1);
        assert_eq!(sizes(&plan), [5]);
        assert_eq!(plan.cut.len(), 1);
        for person in 0..5 {
            assert!(plan
                .chats
                .iter()
                .any(|c| c.members.contains(&person)));
        }
    }

    #[test]
    #[ignore = "starts a real tnomd and relays; needs the release build"]
    fn setup_makes_five_people() {
        use crate::relay::Relay;
        use crate::server::Tnomd;
        let dir = tempfile::tempdir().unwrap();
        let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        let flags: Vec<String> =
            ["--daily-registrations", "1000"].map(String::from).to_vec();
        let mut tnomd =
            Tnomd::start(&dir.path().join("s"), any, any, &flags).unwrap();
        let relay_a = Relay::start(any, tnomd.listen()).unwrap();
        let relay_b = Relay::start(any, tnomd.listen()).unwrap();
        let plan = Plan::new(5, 3);
        let cut = plan.cut.len();
        let vouchers = Vouchers {
            open: tnomd
                .vouchers((5 - cut) as u32, relay_a.addr())
                .unwrap(),
            cut: tnomd.vouchers(cut as u32, relay_b.addr()).unwrap(),
        };
        let run = dir.path().join("run");
        let manifest = make(&plan, &run, &vouchers).unwrap();
        // no resume: a second setup in the same directory is refused
        make(&plan, &run, &vouchers).unwrap_err();
        let mode = |path: &Path| {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode(&run), 0o700);
        assert_eq!(mode(&run.join("manifest.json")), 0o600);
        assert_eq!(manifest.people.len(), 5);
        let loaded = Manifest::load(&run).unwrap();
        for person in &loaded.people {
            let vault =
                Vault::open(&person.profile, person.password.as_bytes())
                    .unwrap();
            assert_eq!(mode(&person.profile), 0o700);
            let client = Client::open(vault, connector()).unwrap();
            let snapshot = client.snapshot().unwrap();
            // one gateway for each profile, on its own relay
            assert_eq!(snapshot.gateways.len(), 1, "p{}", person.index);
            let relay = if person.cut { &relay_b } else { &relay_a };
            assert_eq!(
                snapshot.gateways[0].endpoint,
                relay.addr().to_string()
            );
            for own in &person.chats {
                let plan = &loaded.chats[own.chat];
                let view = snapshot
                    .chats
                    .iter()
                    .find(|chat| chat.id == own.id)
                    .expect("the chat is in the profile");
                assert_eq!(view.setup, Setup::Ready);
                if plan.kind == Kind::Group {
                    assert_eq!(view.members.len(), plan.members.len());
                }
            }
            let expected = loaded
                .chats
                .iter()
                .filter(|chat| chat.members.contains(&person.index))
                .count();
            assert_eq!(person.chats.len(), expected);
        }
        tnomd.stop();
    }

    #[test]
    #[ignore = "starts a real tnomd and relays; needs the release build"]
    fn an_idle_connection_is_closed_and_the_client_reconnects() {
        use crate::relay::Relay;
        use crate::server::Tnomd;
        let dir = tempfile::tempdir().unwrap();
        let any: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
        let flags: Vec<String> =
            ["--daily-registrations", "1000", "--idle-timeout", "10"]
                .map(String::from)
                .to_vec();
        let mut tnomd =
            Tnomd::start(&dir.path().join("s"), any, any, &flags).unwrap();
        let relay = Relay::start(any, tnomd.listen()).unwrap();
        let plan = Plan::new(2, 3);
        let cut = plan.cut.len();
        let vouchers = Vouchers {
            open: tnomd.vouchers((2 - cut) as u32, relay.addr()).unwrap(),
            cut: tnomd.vouchers(cut as u32, relay.addr()).unwrap(),
        };
        let run = dir.path().join("run");
        let manifest = make(&plan, &run, &vouchers).unwrap();
        let person = &manifest.people[0];
        let vault =
            Vault::open(&person.profile, person.password.as_bytes())
                .unwrap();
        let mut client = Client::open(vault, connector()).unwrap();
        client.sync().unwrap();
        std::thread::sleep(Duration::from_secs(12));
        let second = client.sync();
        let third = client.sync();
        eprintln!("second sync: {second:?}");
        eprintln!("third sync: {third:?}");
        // the tool must reach a working sync after a lost connection
        let mut waits = Waits::default();
        patient(&mut waits, Duration::from_secs(10), || client.sync())
            .unwrap();
        tnomd.stop();
    }
}
