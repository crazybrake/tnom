//! Load and crash tests with real `tnom` code and a real `tnomd`.
//! Later tasks add the subcommands `run1` and `run2`.

// the runs of later tasks use the modules; until then parts are unused
#![allow(dead_code)]

mod check;
mod client;
mod relay;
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
        Command::Relay { listen, to } => {
            let relay = relay::Relay::start(listen, to)?;
            println!("Relay: {} -> {to}", relay.addr());
            loop {
                std::thread::park();
            }
        }
    }
}
