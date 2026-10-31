//! Default profile locations for the client and the server.

use crate::brand;
use std::ffi::{OsStr, OsString};
use std::fs::DirBuilder;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

const DEFAULT_NAME: &str = "default";

#[derive(Clone, Debug, Default)]
pub struct Env {
    pub xdg_data_home: Option<OsString>,
    pub home: Option<OsString>,
    pub state_directory: Option<OsString>,
}

impl Env {
    pub fn current() -> Self {
        Self {
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
            home: std::env::var_os("HOME"),
            state_directory: std::env::var_os("STATE_DIRECTORY"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileError {
    MissingHome,
    BadName,
}

fn present(value: &Option<OsString>) -> Option<&OsStr> {
    value.as_deref().filter(|value| !value.is_empty())
}

fn data_directory(env: &Env, name: &str) -> Result<PathBuf, ProfileError> {
    let xdg = present(&env.xdg_data_home)
        .map(Path::new)
        .filter(|path| path.is_absolute());
    if let Some(xdg) = xdg {
        return Ok(xdg.join(name));
    }
    let home = present(&env.home).ok_or(ProfileError::MissingHome)?;
    Ok(Path::new(home).join(".local/share").join(name))
}

fn select(
    arg: Option<&OsStr>,
    directory: impl Fn() -> Result<PathBuf, ProfileError>,
) -> Option<Result<PathBuf, ProfileError>> {
    let value = arg.filter(|value| !value.is_empty())?;
    if value.as_bytes().contains(&b'/') {
        return Some(Ok(value.into()));
    }
    if value == "." || value == ".." {
        return Some(Err(ProfileError::BadName));
    }
    Some(directory().map(|directory| directory.join(value)))
}

pub fn client_profile(
    arg: Option<&OsStr>,
    env: &Env,
) -> Result<PathBuf, ProfileError> {
    let directory = || data_directory(env, brand::NAME);
    match select(arg, directory) {
        Some(found) => found,
        None => Ok(directory()?.join(DEFAULT_NAME)),
    }
}

pub fn server_profile(
    arg: Option<&OsStr>,
    env: &Env,
) -> Result<PathBuf, ProfileError> {
    let directory = || data_directory(env, brand::SERVER_NAME);
    if let Some(found) = select(arg, directory) {
        return found;
    }
    if let Some(state) = present(&env.state_directory) {
        return Ok(Path::new(state).join("profile"));
    }
    Ok(directory()?.join(DEFAULT_NAME))
}

// Creates only missing parents. Existing directory modes stay unchanged.
pub fn ensure_parent(path: &Path) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    DirBuilder::new().recursive(true).mode(0o700).create(parent)
}
