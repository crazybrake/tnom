//! The file of a restore brings the person back one time, so the client
//! asks for a new one.

use super::*;
use crate::common::devices::{link, settle};
use crate::common::server_now;

/// Whether the client asks for a new file. That is a reminder too.
fn asks(client: &Client) -> Result<bool> {
    let view = client.backup_view()?;
    assert!(view.remind || !view.renew);
    Ok(view.renew)
}

/// Alice is back with the words 7, and she changed the tokens.
fn returned(
    fixture: &Fixture,
    file: &[u8],
    bob: &mut Client,
) -> Result<Client> {
    let (mut back, _) = restored(fixture, "new", file, &words(7))?;
    back.sync()?;
    assert!(!asks(&back)?, "no chat is back");
    sync_all(&mut [bob, &mut back])?;
    assert!(!named_chat(&back, "Bob")?.restored);
    Ok(back)
}

#[test]
fn a_restore_asks_for_a_new_file() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, b, .. } = pair(&fixture)?;
    let old = file_of(&alice)?;
    drop(alice);
    let mut back = returned(&fixture, &old, &mut bob)?;
    assert!(asks(&back)? && back.backup_view()?.offer);
    // the first "later" is about the file, the second about the key
    back.backup_later()?;
    assert!(!asks(&back)? && back.backup_view()?.offer);
    back.backup_later()?;
    let view = back.backup_view()?;
    assert!(!view.offer && !view.remind);
    // the next session asks again, also after "later" on the key
    drop(back);
    let mut back = fixture.reopen("new")?;
    assert!(asks(&back)? && !back.backup_view()?.offer);
    // the old file is of no use
    let (mut again, _) = restored(&fixture, "again", &old, &words(7))?;
    again.sync()?;
    let state = named_chat(&again, "Bob")?.returning;
    assert_eq!(state, Some(ReturnState::NeedsInvitation));
    // a file with the old words has the new tokens
    let new = file_of(&back)?;
    back.archive_written(&words(7).keys().id, server_now(), None)?;
    assert!(!asks(&back)? && !back.backup_view()?.destroy_old);
    drop(back);
    let back = fixture.reopen("new")?;
    assert!(!asks(&back)?);
    let (mut third, _) = restored(&fixture, "third", &new, &words(7))?;
    sync_all(&mut [&mut third, &mut bob])?;
    let id = named_chat(&third, "Bob")?.id;
    both_talk((&mut bob, &b), (&mut third, &id))
}

/// A file of before the return has the old tokens, as the old file.
#[test]
fn only_a_file_of_after_the_return_ends_the_request() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, .. } = pair(&fixture)?;
    let old = file_of(&alice)?;
    drop(alice);
    let (mut back, _) = restored(&fixture, "new", &old, &words(7))?;
    let id = words(7).keys().id;
    back.archive_written(&id, server_now(), None)?;
    sync_all(&mut [&mut back, &mut bob])?;
    assert!(asks(&back)?);
    // a new key has no file yet
    back.set_recovery_key(&words(8))?;
    assert!(asks(&back)?);
    back.archive_written(&id, server_now(), None)?;
    let view = back.backup_view()?;
    assert!(view.renew && !view.destroy_old, "a file of the old key");
    back.archive_written(&words(8).keys().id, server_now(), None)?;
    let view = back.backup_view()?;
    assert!(!view.renew && view.destroy_old);
    Ok(())
}

#[test]
fn the_file_of_another_own_device_ends_the_request() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { alice, mut bob, .. } = pair(&fixture)?;
    let old = file_of(&alice)?;
    drop(alice);
    let mut back = returned(&fixture, &old, &mut bob)?;
    let mut phone = fixture.client("phone")?;
    back.set_link_pause(std::time::Duration::ZERO);
    link(&mut back, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut back, &mut phone, &mut bob])?;
    assert!(asks(&back)? && !asks(&phone)?);
    phone.archive_written(&words(7).keys().id, server_now(), None)?;
    settle(&mut [&mut phone, &mut back])?;
    assert!(!asks(&back)?);
    Ok(())
}
