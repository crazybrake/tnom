mod common;

use anyhow::Result;
use common::{advance_server_clock, Fixture, PASSWORD};
use im_core::client::{Client, DeviceProblem, DeviceView};
use im_core::group::link_code::{LinkCode, LINK_LIFETIME};
use im_core::mailbox::ServiceError;
use im_wire::{Blob, Code, Operation};
use std::time::{SystemTime, UNIX_EPOCH};

fn sync_all(clients: &mut [&mut Client]) -> Result<()> {
    for _ in 0..3 {
        for client in clients.iter_mut() {
            client.sync()?;
        }
    }
    Ok(())
}

fn problem(error: &anyhow::Error) -> Option<DeviceProblem> {
    error.downcast_ref::<DeviceProblem>().copied()
}

/// The SAS that D1 shows for the waiting request, with its name.
fn request_of(client: &Client) -> Option<(String, String)> {
    client.snapshot().unwrap().link.and_then(|link| link.request)
}

/// Links `new` to `first` and gives the SAS of `new`.
fn link(
    first: &mut Client,
    new: &mut Client,
    others: &mut [&mut Client],
    name: &str,
) -> Result<String> {
    let code = first.link_device(PASSWORD)?;
    let sas = new.join_device(&code, name)?;
    first.sync()?;
    assert_eq!(request_of(first), Some((name.to_owned(), sas.clone())));
    first.confirm_link(true)?;
    let mut all: Vec<&mut Client> = vec![first, new];
    all.extend(others.iter_mut().map(|client| &mut **client));
    sync_all(&mut all)?;
    Ok(sas)
}

fn names(devices: &[DeviceView]) -> Vec<(String, bool, bool)> {
    devices
        .iter()
        .map(|device| (device.name.clone(), device.this, device.primary))
        .collect()
}

#[test]
fn a_device_links_with_the_same_sas_on_both() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    // A second call while the code is open gives the same code.
    assert_eq!(first.link_device(PASSWORD)?, code);
    let link = first.snapshot()?.link.unwrap();
    assert_eq!(link.code.as_deref().map(String::as_str), Some(&*code));
    assert!(link.request.is_none());
    let sas = second.join_device(&code, "Phone")?;
    assert_eq!(second.snapshot()?.link_sas.as_deref(), Some(&*sas));
    first.sync()?;
    let link = first.snapshot()?.link.unwrap();
    assert_eq!(link.request, Some(("Phone".to_owned(), sas.clone())));
    // The box is closed, so the code is not shown again.
    assert!(link.code.is_none());
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert!(first.snapshot()?.link.is_none());
    assert!(second.snapshot()?.link_sas.is_none());
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_wrong_password_makes_no_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let error =
        first.link_device(b"not the profile password").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::WrongPassword));
    let snapshot = first.snapshot()?;
    assert!(snapshot.link.is_none());
    assert!(snapshot.devices.is_empty());
    Ok(())
}

#[test]
fn a_second_post_to_a_link_box_is_refused() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let mut third = fixture.client("d3")?;
    let code = first.link_device(PASSWORD)?;
    second.join_device(&code, "Phone")?;
    first.sync()?;
    let error = third.join_device(&code, "Laptop").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Used));
    assert!(third.snapshot()?.link_sas.is_none());
    Ok(())
}

#[test]
fn an_expired_link_closes_its_box() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let read = LinkCode::decode(&code, now)?;
    advance_server_clock(LINK_LIFETIME + 1);
    Client::advance_clock(LINK_LIFETIME + 1);
    first.sync()?;
    assert!(first.snapshot()?.link.is_none());
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Expired));
    // A changed client that skips the expiry finds the box closed.
    let posted = fixture.mailbox().request(Operation::PostJoin {
        join_box: read.join_box.clone(),
        write: read.write.clone(),
        request: Blob::new(vec![1; 64])?,
    });
    let error = posted.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<ServiceError>(),
        Some(ServiceError(Code::Closed))
    ));
    // A new code is a new box.
    assert_ne!(first.link_device(PASSWORD)?, code);
    Ok(())
}

#[test]
fn a_rejected_request_adds_no_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    let code = first.link_device(PASSWORD)?;
    second.join_device(&code, "Phone")?;
    first.sync()?;
    assert!(request_of(&first).is_some());
    first.confirm_link(false)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert!(first.snapshot()?.link.is_none());
    assert_eq!(first.snapshot()?.devices.len(), 1);
    assert!(second.snapshot()?.devices.is_empty());
    assert!(first.confirm_link(true).is_err());
    // The waiting device can try again with a new code.
    let code = first.link_device(PASSWORD)?;
    let sas = second.join_device(&code, "Phone")?;
    assert_eq!(second.snapshot()?.link_sas.as_deref(), Some(&*sas));
    first.sync()?;
    assert_eq!(request_of(&first), Some(("Phone".to_owned(), sas)));
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert_eq!(first.snapshot()?.devices.len(), 2);
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}

#[test]
fn a_profile_with_chats_cannot_join_as_a_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let (_alice, mut bob, _, _) = fixture.pair()?;
    let mut first = fixture.client("d1")?;
    let code = first.link_device(PASSWORD)?;
    let error = bob.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    // A waiting device cannot post to the same code again.
    let mut second = fixture.client("d2")?;
    second.join_device(&code, "Phone")?;
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Busy));
    // A linked device cannot join a second time.
    first.sync()?;
    first.confirm_link(true)?;
    sync_all(&mut [&mut first, &mut second])?;
    assert_eq!(second.snapshot()?.devices.len(), 2);
    let code = first.link_device(PASSWORD)?;
    let error = second.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    let error = first.join_device(&code, "Phone").unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::NotEmpty));
    Ok(())
}

#[test]
fn the_sixth_device_gets_no_code() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut linked: Vec<Client> = Vec::new();
    for number in 2..=5 {
        let mut new = fixture.client(&format!("d{number}"))?;
        let mut others: Vec<&mut Client> = linked.iter_mut().collect();
        link(
            &mut first,
            &mut new,
            &mut others,
            &format!("device {number}"),
        )?;
        linked.push(new);
    }
    assert_eq!(first.snapshot()?.devices.len(), 5);
    for client in &linked {
        assert_eq!(client.snapshot()?.devices.len(), 5);
    }
    let error = first.link_device(PASSWORD).unwrap_err();
    assert_eq!(problem(&error), Some(DeviceProblem::Limit));
    assert!(first.snapshot()?.link.is_none());
    Ok(())
}

#[test]
fn both_devices_list_two_devices() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut first = fixture.client("d1")?;
    let mut second = fixture.client("d2")?;
    link(&mut first, &mut second, &mut [], "Phone")?;
    assert_eq!(
        names(&first.snapshot()?.devices),
        vec![
            ("device 1".to_owned(), true, true),
            ("Phone".to_owned(), false, false),
        ]
    );
    assert_eq!(
        names(&second.snapshot()?.devices),
        vec![
            ("device 1".to_owned(), false, true),
            ("Phone".to_owned(), true, false),
        ]
    );
    // A reopened profile keeps the list.
    drop(second);
    let second = fixture.reopen("d2")?;
    assert_eq!(second.snapshot()?.devices.len(), 2);
    Ok(())
}
