//! The devices that stay behind: old ones that a return put out, and a
//! second one that became the primary with no root keys.

use super::rivals::problem_of;
use super::*;
use crate::common::devices::{contact, group_of, link, settle};
use im_core::backup::FileError;
use im_core::client::{open_key_copy, DeviceProblem, Problem, Roots};
use im_core::group::GroupKind;
use std::time::Duration;

/// Alice with a second device, a direct chat with Bob, and a group with
/// Bob and Carol. All devices have the keys of the backup.
struct Two {
    alice: Client,
    phone: Client,
    bob: Client,
    carol: Client,
    /// The direct chat and the group of Bob, and the group of Carol.
    ids: [String; 3],
}

fn two(fixture: &Fixture) -> Result<Two> {
    let Pair { mut alice, mut bob, b, .. } = pair(fixture)?;
    alice.set_link_pause(Duration::ZERO);
    let mut carol = fixture.client("c")?;
    let ids = group_of(&mut [&mut alice, &mut bob, &mut carol])?;
    let [_, team, own] = ids.try_into().expect("three members");
    let mut phone = fixture.client("phone")?;
    let others = &mut [&mut bob, &mut carol];
    link(&mut alice, &mut phone, others, "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob, &mut carol])?;
    assert_eq!(bob.leaf_count(&b)?, 3);
    assert_eq!(bob.leaf_count(&team)?, 4);
    Ok(Two { alice, phone, bob, carol, ids: [b, team, own] })
}

const CHATS: [&str; 2] = ["Bob", "Team"];

/// The person came back on a new device, and the old ones did not read
/// it yet.
fn came_back(fixture: &Fixture, two: &mut Two) -> Result<Client> {
    let file = file_of(&two.phone)?;
    let (mut back, _) = restored(fixture, "new", &file, &words(7))?;
    settle(&mut [&mut back, &mut two.bob, &mut two.carol])?;
    assert_eq!(back.returning()?, 0);
    Ok(back)
}

/// Each chat of an old device says so, and takes no text.
fn is_replaced(old: &mut Client) -> Result<()> {
    assert!(old.replaced()?);
    for label in CHATS {
        let chat = named_chat(old, label)?;
        assert_eq!(chat.problem, Some(Problem::Replaced), "{label}");
        let refused = problem_of(old.send(chat.id, "too late"));
        assert_eq!(refused, Some(Problem::Replaced), "{label}");
        let texts = named_chat(old, label)?;
        assert!(!said(&texts).contains(&"too late"), "it is not queued");
    }
    Ok(())
}

/// The returned person talks with both others in each chat, as one
/// device.
fn all_talk(back: &mut Client, two: &mut Two) -> Result<()> {
    let [direct, team, own] = &two.ids;
    let id = named_chat(back, "Bob")?.id;
    both_talk((&mut two.bob, direct), (back, &id))?;
    let id = named_chat(back, "Team")?.id;
    both_talk((&mut two.bob, team), (back, &id))?;
    both_talk((&mut two.carol, own), (back, &id))?;
    assert_eq!(two.bob.leaf_count(direct)?, 2);
    assert_eq!(two.bob.leaf_count(team)?, 3);
    Ok(())
}

#[test]
fn an_old_device_shows_the_restore() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    assert!(!two.alice.replaced()? && !two.phone.replaced()?);
    let mut back = came_back(&fixture, &mut two)?;
    two.alice.sync()?;
    two.phone.sync()?;
    is_replaced(&mut two.alice)?;
    is_replaced(&mut two.phone)?;
    assert!(!back.replaced()? && !two.bob.replaced()?);
    all_talk(&mut back, &mut two)?;
    let Two { alice, phone, .. } = two;
    drop((alice, phone));
    for name in ["a", "phone"] {
        let mut old = fixture.reopen(name)?;
        is_replaced(&mut old)?;
        old.sync()?;
        is_replaced(&mut old)?;
    }
    Ok(())
}

