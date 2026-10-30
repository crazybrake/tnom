use std::process::Command;

#[test]
fn help_runs_without_opening_a_terminal() {
    let output = Command::new(env!("CARGO_BIN_EXE_im-tui"))
        .arg("--help")
        .env_remove("TERM")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("--profile PATH"));
}

#[test]
fn unknown_arguments_are_rejected_without_echoing_secrets() {
    let output = Command::new(env!("CARGO_BIN_EXE_im-tui"))
        .arg("private-argument-marker")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8(output.stderr)
        .unwrap()
        .contains("private-argument-marker"));
}

#[test]
fn passwords_cannot_be_supplied_as_arguments() {
    let output = Command::new(env!("CARGO_BIN_EXE_im-tui"))
        .args(["--profile", "unused", "--password", "secret-marker"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8(output.stderr)
        .unwrap()
        .contains("secret-marker"));
}
