mod common;

use anyhow::Result;
use common::{named, Fixture};
use im_core::client::{Client, Problem};
use im_core::vault::{record_put, Vault};
use im_wire::Fixed;

#[test]
fn a_new_profile_has_no_chats_and_no_server_log() -> Result<()> {
    let fixture = Fixture::new()?;
    let client = fixture.client("a")?;
    assert!(client.snapshot()?.chats.is_empty());
    assert!(fixture.shared.appends.lock().unwrap().is_empty());
    Ok(())
}

#[test]
fn setup_with_a_wrong_enrollment_token_fails_and_stores_nothing(
) -> Result<()> {
    let fixture = Fixture::new()?;
    let path = fixture.root.path().join("a");
    let vault = Vault::create(&path, common::PASSWORD)?;
    let result = Client::initialize(
        vault,
        im_core::client::single(fixture.mailbox()),
        fixture.connection(),
        Fixed([7; 32]),
    );
    assert!(result.is_err());
    let vault = Vault::open(&path, common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    Ok(())
}

#[test]
fn unknown_vault_content_does_not_open() -> Result<()> {
    let fixture = Fixture::new()?;
    let path = fixture.root.path().join("a");
    let mut vault = Vault::create(&path, common::PASSWORD)?;
    vault.transaction(|conn| record_put(conn, "client-state-v1", &1))?;
    drop(vault);
    let vault = Vault::open(&path, common::PASSWORD)?;
    assert!(Client::open(
        vault,
        im_core::client::single(fixture.mailbox())
    )
    .is_err());
    let vault = Vault::open(&path, common::PASSWORD)?;
    let setup = Client::initialize(
        vault,
        im_core::client::single(fixture.mailbox()),
        fixture.connection(),
        fixture.enrollment.clone(),
    );
    assert!(setup.is_err());
    let vault = Vault::open(&path, common::PASSWORD)?;
    assert!(Client::connection(&vault)?.is_none());
    assert!(vault.get::<i32>("client-state-v1")? == Some(1));
    Ok(())
}

#[test]
fn a_new_enrollment_secret_is_checked_and_saved() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let fresh = fixture.rotate_enrollment()?;
    let refused = alice.create_contact(&named("Chat")).unwrap_err();
    assert_eq!(
        Problem::from_error(&refused),
        Some(Problem::EnrollmentRejected)
    );
    assert_eq!(
        Problem::EnrollmentRejected.description(),
        "Enrollment rejected; enroll again with the current secret"
    );
    let wrong = alice.set_enrollment(Fixed([5; 32])).unwrap_err();
    assert_eq!(
        Problem::from_error(&wrong),
        Some(Problem::EnrollmentRejected)
    );
    alice.set_enrollment(fresh)?;
    assert!(alice.create_contact(&named("Chat"))?.starts_with("tnom:"));
    drop(alice);
    let mut alice = fixture.reopen("a")?;
    assert!(alice.create_group("Team").is_ok());
    Ok(())
}