#[test]
fn an_old_device_does_not_come_back_by_itself() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    let mut back = came_back(&fixture, &mut two)?;
    all_talk(&mut back, &mut two)?;
    settle(&mut [&mut back, &mut two.bob, &mut two.carol])?;
    let [direct, team, _] = &two.ids;
    let logs = [two.bob.log_write(direct)?.0, two.bob.log_write(team)?.0];
    let sent = || logs.each_ref().map(|log| fixture.appends_to(log));
    let (before, rotations) = (sent(), fixture.rotations());
    for _ in 0..10 {
        let Two { alice, phone, bob, carol, .. } = &mut two;
        for client in [phone, alice, &mut back, bob, carol] {
            client.sync()?;
            assert_eq!(client.self_outbox_lost()?, 0);
        }
    }
    assert_eq!((sent(), fixture.rotations()), (before, rotations));
    assert_eq!(two.alice.lost_taken()?, 0);
    is_replaced(&mut two.alice)?;
    is_replaced(&mut two.phone)?;
    all_talk(&mut back, &mut two)
}

#[test]
fn a_late_commit_of_an_old_device_harms_nobody() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    let team = named_chat(&two.phone, "Team")?.id;
    two.phone.set_own_name(team, Some("Old phone"))?;
    let team = named_chat(&two.alice, "Team")?.id;
    two.alice.set_title(team, "Old team")?;
    let mut back = came_back(&fixture, &mut two)?;
    let log = two.bob.log_write(&two.ids[1])?.0;
    let before = fixture.appends_to(&log);
    // the commits go out before the read of the return
    two.phone.sync()?;
    two.alice.sync()?;
    assert_eq!(fixture.appends_to(&log), before + 2);
    let all = &mut [&mut back, &mut two.bob, &mut two.carol];
    settle(all)?;
    is_replaced(&mut two.alice)?;
    is_replaced(&mut two.phone)?;
    all_talk(&mut back, &mut two)?;
    let chat = view(&two.bob, &two.ids[1])?;
    assert_eq!((&chat.title[..], chat.members.len()), ("Team", 3));
    let names = chat.members.iter().filter_map(|m| m.own_name.as_deref());
    assert_eq!(names.count(), 0);
    Ok(())
}

/// The first primary is lost, and the phone removed it.
fn promoted(fixture: &Fixture) -> Result<Two> {
    promoted_of(two(fixture)?)
}

fn promoted_of(mut two: Two) -> Result<Two> {
    let devices = two.phone.snapshot()?.devices;
    let lost = devices.iter().find(|one| one.primary).unwrap();
    two.phone.remove_device(&lost.leaf, PASSWORD)?;
    settle(&mut [&mut two.phone, &mut two.bob, &mut two.carol])?;
    assert_eq!(two.bob.leaf_count(&two.ids[1])?, 3);
    Ok(two)
}

fn device_problem<T>(result: Result<T>) -> Option<DeviceProblem> {
    result.err()?.downcast_ref::<DeviceProblem>().copied()
}

/// The copy of the keys in a file of this moment, opened with the words.
fn copied(client: &Client, byte: u8) -> Result<serde_json::Value> {
    let keys = client.backup_keys()?.expect("a recovery key");
    let file = file_of(client)?;
    let parts = im_core::backup::Reader::new(&file[..], &keys).unwrap();
    for part in parts {
        let part: serde_json::Value = serde_json::from_slice(&part?)?;
        if let Some(copy) = part.get("keys") {
            return open_key_copy(
                &serde_json::to_vec(copy)?,
                &words(byte),
            );
        }
    }
    anyhow::bail!("no copy")
}

fn count(copy: &serde_json::Value) -> usize {
    copy["chats"].as_array().map_or(0, Vec::len)
}

