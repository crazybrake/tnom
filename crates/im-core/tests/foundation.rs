mod common;

use anyhow::{bail, Result};
use common::load_identity;
use im_core::identity::verification_code;
use im_core::vault::{record_put, Vault};
use std::fs;
use tempfile::tempdir;

#[test]
fn encrypted_profile_reopens_and_rejects_wrong_password() {
    let root = tempdir().unwrap();
    let profile = root.path().join("profile");
    let created = Vault::create(&profile, b"synthetic test password")
        .expect("profile creation must succeed");
    drop(created);
    assert!(Vault::open(&profile, b"wrong test password").is_err());
    assert!(Vault::open(&profile, b"synthetic test password").is_ok());
}

#[test]
fn transaction_rolls_back_application_records() -> Result<()> {
    let root = tempdir()?;
    let mut vault =
        Vault::create(&root.path().join("p"), common::PASSWORD)?;
    vault.transaction(|conn| record_put(conn, "version", &1u32))?;
    let failed: Result<()> = vault.transaction(|conn| {
        record_put(conn, "version", &2u32)?;
        bail!("injected failure")
    });
    assert!(failed.is_err());
    assert_eq!(vault.get::<u32>("version")?, Some(1));
    Ok(())
}

#[test]
fn verification_matches_independent_vector_and_key_pair() -> Result<()> {
    let expected = concat!(
        "4338 d3f3 3dd7 bd7c 1773 10a8 f2c0 22e0 ",
        "3bc8 3a8d 1163 65ba 8d7a 7b1c ecc3 bd82"
    );
    assert_eq!(verification_code(&[1; 32], &[2; 32])?, expected);
    assert_eq!(verification_code(&[2; 32], &[1; 32])?, expected);
    assert_ne!(verification_code(&[1; 32], &[3; 32])?, expected);
    assert!(verification_code(&[1; 32], &[1; 32]).is_err());
    Ok(())
}

#[test]
fn identity_survives_encrypted_profile_restart() -> Result<()> {
    let root = tempdir()?;
    let path = root.path().join("p");
    let mut vault = Vault::create(&path, common::PASSWORD)?;
    let before = vault
        .transaction(|conn| Ok(load_identity(conn)?.to_public_vec()))?;
    drop(vault);
    let mut vault = Vault::open(&path, common::PASSWORD)?;
    let after = vault
        .transaction(|conn| Ok(load_identity(conn)?.to_public_vec()))?;
    assert!(before == after, "identity must survive restart");
    Ok(())
}

#[test]
fn actual_mls_groups_reload_and_decrypt_after_reopen() -> Result<()> {
    let root = tempdir()?;
    let (alice, bob) = common::pair(root.path())?;
    drop((alice, bob));
    let mut alice = Vault::open(&root.path().join("a"), common::PASSWORD)?;
    let mut bob = Vault::open(&root.path().join("b"), common::PASSWORD)?;
    let ciphertext = alice.transaction(|conn| {
        common::send(conn, b"synthetic MLS persistence marker")
    })?;
    let received =
        bob.transaction(|conn| common::receive(conn, &ciphertext))?;
    assert!(received == b"synthetic MLS persistence marker");
    Ok(())
}

#[test]
fn real_mls_rollback_reloads_a_working_ratchet() -> Result<()> {
    let root = tempdir()?;
    let (mut alice, mut bob) = common::pair(root.path())?;
    let before = alice.transaction(common::mls_snapshot)?;
    let aborted: Result<()> = alice.transaction(|conn| {
        common::send(conn, b"aborted synthetic message")?;
        assert!(common::mls_snapshot(conn)? != before);
        bail!("injected failure after MLS and application writes")
    });
    assert!(aborted.is_err());
    assert!(alice.transaction(common::mls_snapshot)? == before);
    assert!(alice.get::<String>("history")?.is_none());
    let ciphertext = alice.transaction(|conn| {
        common::send(conn, b"committed synthetic message")
    })?;
    let received =
        bob.transaction(|conn| common::receive(conn, &ciphertext))?;
    assert!(received == b"committed synthetic message");
    Ok(())
}

#[test]
fn live_profile_and_journal_hide_plaintext_markers() -> Result<()> {
    let root = tempdir()?;
    let mut vault =
        Vault::create(&root.path().join("p"), common::PASSWORD)?;
    let marker = "unique synthetic plaintext marker 1928";
    let path = vault.path().to_path_buf();
    vault.transaction(|conn| {
        let temp: i64 =
            conn.pragma_query_value(None, "temp_store", |r| r.get(0))?;
        assert_eq!(temp, 2);
        let cipher: String =
            conn.pragma_query_value(None, "cipher_version", |r| r.get(0))?;
        assert!(!cipher.is_empty());
        conn.pragma_update(None, "cache_size", 2)?;
        record_put(conn, "history", &marker.repeat(8192))?;
        assert!(fs::metadata(path.join("vault.db-wal"))?.len() > 4096);
        scan_profile(&path, marker)?;
        Ok(())
    })?;
    scan_profile(&path, marker)?;
    drop(vault);
    scan_profile(&path, marker)?;
    let plain = rusqlite::Connection::open(path.join("vault.db"))?;
    let query =
        plain.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, u32>(0)
        });
    assert!(query.is_err(), "database must require its encryption key");
    Ok(())
}

