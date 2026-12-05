//! Load and crash tests with real `tnom` code and a real `tnomd`.
//! Later tasks add the subcommands `setup`, `client`, `run1`, `run2`.

// the runs of later tasks use the modules; until then parts are unused
#![allow(dead_code)]

mod relay;
mod server;

use std::net::SocketAddr;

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
        Command::Relay { listen, to } => {
            let relay = relay::Relay::start(listen, to)?;
            println!("Relay: {} -> {to}", relay.addr());
            loop {
                std::thread::park();
            }
        }
    }
}