#[test]
fn the_words_make_a_living_device_a_full_primary() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = promoted(&fixture)?;
    assert!(!two.bob.backup_view()?.words_needed);
    let phone = &mut two.phone;
    let roots = |phone: &mut Client| -> Result<_> {
        let mut held = Vec::new();
        for label in CHATS {
            let id = named_chat(phone, label)?.id;
            held.push(phone.holds_root(&id)?);
        }
        Ok(held)
    };
    assert!(phone.backup_view()?.words_needed);
    assert_eq!(phone.chats_without_root()?, 2);
    assert_eq!(phone.backup_view()?.without_root, 2);
    let error = phone.take_roots(&words(8)).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&FileError::OtherKey));
    assert!(phone.backup_view()?.words_needed);
    assert_eq!(roots(phone)?, [false, false]);
    assert!(phone.backup_keys()?.unwrap().roots.is_none());
    let linked = device_problem(phone.link_device(PASSWORD));
    assert_eq!(linked, Some(DeviceProblem::NoRoots));

    assert_eq!(phone.take_roots(&words(7))?, Roots { chats: 2, kept: 0 });
    assert_eq!(roots(phone)?, [true, true]);
    assert!(!phone.backup_view()?.words_needed);
    assert_eq!(phone.chats_without_root()?, 0);
    phone.set_link_pause(Duration::ZERO);
    let mut tablet = fixture.client("tablet")?;
    let others = &mut [&mut two.bob, &mut two.carol];
    link(phone, &mut tablet, others, "Tablet")?;
    let Two { phone, bob, carol, ids, .. } = &mut two;
    settle(&mut [phone, &mut tablet, bob, carol])?;
    for (label, own) in CHATS.into_iter().zip(&ids[..2]) {
        let id = named_chat(&tablet, label)?.id;
        both_talk((&mut *bob, own), (&mut tablet, &id))?;
    }
    // the files of both devices give the full return now
    for client in [&*phone, &tablet] {
        assert_eq!(count(&copied(client, 7)?), 2);
    }
    Ok(())
}

#[test]
fn a_closed_chat_does_not_stop_a_link() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    let (mut dave, own) = contact(&fixture, &mut two.alice, "d")?;
    settle(&mut [&mut two.alice, &mut two.phone, &mut dave])?;
    assert_eq!(dave.leaf_count(&own)?, 3);
    dave.leave(own)?;
    settle(&mut [&mut two.alice, &mut two.phone])?;
    let mut two = promoted_of(two)?;
    // the copy does not have the root of the closed chat
    let taken = two.phone.take_roots(&words(7))?;
    assert_eq!(taken, Roots { chats: 2, kept: 0 });
    let closed = named_chat(&two.phone, "Chat")?;
    assert_eq!(closed.problem, Some(Problem::PeerLeft));
    assert!(!two.phone.holds_root(&closed.id)?);
    assert!(two.phone.link_device(PASSWORD).is_ok());
    Ok(())
}

#[test]
fn only_a_primary_takes_the_roots() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    assert!(!two.phone.backup_view()?.words_needed);
    assert!(!two.alice.backup_view()?.words_needed);
    let taken = device_problem(two.phone.take_roots(&words(7)));
    assert_eq!(taken, Some(DeviceProblem::NotPrimary));
    assert!(two.phone.backup_keys()?.unwrap().roots.is_none());
    Ok(())
}

#[test]
fn a_primary_with_no_roots_keeps_the_good_copy() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = promoted(&fixture)?;
    let phone = &mut two.phone;
    let good = copied(phone, 7)?;
    assert_eq!(count(&good), 2);
    let (mut dave, _) = contact(&fixture, phone, "d")?;
    settle(&mut [phone, &mut dave])?;
    // the new chat has its root here, and the copy does not have it
    assert_eq!(phone.chats_without_root()?, 2);
    assert_eq!(copied(phone, 7)?, good);
    let refused = device_problem(phone.set_recovery_key(&words(8)));
    assert_eq!(refused, Some(DeviceProblem::NoRoots));
    assert_eq!(copied(phone, 7)?, good);
    let kept = phone.backup_keys()?.unwrap().id;
    assert_eq!(kept, words(7).keys().id);

    phone.set_recovery_key_with_loss(&words(8))?;
    let copy = copied(phone, 8)?;
    assert_eq!(count(&copy), 1);
    settle(&mut [phone, &mut dave])?;
    assert_eq!(copied(phone, 8)?, copy);
    // no words can help any more
    assert!(!phone.backup_view()?.words_needed);
    assert_eq!(phone.chats_without_root()?, 2);
    let linked = device_problem(phone.link_device(PASSWORD));
    assert_eq!(linked, Some(DeviceProblem::NoRoots));
    Ok(())
}

