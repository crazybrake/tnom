//! The return after a full loss, with the file and the words.

use super::*;
use im_core::group::MemberId;

/// The members of the chat with this name of `client`.
fn member(chat: &ChatView, own_name: &str) -> MemberId {
    let mut all = chat.members.iter();
    let named = all.find(|one| one.own_name.as_deref() == Some(own_name));
    named.expect("the member").id.clone()
}

#[test]
fn a_direct_chat_comes_back() -> Result<()> {
    wait(0);
    // the lost person made the chat, or it joined the chat
    for maker in [true, false] {
        let fixture = Fixture::new()?;
        let Pair { alice, mut bob, b, .. } = pair_of(&fixture, maker)?;
        let file = file_of(&alice)?;
        drop(alice);
        let (mut back, _) = restored(&fixture, "new", &file, &words(7))?;
        back.sync()?;
        let chat = named_chat(&back, "Bob")?;
        assert!(chat.restored, "nobody is online");
        bob.sync()?;
        back.sync()?;
        let chat = named_chat(&back, "Bob")?;
        assert!(!chat.restored && chat.returning.is_none());
        assert_eq!(back.returning()?, 0);
        assert_eq!(said(&chat), ["one", "two"]);
        assert_eq!(chat.unread, 0);
        both_talk((&mut bob, &b), (&mut back, &chat.id))?;
        assert_eq!(bob.leaf_count(&b)?, 2);
        assert_eq!(named_chat(&back, "Bob")?.id, chat.id);
    }
    Ok(())
}

#[test]
fn a_full_loss_and_a_full_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let second = fixture.second()?;
    let Pair { mut alice, mut bob, a, b } = pair(&fixture)?;
    let code = named_chat(&alice, "Bob")?.verification_code;
    alice.verify(a, &code)?;
    let other = alice.redeem(&second.voucher())?;
    let team = alice.create_group_on(other, "Team")?;
    let mut carol = fixture.client("c")?;
    let mut ids = Vec::new();
    for friend in [&mut bob, &mut carol] {
        let code = alice.create_invite(team.clone(), once())?;
        ids.push(friend.join(&code)?);
        sync_all(&mut [&mut alice, friend])?;
        sync_all(&mut [&mut alice, friend])?;
    }
    alice.set_own_name(team.clone(), Some("Alice"))?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    bob.set_own_name(ids[0].clone(), Some("Robert"))?;
    let mut all = [&mut alice, &mut bob, &mut carol];
    sync_all(&mut all)?;
    let robert = member(&named_chat(&alice, "Team")?, "Robert");
    alice.set_alias(team.clone(), &robert, Some("Bobby"))?;
    let code = |chat: &ChatView| {
        let mut members = chat.members.iter();
        members.find(|one| one.id == robert).unwrap().code.clone()
    };
    let shown = code(&named_chat(&alice, "Team")?);
    alice.verify_member(team.clone(), &robert, &shown)?;
    alice.send(team.clone(), "to all")?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol])?;
    let file = file_of(&alice)?;
    bob.send(ids[0].clone(), "nobody of alice reads this")?;
    drop(alice);

    let (mut back, done) = restored(&fixture, "new", &file, &words(7))?;
    assert_eq!((done.chats, done.returning), (2, 2));
    let redeems = |shared: &crate::common::Shared| shared.count("redeem");
    let before = redeems(&fixture.shared) + redeems(&second.shared);
    sync_all(&mut [&mut back, &mut bob, &mut carol])?;
    sync_all(&mut [&mut back, &mut bob, &mut carol])?;
    assert_eq!(back.snapshot()?.chats.len(), 2);
    let direct = named_chat(&back, "Bob")?;
    let group = named_chat(&back, "Team")?;
    assert!(!direct.restored && !group.restored);
    assert!(direct.verification == Verification::Verified);
    assert_eq!(said(&direct), ["one", "two"]);
    assert_eq!(said(&group), ["to all"]);
    assert_eq!(group.own_name.as_deref(), Some("Alice"));
    let mut members = group.members.iter();
    let friend = members.find(|one| one.id == robert).unwrap();
    assert_eq!(friend.alias.as_deref(), Some("Bobby"));
    assert!(friend.verified);
    both_talk((&mut bob, &b), (&mut back, &direct.id))?;
    both_talk((&mut bob, &ids[0]), (&mut back, &group.id))?;
    both_talk((&mut carol, &ids[1]), (&mut back, &group.id))?;
    for id in [&direct.id, &group.id] {
        // the line comes after the old history
        let chat = view(&back, id)?;
        let gap = chat.messages.iter().position(|line| {
            line.event.as_deref().is_some_and(|text| text == GAP)
        });
        let texts = chat.messages.iter();
        let old = texts.clone().position(|line| line.text == "one");
        let old = old.or(texts.clone().position(|m| m.text == "to all"));
        let new = texts.clone().position(|m| m.text == "i am back");
        assert!(old < gap && gap < new, "{old:?} {gap:?} {new:?}");
        let lines = texts.filter_map(|line| line.event.as_deref());
        assert_eq!(lines.filter(|line| *line == GAP).count(), 1);
    }
    // the old leaves are gone
    assert_eq!(bob.leaf_count(&b)?, 2);
    assert_eq!(carol.leaf_count(&ids[1])?, 3);
    let seen = named_member(&carol, &ids[1], "Alice")?;
    assert!(seen, "the others see the own name");
    let after = redeems(&fixture.shared) + redeems(&second.shared);
    assert_eq!(before, after, "no voucher");
    // nothing is left to do
    assert!(!back.watch_plan()?.polled);
    Ok(())
}

fn named_member(client: &Client, id: &str, name: &str) -> Result<bool> {
    let members = view(client, id)?.members;
    Ok(members.iter().any(|m| m.own_name.as_deref() == Some(name)))
}
