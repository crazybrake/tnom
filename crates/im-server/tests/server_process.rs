use std::process::{Command, Stdio};

#[test]
fn help_explains_required_operator_options() {
    let output = Command::new(env!("CARGO_BIN_EXE_im-server"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("--profile"));
    assert!(text.contains("--listen"));
    assert!(text.contains("--setup"));
}

#[test]
fn first_creation_requires_explicit_setup_without_secret_prompt() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("private-profile-marker");
    let output = Command::new(env!("CARGO_BIN_EXE_im-server"))
        .arg("--profile")
        .arg(&profile)
        .args(["--listen", "127.0.0.1:0"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!profile.exists());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("setup is required"));
    assert!(!stderr.contains("private-profile-marker"));
    assert!(!stderr.contains("Password"));
}

#[test]
fn invalid_arguments_never_echo_supplied_secret_text() {
    let output = Command::new(env!("CARGO_BIN_EXE_im-server"))
        .arg("private-argument-marker")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("private-argument-marker"));
}
