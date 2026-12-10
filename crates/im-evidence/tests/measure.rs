//! Measurements for the load report: the size of a welcome and the start
//! of a large profile. Each test is ignored and prints its numbers; run
//! them one at a time in release:
//! `caffeinate -is cargo test -q --release -p im-evidence --test measure
//! NAME -- --ignored --nocapture`.

mod common;

use anyhow::Result;
use common::{advance_server_clock, Fixture};
use im_core::client::{Client, InviteOptions};
use im_core::group::InviteKind;
use im_wire::Operation;
use std::time::{Duration, Instant};

const SIZES: [usize; 7] = [2, 10, 20, 40, 50, 200, 1000];
/// A size that takes longer than this to build ends the table.
const BUILD_LIMIT: Duration = Duration::from_secs(20 * 60);

fn once() -> InviteOptions {
    InviteOptions {
        kind: InviteKind::Once,
        uses: 1,
        days: 1,
        approval: false,
    }
}

/// The kind and the size of each write that the service took after
/// `from` writes. A record of a log and an answer of a join box hold
/// the bytes of an add.
fn sizes_since(
    fixture: &Fixture,
    from: usize,
) -> Vec<(&'static str, usize)> {
    let appends = fixture.shared.appends.lock().unwrap();
    appends[from..]
        .iter()
        .map(|operation| match operation {
            Operation::Append { record, .. } => {
                (operation.kind(), record.data().len())
            }
            Operation::Answer { answer, .. } => {
                (operation.kind(), answer.data().len())
            }
            other => (other.kind(), 0),
        })
        .collect()
}

/// The size in bytes of the answer of each `answer` request after `from`
/// requests. The welcome of a join by code goes in an answer of a join
/// box, which the fixture keeps only as JSON in `seen`.
fn answers_since(fixture: &Fixture, from: usize) -> Vec<usize> {
    let seen = fixture.shared.seen.lock().unwrap();
    seen[from..]
        .iter()
        .filter(|request| request.contains("\"op\":\"answer\""))
        .filter_map(|request| {
            let value: serde_json::Value =
                serde_json::from_str(request).ok()?;
            let answer = value.get("answer")?;
            // A blob is a base64url string or a list of numbers.
            match answer {
                serde_json::Value::String(text) => {
                    Some(text.len() * 3 / 4)
                }
                serde_json::Value::Array(items) => Some(items.len()),
                _ => None,
            }
        })
        .collect()
}

fn seen_now(fixture: &Fixture) -> usize {
    fixture.shared.seen.lock().unwrap().len()
}

