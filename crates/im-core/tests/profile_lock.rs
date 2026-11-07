use im_core::profile_lock::ProfileBusy;
use im_core::vault::{Vault, WrongPassword};
use std::os::unix::fs::PermissionsExt;
use tempfile::tempdir;

const PASSWORD: &[u8] = b"long password 1";

#[test]
fn a_second_open_of_a_profile_is_busy() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("p");
    let first = Vault::create(&path, PASSWORD).unwrap();
    let error = Vault::open(&path, PASSWORD).err().unwrap();
    assert!(error.is::<ProfileBusy>());
    drop(first);
    assert!(Vault::open(&path, PASSWORD).is_ok());
}

#[test]
fn a_busy_profile_is_found_before_the_password_check() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("p");
    let _first = Vault::create(&path, PASSWORD).unwrap();
    let error = Vault::open(&path, b"wrong password 2").err().unwrap();
    assert!(error.is::<ProfileBusy>());
}

#[test]
fn the_lock_file_is_private() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("p");
    let _vault = Vault::create(&path, PASSWORD).unwrap();
    let mode = std::fs::metadata(path.join("profile.lock"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o077, 0);
}

#[test]
fn a_wrong_password_is_a_wrong_password_error() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("p");
    drop(Vault::create(&path, PASSWORD).unwrap());
    let error = Vault::open(&path, b"wrong password 2").err().unwrap();
    assert!(error.is::<WrongPassword>());
    assert!(!error.is::<ProfileBusy>());
}