/// The loss of a primary is known to the device that takes its place.
#[test]
fn the_next_primary_keeps_the_files_of_before_a_loss() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    two.alice.set_recovery_key_with_loss(&words(8))?;
    let Two { alice, phone, bob, carol, .. } = &mut two;
    settle(&mut [alice, phone, bob, carol])?;
    let mut two = promoted_of(two)?;
    let phone = &mut two.phone;
    phone.take_roots(&words(8))?;
    phone.set_recovery_key(&words(9))?;
    phone.archive_written(&words(9).keys().id, 5, None)?;
    let view = phone.backup_view()?;
    assert!(view.keep_old && !view.destroy_old);
    Ok(())
}

/// The first primary is lost before the phone got its last chat, the one
/// with Dave. The phone has that chat in the copy only.
fn with_a_chat_in_the_copy(
    fixture: &Fixture,
) -> Result<(Two, Client, String)> {
    let mut two = two(fixture)?;
    let (mut dave, own) = contact(fixture, &mut two.alice, "d")?;
    settle(&mut [&mut two.alice, &mut dave])?;
    two.phone.sync()?;
    let two = promoted_of(two)?;
    assert_eq!(two.phone.snapshot()?.chats.len(), 2);
    assert_eq!(count(&copied(&two.phone, 7)?), 3);
    Ok((two, dave, own))
}

#[test]
fn a_new_key_does_not_drop_a_chat_of_the_copy() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Pair { mut alice, mut bob, .. } = pair(&fixture)?;
    alice.set_link_pause(Duration::ZERO);
    let mut phone = fixture.client("phone")?;
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let (mut dave, _) = contact(&fixture, &mut alice, "d")?;
    settle(&mut [&mut alice, &mut dave])?;
    phone.sync()?;
    let devices = phone.snapshot()?.devices;
    let lost = devices.iter().find(|one| one.primary).unwrap();
    phone.remove_device(&lost.leaf, PASSWORD)?;
    settle(&mut [&mut phone, &mut bob])?;
    // no chat is left that the count could see
    let id = named_chat(&phone, "Bob")?.id;
    phone.delete_here(id)?;
    assert_eq!(phone.chats_without_root()?, 0);
    assert!(phone.backup_view()?.words_needed);
    assert_eq!(phone.backup_view()?.without_root, 0);
    let good = copied(&phone, 7)?;
    assert_eq!(count(&good), 2);
    let refused = device_problem(phone.set_recovery_key(&words(8)));
    assert_eq!(refused, Some(DeviceProblem::NoRoots));
    assert_eq!(copied(&phone, 7)?, good);
    phone.set_recovery_key_with_loss(&words(8))?;
    assert_eq!(count(&copied(&phone, 8)?), 0);
    assert!(!phone.backup_view()?.words_needed);
    Ok(())
}

#[test]
fn a_chat_that_only_the_copy_has_comes_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (two, mut dave, own) = with_a_chat_in_the_copy(&fixture)?;
    let Two { mut phone, mut bob, mut carol, .. } = two;
    let taken = phone.take_roots(&words(7))?;
    assert_eq!(taken, Roots { chats: 2, kept: 1 });
    settle(&mut [&mut phone, &mut bob, &mut carol])?;
    assert_eq!(count(&copied(&phone, 7)?), 3);
    phone.set_recovery_key(&words(8))?;
    assert_eq!(count(&copied(&phone, 8)?), 3);
    drop(phone);
    let mut phone = fixture.reopen("phone")?;
    settle(&mut [&mut phone, &mut bob, &mut carol])?;
    assert_eq!(count(&copied(&phone, 8)?), 3);
    let file = file_of(&phone)?;
    drop(phone);
    let (mut back, done) = restored(&fixture, "third", &file, &words(8))?;
    // the file has no history of the third one
    assert_eq!((done.chats, done.returning), (2, 3));
    let row = named_chat(&back, "Chat")?;
    assert!(row.restored && row.messages.is_empty());
    assert_eq!(row.returning, Some(ReturnState::Waiting));
    // the next file names it with the copy only
    let file = file_of(&back)?;
    let mut vault = new_vault(&fixture, "fourth")?;
    let done = restore(&mut vault, &file[..], &words(8))?;
    assert_eq!((done.chats, done.returning), (2, 3));
    settle(&mut [&mut back, &mut bob, &mut carol, &mut dave])?;
    assert_eq!(back.returning()?, 0);
    let chats = back.snapshot()?.chats;
    assert!(chats.iter().all(|one| !one.restored));
    let new = chats.iter().find(|one| !CHATS.contains(&&*one.label));
    let id = new.expect("the chat with dave").id.clone();
    both_talk((&mut dave, &own), (&mut back, &id))?;
    assert_eq!(dave.leaf_count(&own)?, 2);
    assert_eq!(count(&copied(&back, 8)?), 3);
    Ok(())
}

