//! Load and crash tests with real `tnom` code and a real `tnomd`.

mod check;
mod client;
mod conn;
mod relay;
mod report;
mod run1;
mod run2;
mod sample;
mod server;
mod setup;

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "tnom-load", about = "Load and crash tests for tnomd")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Make the profiles and chats of run 1 with a running server
    Setup {
        /// Directory for the profiles and the manifest
        #[arg(long, value_name = "DIR")]
        dir: PathBuf,
        /// Number of people
        #[arg(long, default_value_t = 100, value_name = "COUNT")]
        people: usize,
        /// Seed of the plan
        #[arg(long, default_value_t = 1, value_name = "NUMBER")]
        seed: u64,
        /// File with the vouchers of the people on the open relay A,
        /// one for each line, for each person that is not cut
        #[arg(long, value_name = "FILE")]
        vouchers: PathBuf,
        /// File with the vouchers of the people on the cut relay B
        /// (20 of 100); the plan says who they are
        #[arg(long, value_name = "FILE")]
        cut_vouchers: PathBuf,
    },
    /// Run one person of a run with no screen until SIGTERM. The
    /// password comes from the manifest in DIR, not from the command
    /// line. The lines go to DIR/p{PERSON}.jsonl.
    Client {
        /// Directory of the setup, with the manifest
        #[arg(long, value_name = "DIR")]
        dir: PathBuf,
        /// Index of the person in the manifest
        #[arg(long, value_name = "INDEX")]
        person: usize,
        /// Seed of the schedule
        #[arg(long, default_value_t = 1, value_name = "NUMBER")]
        seed: u64,
        /// Start of the run, UNIX ms; a restart gives the same value
        #[arg(long, value_name = "UNIX_MS")]
        start: u64,
        /// End of the sends, UNIX ms; after it the client only receives
        #[arg(long, value_name = "UNIX_MS")]
        until: u64,
    },
    /// Run 1: tnomd, the setup, the clients, the crashes on a
    /// timetable, and the check. Writes DIR/report.md; exit 0 on a
    /// pass, 1 on a fail
    Run1 {
        /// Number of people
        #[arg(long, default_value_t = 100, value_name = "COUNT")]
        people: usize,
        /// Minutes of sends; 2 quiet minutes come after them
        #[arg(long, default_value_t = 20, value_name = "MINUTES")]
        minutes: u64,
        /// Seed of the plan, the sends, and the crashes
        #[arg(long, default_value_t = 1, value_name = "NUMBER")]
        seed: u64,
        /// Directory of the run: empty or not there
        #[arg(long, value_name = "DIR")]
        dir: PathBuf,
    },
    /// Run 2: tnomd and a protocol driver. Each connection holds a
    /// `watch`; a pool of other connections appends at the rate of
    /// each step until the append p99 is over 1 s or over 1 % of the
    /// appends are refused; then one step with long requests. Writes
    /// DIR/report.md; exit 0 when the run is valid, 1 when not
    Run2 {
        /// Connections with a `watch`: one for each simulated person
        #[arg(long, default_value_t = 1000, value_name = "COUNT")]
        connections: usize,
        /// Appends a second of each step, in order
        #[arg(
            long,
            value_delimiter = ',',
            default_value = "50,100,200,500,1000,2000",
            value_name = "RATES"
        )]
        steps: Vec<u32>,
        /// Seconds of each step
        #[arg(long, default_value_t = 60, value_name = "SECONDS")]
        seconds: u64,
        /// Connections that append, apart from the `watch` ones
        #[arg(long, default_value_t = 256, value_name = "COUNT")]
        appenders: usize,
        /// Worker threads of the driver
        #[arg(long, default_value_t = 4, value_name = "COUNT")]
        threads: usize,
        /// Directory of the run: empty or not there
        #[arg(long, value_name = "DIR")]
        dir: PathBuf,
    },
    /// Run a raw TCP relay until the process stops
    Relay {
        /// Address to listen on, for example 127.0.0.1:7500
        #[arg(long, value_name = "HOST:PORT")]
        listen: SocketAddr,
        /// Address of the server, for example 127.0.0.1:7443
        #[arg(long, value_name = "HOST:PORT")]
        to: SocketAddr,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Setup { dir, people, seed, vouchers, cut_vouchers } => {
            let codes = setup::Vouchers {
                open: setup::read_codes(&vouchers)?,
                cut: setup::read_codes(&cut_vouchers)?,
            };
            let plan = setup::Plan::new(people, seed);
            let manifest = setup::make(&plan, &dir, &codes)?;
            println!(
                "Setup: {} people, {} chats",
                manifest.people.len(),
                manifest.chats.len()
            );
            Ok(())
        }
        Command::Client { dir, person, seed, start, until } => {
            let args = client::Args { dir, person, seed, start, until };
            let code = client::run(&args)?;
            std::process::exit(code);
        }
        Command::Run1 { people, minutes, seed, dir } => {
            let args = run1::Args { people, minutes, seed, dir };
            let passed = run1::run(&args)?;
            std::process::exit(if passed { 0 } else { 1 });
        }
        Command::Run2 {
            connections,
            steps,
            seconds,
            appenders,
            threads,
            dir,
        } => {
            let args = run2::Args {
                connections,
                steps,
                seconds,
                dir,
                appenders,
                threads,
            };
            let found = run2::run(&args)?;
            std::process::exit(if found.valid() { 0 } else { 1 });
        }
        Command::Relay { listen, to } => {
            let relay = relay::Relay::start(listen, to)?;
            println!("Relay: {} -> {to}", relay.addr());
            loop {
                std::thread::park();
            }
        }
    }
}
