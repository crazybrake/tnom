mod setup;
mod ui;
mod worker;

use anyhow::{anyhow, Result};
use im_core::vault::harden_process;
use std::path::PathBuf;

fn profile() -> Result<Option<PathBuf>> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--help") if args.next().is_none() => {
            println!("Usage: im-tui --profile PATH");
            Ok(None)
        }
        Some("--profile") => {
            let path = args.next().ok_or_else(|| anyhow!("arguments"))?;
            if path.is_empty() || args.next().is_some() {
                return Err(anyhow!("arguments"));
            }
            Ok(Some(path.into()))
        }
        _ => Err(anyhow!("arguments")),
    }
}

fn run() -> Result<()> {
    let Some(profile) = profile()? else {
        return Ok(());
    };
    harden_process()?;
    ui::run(profile)
}

fn main() {
    if run().is_err() {
        eprintln!("Client failed; check profile and terminal settings");
        std::process::exit(1);
    }
}
