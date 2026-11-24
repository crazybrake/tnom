//! Runs the real binary, because the macOS platform needs the main
//! thread. The test platform has no real fonts and cannot show the bug.
#![cfg(target_os = "macos")]

use std::process::Command;

#[test]
fn real_text_system_has_fonts() {
    let output = Command::new(env!("CARGO_BIN_EXE_tnom-gui"))
        .arg("--check-fonts")
        .output()
        .expect("the binary starts");
    let text = String::from_utf8_lossy(&output.stdout);
    let count: usize = text
        .trim()
        .strip_prefix("fonts: ")
        .and_then(|rest| rest.parse().ok())
        .unwrap_or(0);
    assert!(output.status.success(), "{output:?}");
    assert!(count > 0, "no fonts: {output:?}");
}
