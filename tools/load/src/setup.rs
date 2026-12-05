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
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use im_core::client::{
    Client, ConnectionInfo, Connector, InviteOptions, NewDirect, Setup,
};
use im_core::group::InviteKind;
use im_core::mailbox::Mailbox;
use im_core::vault::Vault;
use im_net::RemoteMailbox;
use serde::{Deserialize, Serialize};

const MANIFEST: &str = "manifest.json";
/// Rounds of sync before a chat counts as stuck.
const SETTLE_ROUNDS: usize = 12;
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
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffled(&mut self, n: usize) -> Vec<usize> {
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
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// The connector of `tnom`: a TLS connection with the pin of the code.
fn connector() -> Box<dyn Connector> {
    Box::new(|connection: &ConnectionInfo| {
        let mailbox = RemoteMailbox::connect(
            &connection.endpoint,
            connection.pin.clone(),
        )?;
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

fn chat_ids(client: &Client) -> Result<BTreeSet<String>> {
    Ok(client.snapshot()?.chats.into_iter().map(|chat| chat.id).collect())
}

/// Syncs the clients in rounds until each chat is ready and, for a
/// group, has all `size` members.
fn settle(
    clients: &mut [Client],
    chats: &[(usize, String)],
    size: Option<usize>,
) -> Result<()> {
    for _ in 0..SETTLE_ROUNDS {
        for (person, _) in chats {
            clients[*person].sync()?;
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
    }
    bail!("a chat did not settle after {SETTLE_ROUNDS} rounds")
}

/// Makes the profiles under `dir` (`p0`, `p1`, ...), redeems one voucher
/// for each person (in person order), makes the chats of the plan, and
/// writes the manifest. Each profile is closed at the end.
pub fn make(
    plan: &Plan,
    dir: &Path,
    vouchers: &[String],
) -> Result<Manifest> {
    ensure!(vouchers.len() >= plan.people, "too few vouchers");
    std::fs::create_dir_all(dir)?;
    let mut people = Vec::new();
    let mut clients = Vec::new();
    for (index, voucher) in vouchers.iter().enumerate().take(plan.people) {
        let profile = dir.join(format!("p{index}"));
        let password = format!("synthetic load test password {index}");
        let vault = Vault::create(&profile, password.as_bytes())?;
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
    for chat in &plan.chats {
        let ids = match chat.kind {
            Kind::Group => make_group(&mut clients, chat),
            Kind::Direct => make_direct(&mut clients, chat),
        }
        .with_context(|| format!("chat {} not made", chat.number))?;
        for (&person, id) in chat.members.iter().zip(ids) {
            people[person].chats.push(Own { chat: chat.number, id });
        }
    }
    let manifest =
        Manifest { seed: plan.seed, people, chats: plan.chats.clone() };
    manifest.save(dir)?;
    drop(clients);
    Ok(manifest)
}

/// The chat IDs of the members, in the order of `chat.members`.
fn make_group(
    clients: &mut [Client],
    chat: &ChatPlan,
) -> Result<Vec<String>> {
    let owner = chat.members[0];
    let title = format!("Group {}", chat.number);
    let group = clients[owner].create_group(&title)?;
    let mut ids = vec![group];
    for &member in &chat.members[1..] {
        let code = clients[owner].create_invite(ids[0].clone(), once())?;
        ids.push(clients[member].join(&code)?);
        // the owner adds one member at a time: a new invitation waits
        // for the commit of the last one
        for _ in 0..2 {
            clients[member].sync()?;
            clients[owner].sync()?;
        }
    }
    let all: Vec<(usize, String)> =
        chat.members.iter().copied().zip(ids.iter().cloned()).collect();
    settle(clients, &all, Some(chat.members.len()))?;
    Ok(ids)
}

fn make_direct(
    clients: &mut [Client],
    chat: &ChatPlan,
) -> Result<Vec<String>> {
    let (first, second) = (chat.members[0], chat.members[1]);
    let before = chat_ids(&clients[first])?;
    let name = NewDirect { name: format!("c{}", chat.number), note: None };
    let code = clients[first].create_contact(&name)?;
    let second_id = clients[second].join(&code)?;
    let first_id = chat_ids(&clients[first])?
        .difference(&before)
        .next()
        .cloned()
        .context("the chat of the maker is missing")?;
    settle(
        clients,
        &[(first, first_id.clone()), (second, second_id.clone())],
        None,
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
        let from_a =
            tnomd.vouchers((5 - cut) as u32, relay_a.addr()).unwrap();
        let from_b = tnomd.vouchers(cut as u32, relay_b.addr()).unwrap();
        let (mut a, mut b) = (from_a.into_iter(), from_b.into_iter());
        let vouchers: Vec<String> = (0..5)
            .map(|p| {
                if plan.is_cut(p) { b.next() } else { a.next() }.unwrap()
            })
            .collect();
        let manifest = make(&plan, dir.path(), &vouchers).unwrap();
        assert_eq!(manifest.people.len(), 5);
        let loaded = Manifest::load(dir.path()).unwrap();
        for person in &loaded.people {
            let vault =
                Vault::open(&person.profile, person.password.as_bytes())
                    .unwrap();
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
}
