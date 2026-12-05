//! Load and crash tests with real `tnom` code and a real `tnomd`.
//! Later tasks add the subcommands `setup`, `client`, `run1`, `run2`.

// the runs of later tasks use the modules; until then parts are unused
#![allow(dead_code)]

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
        /// File with one voucher code for each person, in person order
        #[arg(long, value_name = "FILE")]
        vouchers: PathBuf,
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
        Command::Setup { dir, people, seed, vouchers } => {
            let text = std::fs::read_to_string(vouchers)?;
            let codes: Vec<String> =
                text.lines().map(str::trim).map(str::to_owned).collect();
            let plan = setup::Plan::new(people, seed);
            let manifest = setup::make(&plan, &dir, &codes)?;
            println!(
                "Setup: {} people, {} chats",
                manifest.people.len(),
                manifest.chats.len()
            );
            Ok(())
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