#[test]
fn a_chat_with_no_history_can_be_removed() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (two, dave, _) = with_a_chat_in_the_copy(&fixture)?;
    let Two { mut phone, mut bob, mut carol, .. } = two;
    phone.take_roots(&words(7))?;
    settle(&mut [&mut phone, &mut bob, &mut carol])?;
    let file = file_of(&phone)?;
    drop((phone, dave));
    let (mut back, _) = restored(&fixture, "third", &file, &words(7))?;
    settle(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(back.returning()?, 1);
    let row = named_chat(&back, "Chat")?;
    back.remove_restored(&row.id)?;
    assert_eq!(back.returning()?, 0);
    back.sync()?;
    assert_eq!(count(&copied(&back, 7)?), 2);
    assert_eq!(back.snapshot()?.chats.len(), 2);
    Ok(())
}

/// The file with no entry and no history of the chat with this label.
fn with_no_part_of(file: &[u8], label: &str) -> Result<Vec<u8>> {
    let keys = words(7).keys();
    let mut writer = im_core::backup::Writer::new(Vec::new(), &keys)?;
    let mut gone = None;
    for part in im_core::backup::Reader::new(file, &keys).unwrap() {
        let part = part?;
        let json: serde_json::Value = serde_json::from_slice(&part)?;
        if json["chat"]["label"] == label {
            gone = Some(json["chat"]["gid"].clone());
            continue;
        }
        if gone.is_some() && gone.as_ref() == json["history"].get("gid") {
            continue;
        }
        writer.part(&part)?;
    }
    assert!(gone.is_some(), "{label}");
    writer.finish()
}

#[test]
fn a_group_with_no_history_keeps_its_title() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Two { alice, mut bob, mut carol, .. } = two(&fixture)?;
    let file = with_no_part_of(&file_of(&alice)?, "Team")?;
    drop(alice);
    let (mut back, done) = restored(&fixture, "third", &file, &words(7))?;
    assert_eq!((done.chats, done.returning), (1, 2));
    assert_eq!(named_chat(&back, "Chat")?.kind, GroupKind::Group);
    settle(&mut [&mut back, &mut bob, &mut carol])?;
    let team = named_chat(&back, "Team")?;
    assert!(!team.restored, "the title is not `Chat`");
    Ok(())
}

#[test]
fn a_replaced_device_needs_no_words() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut two = two(&fixture)?;
    came_back(&fixture, &mut two)?;
    two.phone.sync()?;
    assert!(two.phone.replaced()?);
    let devices = two.phone.snapshot()?.devices;
    let lost = devices.iter().find(|one| one.primary).unwrap();
    two.phone.remove_device(&lost.leaf, PASSWORD)?;
    settle(&mut [&mut two.phone])?;
    let view = two.phone.backup_view()?;
    assert_eq!(view.primary, None);
    assert!(two.phone.backup_keys()?.unwrap().roots.is_none());
    assert!(!view.words_needed);
    Ok(())
}

#[test]
fn a_device_with_no_copy_says_so() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.voucher_client("a")?;
    let problem = device_problem(alice.take_roots(&words(7)));
    assert_eq!(problem, Some(DeviceProblem::NoCopy));
    assert!(alice.backup_keys()?.is_none());
    Ok(())
}
