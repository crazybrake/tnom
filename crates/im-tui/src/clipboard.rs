//! Copies an invitation code only after an explicit key press.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TOOL_LIMIT: Duration = Duration::from_secs(2);

/// Clipboard programs for this session, in order. A program on a remote
/// host would use the clipboard of that host, so SSH uses none of them.
pub fn tools(
    system: &str,
    ssh: bool,
    wayland: bool,
    x11: bool,
) -> Vec<Vec<&'static str>> {
    if ssh {
        return Vec::new();
    }
    if system == "macos" {
        return vec![vec!["/usr/bin/pbcopy"]];
    }
    let mut found = Vec::new();
    if wayland {
        found.push(vec!["wl-copy"]);
    }
    if x11 {
        found.push(vec!["xclip", "-selection", "clipboard"]);
        found.push(vec!["xsel", "--clipboard", "--input"]);
    }
    found
}

/// Gives the text to a program on standard input, never as an argument,
/// so that the text does not appear in a process list.
pub fn run_tool(command: &[&str], text: &str) -> bool {
    let Some((program, arguments)) = command.split_first() else {
        return false;
    };
    let child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let written = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
    let deadline = Instant::now() + TOOL_LIMIT;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return written && status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return false,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// True when a system clipboard program accepted the text.
pub fn copy_with_system_tool(text: &str) -> bool {
    let present = |name: &str| std::env::var_os(name).is_some();
    tools(
        std::env::consts::OS,
        present("SSH_TTY") || present("SSH_CONNECTION"),
        present("WAYLAND_DISPLAY"),
        present("DISPLAY"),
    )
    .iter()
    .any(|command| run_tool(command, text))
}
