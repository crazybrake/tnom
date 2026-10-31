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
    #[cfg(debug_assertions)]
    if let Some(value) = std::env::var_os("IM_TEST_PANIC") {
        im_tui::app::install_panic_hook();
        let _guard = im_tui::terminal::TerminalGuard::start()?;
        panic!("{}", value.to_string_lossy());
    }
    im_tui::app::run(
        profile,
        im_tui::app::RunOptions {
            debug: false,
            color: true,
            password: None,
        },
    )
}

fn main() {
    if run().is_err() {
        eprintln!("Client failed; check profile and terminal settings");
        std::process::exit(1);
    }
}
