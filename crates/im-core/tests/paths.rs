use im_core::paths::{
    client_profile, ensure_parent, server_profile, Env, ProfileError,
};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

fn env(xdg: Option<&str>, home: Option<&str>, state: Option<&str>) -> Env {
    Env {
        xdg_data_home: xdg.map(OsString::from),
        home: home.map(OsString::from),
        state_directory: state.map(OsString::from),
    }
}

fn client(arg: Option<&str>, env: &Env) -> Result<PathBuf, ProfileError> {
    client_profile(arg.map(OsStr::new), env)
}

fn server(arg: Option<&str>, env: &Env) -> Result<PathBuf, ProfileError> {
    server_profile(arg.map(OsStr::new), env)
}

#[test]
fn client_default_uses_absolute_xdg_data_home() {
    let found = client(None, &env(Some("/x"), Some("/h"), None));
    assert_eq!(found, Ok("/x/tnom/default".into()));
}

#[test]
fn client_default_ignores_relative_xdg_data_home() {
    let found = client(None, &env(Some("rel"), Some("/h"), None));
    assert_eq!(found, Ok("/h/.local/share/tnom/default".into()));
}

#[test]
fn client_default_uses_home_without_xdg() {
    let found = client(None, &env(None, Some("/h"), None));
    assert_eq!(found, Ok("/h/.local/share/tnom/default".into()));
}

#[test]
fn a_value_without_slash_is_a_profile_name() {
    let found = client(Some("work"), &env(None, Some("/h"), None));
    assert_eq!(found, Ok("/h/.local/share/tnom/work".into()));
}

#[test]
fn a_value_with_slash_is_a_path() {
    let found = client(Some("./a/b"), &env(None, None, None));
    assert_eq!(found, Ok("./a/b".into()));
}

#[test]
fn an_empty_value_is_the_same_as_no_value() {
    let found = client(Some(""), &env(None, Some("/h"), None));
    assert_eq!(found, Ok("/h/.local/share/tnom/default".into()));
}

#[test]
fn a_dot_name_cannot_leave_the_data_directory() {
    let environment = env(None, Some("/h"), None);
    for name in ["..", "."] {
        let found = client(Some(name), &environment);
        assert_eq!(found, Err(ProfileError::BadName));
    }
}

#[test]
fn client_without_home_or_path_is_an_error() {
    assert_eq!(
        client(None, &env(None, None, None)),
        Err(ProfileError::MissingHome)
    );
}

#[test]
fn server_default_uses_state_directory() {
    let found = server(None, &env(None, Some("/h"), Some("/s")));
    assert_eq!(found, Ok("/s/profile".into()));
}

#[test]
fn server_default_uses_its_own_data_directory() {
    let found = server(None, &env(None, Some("/h"), None));
    assert_eq!(found, Ok("/h/.local/share/tnomd/default".into()));
}

#[test]
fn ensure_parent_creates_private_directories() {
    let root = tempfile::tempdir().unwrap();
    let keep = root.path().join("keep");
    fs::create_dir(&keep).unwrap();
    fs::set_permissions(&keep, fs::Permissions::from_mode(0o755)).unwrap();
    let target = keep.join("a/b/profile");
    ensure_parent(&target).unwrap();
    let mode = |path: &std::path::Path| {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    };
    assert_eq!(mode(&keep.join("a")), 0o700);
    assert_eq!(mode(&keep.join("a/b")), 0o700);
    assert_eq!(mode(&keep), 0o755);
    assert!(!target.exists());
}

#[test]
fn id_hash_uses_the_key_and_is_stable_in_a_process() {
    use im_core::logging::{hash_with, id_hash};
    assert_ne!(hash_with(b"one", b"name"), hash_with(b"two", b"name"));
    assert_eq!(id_hash(b"name"), id_hash(b"name"));
    assert_ne!(id_hash(b"name"), id_hash(b"other"));
    assert!(!id_hash(b"name").contains("name"));
}