/// The largest write of one kind in a list.
fn parts_of(parts: &[(&'static str, usize)], kind: &str) -> usize {
    parts
        .iter()
        .filter(|part| part.0 == kind)
        .map(|part| part.1)
        .max()
        .unwrap_or(0)
}

fn appends_now(fixture: &Fixture) -> usize {
    fixture.shared.appends.lock().unwrap().len()
}

/// The numbers of the add of one member.
struct Add {
    /// The kind and the size of each write of the add, in order.
    parts: Vec<(&'static str, usize)>,
    members: usize,
    /// The welcome with its wrapper: the answer to the join box.
    welcome: usize,
    /// The largest record of the add: the add commit.
    commit_bytes: usize,
    /// All records that the add wrote: welcome, commit, access records.
    total: usize,
    records: usize,
    /// The time of the sync of the owner that made the commit.
    commit: Duration,
}

#[test]
#[ignore = "slow: measurement for the load report"]
fn welcome_sizes() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut owner = fixture.client("owner")?;
    let group = owner.create_group("Team")?;
    let max: usize = std::env::var("MEASURE_MAX")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    // The devices of each joiner: its first one and the linked ones.
    let devices: usize = std::env::var("MEASURE_DEVICES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .clamp(1, 5);
    println!("devices of each member: {devices}");
    // The tree of each welcome goes apart, as in a large group.
    if std::env::var("MEASURE_TREE_APART").is_ok() {
        Client::test_tree_inline(Some(0));
        println!("the tree goes apart from each welcome");
    }
    // The linked devices stay open, so that their leaves stay real.
    let mut linked: Vec<Client> = Vec::new();
    // The members stay open too: each names its features again.
    let mut people: Vec<Client> = Vec::new();
    let started = Instant::now();
    let mut rows: Vec<Add> = Vec::new();
    let mut members = 1;
    let mut stopped = None;
    let mut last: Option<Add> = None;
    'sizes: for target in SIZES.into_iter().filter(|size| *size <= max) {
        while members < target {
            let step = (|| -> Result<Add> {
                let mut joiner: Client =
                    fixture.client(&format!("m{members}"))?;
                // No pause before the adds of the own devices.
                joiner.set_link_pause(Duration::ZERO);
                let mut own: Vec<Client> = Vec::new();
                for number in 1..devices {
                    let mut device =
                        fixture.client(&format!("m{members}d{number}"))?;
                    let mut others: Vec<&mut Client> =
                        own.iter_mut().collect();
                    common::devices::link(
                        &mut joiner,
                        &mut device,
                        &mut others,
                        &format!("Device {number}"),
                    )?;
                    own.push(device);
                }
                let code = owner.create_invite(group.clone(), once())?;
                let mark = appends_now(&fixture);
                let seen_mark = seen_now(&fixture);
                let joined = joiner.join(&code)?;
                // The owner makes the add commit and the welcome in one
                // sync.
                let begin = Instant::now();
                owner.sync()?;
                let commit = begin.elapsed();
                joiner.sync()?;
                owner.sync()?;
                if (343..=346).contains(&(members + 1)) {
                    let chat = joiner
                        .snapshot()?
                        .chats
                        .into_iter()
                        .find(|chat| chat.id == joined)
                        .expect("chat");
                    println!(
                        "joiner of member {}: setup {:?}, owner problem {:?}",
                        members + 1,
                        chat.setup,
                        owner
                            .snapshot()?
                            .chats
                            .iter()
                            .find(|chat| chat.id == group)
                            .map(|chat| chat.problem),
                    );
                }
                let mut parts = sizes_since(&fixture, mark);
                for size in answers_since(&fixture, seen_mark) {
                    parts.push(("answer", size));
                }
                let sizes: Vec<usize> =
                    parts.iter().map(|part| part.1).collect();
                let welcome = parts_of(&parts, "answer");
                let commit_bytes = parts_of(&parts, "append");
                // After the numbers of the add: the own devices of the
                // joiner come into the group by adds of the joiner. Such
                // an add waits for the features of each member, which a
                // member names on its next pass, so all stay open.
                if devices > 1 {
                    let close = 2 + own.len();
                    let mut all: Vec<&mut Client> = vec![&mut owner];
                    all.push(&mut joiner);
                    all.extend(own.iter_mut());
                    all.extend(people.iter_mut());
                    for _ in 0..10 {
                        for client in all.iter_mut() {
                            client.sync()?;
                        }
                        common::devices::settle(&mut all[..close])?;
                        if all[1].snapshot()?.transfers.is_empty() {
                            break;
                        }
                        advance_server_clock(61);
                    }
                    let left = all[1].snapshot()?.transfers;
                    anyhow::ensure!(
                        left.is_empty(),
                        "devices wait: {left:?}"
                    );
                }
                linked.extend(own);
                people.push(joiner);
                Ok(Add {
                    parts,
                    members: members + 1,
                    welcome,
                    commit_bytes,
                    total: sizes.iter().sum(),
                    records: sizes.len(),
                    commit,
                })
            })();
            match step {
                Ok(add) => {
                    members += 1;
                    if members == target
                        || members >= 485
                        || (343..=346).contains(&members)
                    {
                        println!("add {members}: {:?}", add.parts);
                    }
                    if members == target {
                        rows.push(add);
                    } else {
                        last = Some(add);
                    }
                }
                Err(error) => {
                    println!(
                        "add of member {} failed: {error:?}",
                        members + 1
                    );
                    if let Some(add) = last.take() {
                        rows.push(add);
                    }
                    stopped = Some(members);
                    break 'sizes;
                }
            }
            // The log of a group takes 300 appends a minute: wait it out
            // on the clock of the test server, not on the wall clock.
            advance_server_clock(61);
            if members % 100 == 0 {
                eprintln!("{members} members, {:?}", started.elapsed());
            }
            if started.elapsed() > BUILD_LIMIT {
                stopped = Some(members);
                break 'sizes;
            }
        }
    }
    println!(
        "| members | leaves | commit bytes | welcome bytes | all bytes | writes | add time |"
    );
    println!("| --- | --- | --- | --- | --- | --- | --- |");
    for row in &rows {
        // The welcome of member N holds the owner (one device), the
        // N - 2 members before it with each device, and its first leaf.
        println!(
            "| {} | {} | {} | {} | {} | {} | {:.0} ms |",
            row.members,
            (row.members - 2) * devices + 2,
            row.commit_bytes,
            row.welcome,
            row.total,
            row.records,
            row.commit.as_secs_f64() * 1000.0
        );
    }
    println!("build time: {:.0} s", started.elapsed().as_secs_f64());
    if let Some(at) = stopped {
        println!("stopped after {at} members");
    }
    Ok(())
}

/// The resident memory of this process, in KiB.
fn rss_kib() -> u64 {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
}

#[test]
#[ignore = "slow: measurement for the load report"]
fn start_of_a_large_profile() -> Result<()> {
    let chats: usize = std::env::var("MEASURE_CHATS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let messages: usize = std::env::var("MEASURE_MESSAGES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    let fixture = Fixture::new()?;
    let built = Instant::now();
    {
        let mut client = fixture.client("big")?;
        for number in 0..chats {
            let chat = client.create_group(&format!("Chat {number}"))?;
            client.push_history(&chat, messages, 0)?;
        }
    }
    let build = built.elapsed();
    let before = rss_kib();
    let begin = Instant::now();
    let client = fixture.reopen("big")?;
    let open = begin.elapsed();
    let after = rss_kib();
    let begin = Instant::now();
    let snapshot = client.snapshot()?;
    let first_view = begin.elapsed();
    let shown: usize =
        snapshot.chats.iter().map(|c| c.messages.len()).sum();
    let after_view = rss_kib();
    println!("| chats | messages each | build | open (Client::open, vault + state) | RSS after build | RSS after open | snapshot | RSS after snapshot | shown |");
    println!("| --- | --- | --- | --- | --- | --- | --- | --- | --- |");
    println!(
        "| {chats} | {messages} | {:.0} s | {:.0} ms | {} MiB | {} MiB | {:.0} ms | {} MiB | {shown} |",
        build.as_secs_f64(),
        open.as_secs_f64() * 1000.0,
        before / 1024,
        after / 1024,
        first_view.as_secs_f64() * 1000.0,
        after_view / 1024,
    );
    Ok(())
}
