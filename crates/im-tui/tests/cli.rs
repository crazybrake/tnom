use im_core::brand;
use std::process::Command;

fn im() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tnom"));
    command
        .env_remove("TERM")
        .env_remove("XDG_DATA_HOME")
        .env_remove(brand::PROFILE_ENV);
    command
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

#[test]
fn help_shows_the_resolved_default_profile() {
    let output = im().arg("--help").env("HOME", "/h").output().unwrap();
    assert!(output.status.success());
    let help = text(output.stdout);
    assert!(help.contains("/h/.local/share/tnom/default"), "{help}");
    assert!(help.contains("--profile"), "{help}");
    assert!(help.contains("personal"), "{help}");
}

#[test]
fn help_names_the_product_and_its_variables() {
    let output = im().arg("--help").env("HOME", "/h").output().unwrap();
    let help = text(output.stdout);
    assert!(help.contains("Trust No One Messenger"), "{help}");
    assert!(help.contains("TNOM_PROFILE"), "{help}");
    assert!(!help.contains("IM_PROFILE"), "{help}");
}

#[test]
fn version_shows_version_and_commit() {
    let output = im().arg("--version").output().unwrap();
    assert!(output.status.success());
    let shown = text(output.stdout);
    assert!(shown.contains(env!("CARGO_PKG_VERSION")), "{shown}");
    assert!(shown.contains('('), "{shown}");
}

#[test]
fn bin_name_is_equal_to_brand() {
    let manifest = include_str!("../Cargo.toml");
    let entry = format!("[[bin]]\nname = \"{}\"", brand::NAME);
    assert!(manifest.contains(&entry));
    let output = im().arg("--version").output().unwrap();
    assert!(text(output.stdout).starts_with(brand::NAME));
}

#[test]
fn unknown_option_exits_64_and_does_not_echo_the_value() {
    let output = im().arg("private-argument-marker").output().unwrap();
    assert_eq!(output.status.code(), Some(64));
    assert!(!text(output.stderr).contains("private-argument-marker"));
}

#[test]
fn passwords_cannot_be_supplied_as_arguments() {
    let output = im()
        .args(["--profile", "unused", "--password", "secret-marker"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(64));
    assert!(!text(output.stderr).contains("secret-marker"));
}

#[test]
fn missing_home_exits_78_and_names_the_value() {
    let output = im().env_remove("HOME").output().unwrap();
    assert_eq!(output.status.code(), Some(78));
    assert!(text(output.stderr).contains("HOME"));
}

#[test]
fn a_dot_profile_name_exits_64() {
    let output =
        im().args(["-p", ".."]).env("HOME", "/h").output().unwrap();
    assert_eq!(output.status.code(), Some(64));
}

#[test]
fn no_terminal_exits_69() {
    let root = tempfile::tempdir().unwrap();
    let output = im()
        .args(["-p", root.path().join("p").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
}

#[test]
fn log_file_has_mode_0600() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let log = root.path().join("client.log");
    let output = im()
        .args(["-p", root.path().join("p").to_str().unwrap()])
        .args(["-v", "--log-file", log.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(69));
    let mode = std::fs::metadata(&log).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn completions_and_man_print_the_brand_name() {
    let output = im().args(["--completions", "zsh"]).output().unwrap();
    assert!(output.status.success());
    assert!(text(output.stdout).contains(brand::NAME));
    let output = im().arg("--man").output().unwrap();
    assert!(output.status.success());
    let page = text(output.stdout);
    assert!(page.contains(".TH"), "{page}");
    assert!(page.contains(brand::NAME), "{page}");
}

#[test]
fn check_terminal_without_a_terminal_exits_69() {
    let output = im().arg("--check-terminal").output().unwrap();
    assert_eq!(output.status.code(), Some(69));
}

#[test]
fn snowflake_and_bridges_flags_conflict() {
    let output = im()
        .args(["--snowflake", "--bridges", "/nonexistent"])
        .env("HOME", "/h")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = text(output.stderr);
    assert!(error.contains("conflicting options"), "{error}");
}

#[test]
fn a_bridges_file_that_cannot_be_read_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let output = im()
        .args(["--bridges"])
        .arg(dir.path().join("missing"))
        .env("HOME", dir.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = text(output.stderr);
    assert!(
        error.contains("The bridges file could not be read"),
        "{error}"
    );
}

#[test]
fn a_backup_file_that_cannot_be_read_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let output = im()
        .arg("--restore")
        .arg(dir.path().join("missing"))
        .env("HOME", dir.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(64));
    let error = text(output.stderr);
    assert!(
        error.contains("The backup file could not be read"),
        "{error}"
    );
}
