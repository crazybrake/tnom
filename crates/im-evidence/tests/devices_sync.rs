mod common;

use anyhow::Result;
use common::devices::{contact, group_of, link, only_chat, settle, texts};
use common::Fixture;
use std::time::Duration;

#[test]
fn a_chat_made_after_the_link_reaches_the_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [], "Phone")?;
    let (mut bob, b_chat) = contact(&fixture, &mut alice, "b")?;
    let a_chat = only_chat(&alice)?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_chat = only_chat(&phone)?;
    bob.send(b_chat.clone(), "to both")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to both".to_owned(), false);
    assert!(texts(&alice, &a_chat)?.contains(&got));
    assert!(texts(&phone, &p_chat)?.contains(&got));
    phone.send(p_chat.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let sent = ("from the phone".to_owned(), true);
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&bob, &b_chat)?.contains(&seen));
    assert!(texts(&alice, &a_chat)?.contains(&sent));
    assert!(alice.snapshot()?.transfers.is_empty());
    Ok(())
}

#[test]
fn a_group_made_after_the_link_reaches_the_device() -> Result<()> {
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    link(&mut alice, &mut phone, &mut [&mut bob], "Phone")?;
    let ids = group_of(&mut [&mut alice, &mut bob])?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let p_group = only_chat(&phone)?;
    let chat = &phone.snapshot()?.chats[0];
    assert_eq!(chat.members.len(), 2);
    bob.send(ids[1].clone(), "to all")?;
    phone.send(p_group.clone(), "from the phone")?;
    settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let got = ("to all".to_owned(), false);
    let sent = ("from the phone".to_owned(), true);
    let seen = ("from the phone".to_owned(), false);
    assert!(texts(&alice, &ids[0])?.contains(&got));
    assert!(texts(&phone, &p_group)?.contains(&got));
    assert!(texts(&alice, &ids[0])?.contains(&sent));
    assert!(texts(&bob, &ids[1])?.contains(&seen));
    Ok(())
}
