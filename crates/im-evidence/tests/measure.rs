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

const SIZES: [usize; 5] = [2, 10, 50, 200, 1000];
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

/// The sizes of the records that the service took after `from` appends.
fn sizes_since(fixture: &Fixture, from: usize) -> Vec<usize> {
    let appends = fixture.shared.appends.lock().unwrap();
    appends[from..]
        .iter()
        .filter_map(|operation| match operation {
            Operation::Append { record, .. } => Some(record.data().len()),
            _ => None,
        })
        .collect()
}

fn appends_now(fixture: &Fixture) -> usize {
    fixture.shared.appends.lock().unwrap().len()
}

/// The numbers of the add of one member.
struct Add {
    members: usize,
    /// The largest record of the add: the welcome, with its wrapper.
    welcome: usize,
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
    let started = Instant::now();
    let mut rows: Vec<Add> = Vec::new();
    let mut members = 1;
    let mut stopped = None;
    let mut last: Option<Add> = None;
    'sizes: for target in SIZES {
        while members < target {
            let step = (|| -> Result<Add> {
                let mut joiner: Client =
                    fixture.client(&format!("m{members}"))?;
                let code = owner.create_invite(group.clone(), once())?;
                let mark = appends_now(&fixture);
                joiner.join(&code)?;
                // The owner makes the add commit and the welcome in one
                // sync.
                let begin = Instant::now();
                owner.sync()?;
                let commit = begin.elapsed();
                joiner.sync()?;
                owner.sync()?;
                let sizes = sizes_since(&fixture, mark);
                Ok(Add {
                    members: members + 1,
                    welcome: sizes.iter().copied().max().unwrap_or(0),
                    total: sizes.iter().sum(),
                    records: sizes.len(),
                    commit,
                })
            })();
            match step {
                Ok(add) => {
                    members += 1;
                    if members == target {
                        rows.push(add);
                    } else {
                        last = Some(add);
                    }
                }
                Err(error) => {
                    println!(
                        "add of member {} failed: {error:#}",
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
        "| members | welcome bytes | all bytes | records | add time |"
    );
    println!("| --- | --- | --- | --- | --- |");
    for row in &rows {
        println!(
            "| {} | {} | {} | {} | {:.0} ms |",
            row.members,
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
    println!("| chats | messages each | build | open | RSS before | RSS after open | snapshot | RSS after snapshot | shown |");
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