fn scan_profile(path: &std::path::Path, marker: &str) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            let bytes = fs::read(entry.path())?;
            assert!(!bytes
                .windows(marker.len())
                .any(|v| { v == marker.as_bytes() }));
        }
    }
    Ok(())
}

#[test]
fn malformed_wrapper_is_rejected_before_key_derivation() -> Result<()> {
    let root = tempdir()?;
    let path = root.path().join("p");
    drop(Vault::create(&path, common::PASSWORD)?);
    fs::write(path.join("key.bin"), b"bad")?;
    let error = Vault::open(&path, &[0; 2048]).err().unwrap();
    assert_eq!(error.to_string(), "invalid key wrapper");
    Ok(())
}

fn crash_scenario(phase: u8) -> Result<()> {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::process::ExitStatusExt,
        process::{Command, Stdio},
        sync::mpsc,
        thread,
        time::Duration,
    };
    let root = tempdir()?;
    let (mut alice, bob) = common::pair(root.path())?;
    let before = alice.transaction(common::mls_snapshot)?;
    drop((alice, bob));
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "crash_child", "--ignored", "--nocapture"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let config = (root.path().join("a"), phase);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&config)?)?;
    let output = child.stdout.take().unwrap();
    let (ready, receive) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if line == "CRASH_READY" {
                let _ = ready.send(());
                return;
            }
        }
    });
    if receive.recv_timeout(Duration::from_secs(40)).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        bail!("child did not reach the crash checkpoint");
    }
    child.kill()?;
    let status = child.wait()?;
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    scan_profile(&root.path().join("a"), "crash synthetic payload")?;
    scan_profile(&root.path().join("a"), "synthetic crash padding")?;
    let mut alice = Vault::open(&root.path().join("a"), common::PASSWORD)?;
    let mut bob = Vault::open(&root.path().join("b"), common::PASSWORD)?;
    let recovered = alice.transaction(common::mls_snapshot)?;
    let after_commit = phase == 2;
    assert!((recovered != before) == after_commit);
    let history = alice.get::<String>("history")?;
    assert_eq!(history.is_some(), after_commit);
    if after_commit {
        let persisted = alice.get::<Vec<u8>>("outbox")?.unwrap();
        let text =
            bob.transaction(|conn| common::receive(conn, &persisted))?;
        assert!(text == b"crash synthetic payload");
    } else {
        assert!(alice.get::<Vec<u8>>("outbox")?.is_none());
    }
    let next = alice.transaction(|conn| {
        common::send(conn, b"post-crash synthetic payload")
    })?;
    let text = bob.transaction(|conn| common::receive(conn, &next))?;
    assert!(text == b"post-crash synthetic payload");
    Ok(())
}

#[test]
fn crash_before_commit_restores_old_mls_and_application_state(
) -> Result<()> {
    crash_scenario(1)
}

#[test]
fn crash_after_commit_recovers_mls_and_app() -> Result<()> {
    crash_scenario(2)
}

#[test]
fn crash_after_mls_only_restores_old_state() -> Result<()> {
    crash_scenario(0)
}

#[test]
#[ignore]
fn crash_child() -> Result<()> {
    use std::io::{Read, Write};
    let mut config = Vec::new();
    std::io::stdin().read_to_end(&mut config)?;
    let (path, phase): (std::path::PathBuf, u8) =
        serde_json::from_slice(&config)?;
    let mut vault = Vault::open(&path, common::PASSWORD)?;
    let checkpoint = || -> ! {
        println!("CRASH_READY");
        std::io::stdout().flush().unwrap();
        loop {
            std::thread::park();
        }
    };
    vault.transaction(|conn| {
        conn.pragma_update(None, "cache_size", 2)?;
        let cipher =
            common::encrypt_only(conn, b"crash synthetic payload")?;
        if phase == 0 {
            checkpoint();
        }
        record_put(conn, "outbox", &cipher)?;
        record_put(conn, "history", &"crash synthetic payload")?;
        record_put(
            conn,
            "padding",
            &"synthetic crash padding".repeat(8192),
        )?;
        if phase == 1 {
            checkpoint();
        }
        Ok(())
    })?;
    checkpoint()
}

#[test]
fn private_profile_outputs_reject_symbolic_links() -> Result<()> {
    use std::os::unix::fs::symlink;
    let root = tempdir()?;
    let path = root.path().join("p");
    drop(Vault::create(&path, common::PASSWORD)?);
    let alias = root.path().join("alias");
    symlink(&path, &alias)?;
    assert!(Vault::open(&alias, common::PASSWORD).is_err());
    fs::rename(path.join("key.bin"), path.join("key.saved"))?;
    symlink(path.join("key.saved"), path.join("key.bin"))?;
    assert!(Vault::open(&path, common::PASSWORD).is_err());
    Ok(())
}
