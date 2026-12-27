//! The return of a person that lost all devices: a member that is online
//! brings the person back. Here the restored client is a new client with
//! the test calls `ask_back` and `come_back`; `comeback/restored.rs` has
//! the real one.

mod common;
#[path = "comeback/restored.rs"]
mod restored;

use anyhow::Result;
use common::devices::{contact, events, group_of, sync_all, texts};
use common::{Fault, Fixture};
use im_core::client::{ChatView, Client, LostLeaf, Verification};
use im_core::group::{MemberId, Role};
use im_wire::{Blob, Code, Operation};
use std::time::Duration;

const LINE: &str =
    "came back with a recovery key. The old devices are removed";
const DAY: u64 = 24 * 60 * 60;

/// The restored client of a lost person, and its request in one chat.
struct Back {
    client: Client,
    leaf: LostLeaf,
}

impl Back {
    /// Joins with the answer, and goes on as a normal client.
    fn join(&mut self) -> Result<String> {
        let id = self.client.come_back(&self.leaf)?;
        let id = id.expect("an answer");
        self.client.sync()?;
        Ok(id)
    }
}

/// `lost` asks for a return into its chat `id` from the new profile
/// `name`.
fn ask_back(
    fixture: &Fixture,
    lost: &Client,
    id: &str,
    name: &str,
) -> Result<Back> {
    let mut client = fixture.client(name)?;
    let leaf = client.ask_back(lost, id, 1)?;
    Ok(Back { client, leaf })
}

fn wait(seconds: u64) {
    Client::set_return_wait(Some(Duration::from_secs(seconds)));
}

fn view(client: &Client, id: &str) -> Result<ChatView> {
    let mut chats = client.snapshot()?.chats.into_iter();
    Ok(chats.find(|chat| chat.id == id).expect("the chat"))
}

fn own_id(client: &Client, id: &str) -> Result<MemberId> {
    client.root_of_chat(id)
}

/// The lines of returns and of devices in a chat.
fn lines(client: &Client, id: &str) -> Result<Vec<String>> {
    let mut lines = events(client, id)?;
    lines.retain(|line| line.contains("device"));
    Ok(lines)
}

/// The chat shows one line of a return and no line of a device.
fn shows_one_return(client: &Client, id: &str) -> Result<()> {
    let lines = lines(client, id)?;
    assert!(lines.len() == 1 && lines[0].ends_with(LINE), "{lines:?}");
    Ok(())
}

/// The plain records of this kind in the logs of the server.
fn records(fixture: &Fixture, magic: &[u8]) -> Vec<Blob> {
    let appends = fixture.shared.appends.lock().unwrap();
    let record = |operation: &Operation| match operation {
        Operation::Append { record, .. } => Some(record.clone()),
        _ => None,
    };
    let mut records: Vec<Blob> =
        appends.iter().filter_map(record).collect();
    records.retain(|record| record.data().starts_with(magic));
    records
}

fn answers(fixture: &Fixture) -> usize {
    records(fixture, b"IMRA").len()
}

/// A text of each of the two arrives at the other.
fn both_talk(
    (one, one_id): (&mut Client, &str),
    (two, two_id): (&mut Client, &str),
) -> Result<()> {
    one.send(one_id.to_owned(), "are you there")?;
    two.send(two_id.to_owned(), "i am back")?;
    sync_all(&mut [&mut *one, &mut *two])?;
    let has = |client: &Client, id: &str, text: &str| -> Result<bool> {
        Ok(texts(client, id)?.contains(&(text.to_owned(), false)))
    };
    assert!(has(one, one_id, "i am back")?);
    assert!(has(two, two_id, "are you there")?);
    Ok(())
}

#[test]
fn a_peer_brings_the_other_person_back() -> Result<()> {
    wait(0);
    // the lost person made the chat, or it joined the chat
    for creator in [true, false] {
        let fixture = Fixture::new()?;
        let (alice, bob, a, b) = fixture.pair()?;
        let (lost, lost_id, mut peer, id) =
            if creator { (alice, a, bob, b) } else { (bob, b, alice, a) };
        peer.sync()?;
        let code = view(&peer, &id)?.verification_code;
        peer.verify(id.clone(), &code)?;
        let mut back = ask_back(&fixture, &lost, &lost_id, "new")?;
        assert!(back.client.come_back(&back.leaf)?.is_none());
        peer.sync()?;
        shows_one_return(&peer, &id)?;
        let mark = view(&peer, &id)?.verification;
        assert!(mark == Verification::Verified);
        assert_eq!(peer.leaf_count(&id)?, 2);
        // only the new leaf opens the one answer
        let sent = records(&fixture, b"IMRA");
        assert_eq!(sent.len(), 1);
        assert!(peer.answer_form(&back.leaf, sent[0].data()).is_err());
        let form = back.client.answer_form(&back.leaf, sent[0].data())?;
        assert_eq!(form.as_ref(), Some(b"IMW2"));
        let new_id = back.join()?;
        both_talk((&mut peer, &id), (&mut back.client, &new_id))?;
        // the person that made the chat holds the manage token: it
        // changes the tokens, and the new leaf gets the write token
        assert_eq!(fixture.rotations(), usize::from(!creator));
        let manages = back.client.chat_manage(&new_id)?.is_some();
        assert_eq!(manages, creator);
        let write = peer.log_write(&id)?.1;
        assert!(write == back.client.log_write(&new_id)?.1);
        let same = write == lost_write(lost, &lost_id)?;
        assert_eq!(same, creator);
        assert!(!peer.watch_plan()?.polled);
        shows_one_return(&peer, &id)?;
    }
    Ok(())
}

fn lost_write(mut lost: Client, id: &str) -> Result<im_wire::Token> {
    Ok(lost.log_write(id)?.1)
}

/// A group of `alice` (owner), `bob`, `carol`, and `dave`, with the chat
/// ID of each.
struct Four {
    alice: Client,
    bob: Client,
    carol: Client,
    dave: Client,
    ids: Vec<String>,
}

fn four(fixture: &Fixture) -> Result<Four> {
    let mut alice = fixture.client("a")?;
    let mut bob = fixture.client("b")?;
    let mut carol = fixture.client("c")?;
    let mut dave = fixture.client("d")?;
    let ids =
        group_of(&mut [&mut alice, &mut bob, &mut carol, &mut dave])?;
    Ok(Four { alice, bob, carol, dave, ids })
}

fn role(
    client: &Client,
    id: &str,
    who: &MemberId,
) -> Result<Option<Role>> {
    let members = view(client, id)?.members;
    Ok(members.into_iter().find(|m| m.id == *who).map(|m| m.role))
}

#[test]
fn any_member_brings_a_person_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, mut bob, mut carol, mut dave, ids } =
        four(&fixture)?;
    let owner = own_id(&alice, &ids[0])?;
    let mut back = ask_back(&fixture, &alice, &ids[0], "new")?;
    // bob is a member with no right, and the only one online
    bob.sync()?;
    let id = back.join()?;
    sync_all(&mut [&mut carol, &mut dave, &mut bob, &mut back.client])?;
    let others = [(&mut bob, 1), (&mut carol, 2), (&mut dave, 3)];
    for (client, at) in others {
        shows_one_return(client, &ids[at])?;
        assert_eq!(role(client, &ids[at], &owner)?, Some(Role::Owner));
        assert_eq!(client.leaf_count(&ids[at])?, 4);
        both_talk((client, &ids[at]), (&mut back.client, &id))?;
    }
    assert_eq!(answers(&fixture), 1);
    // the owner comes back with its rights
    let friend = own_id(&bob, &ids[1])?;
    back.client.set_role(id, &friend, Role::Admin)?;
    sync_all(&mut [&mut back.client, &mut bob, &mut dave])?;
    assert_eq!(role(&dave, &ids[3], &friend)?, Some(Role::Admin));
    assert!(bob.chat_manage(&ids[1])?.is_some());
    Ok(())
}

#[test]
fn an_admin_changes_the_tokens_of_a_lost_owner() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, mut carol, mut dave, ids } =
        four(&fixture)?;
    let admin = own_id(&carol, &ids[2])?;
    alice.set_role(ids[0].clone(), &admin, Role::Admin)?;
    sync_all(&mut [&mut alice, &mut bob, &mut carol, &mut dave])?;
    assert!(carol.chat_manage(&ids[2])?.is_some());
    let before = fixture.rotations();
    let mut back = ask_back(&fixture, &alice, &ids[0], "new")?;
    // bob commits and holds no manage token; carol does
    bob.sync()?;
    assert_eq!(fixture.rotations(), before);
    sync_all(&mut [&mut carol, &mut bob, &mut dave])?;
    assert_eq!(fixture.rotations(), before + 1);
    // the returned owner gets the new tokens by the access record
    let id = back.join()?;
    let write = carol.log_write(&ids[2])?.1;
    assert!(write == back.client.log_write(&id)?.1);
    assert!(write == dave.log_write(&ids[3])?.1);
    let manage = back.client.chat_manage(&id)?;
    assert!(manage.is_some() && manage == carol.chat_manage(&ids[2])?);
    assert!(write != lost_write(alice, &ids[0])?);
    both_talk((&mut dave, &ids[3]), (&mut back.client, &id))
}

#[test]
fn two_members_make_one_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, bob: lost, mut carol, mut dave, ids } =
        four(&fixture)?;
    let mut back = ask_back(&fixture, &lost, &ids[1], "new")?;
    // the owner only reads the request now; both others commit in the
    // same epoch
    wait(60 * 60);
    alice.sync()?;
    wait(0);
    fixture.fault(Fault::Unavailable);
    for (client, at) in [(&mut carol, 2), (&mut dave, 3)] {
        let _ = client.sync();
        assert!(client.return_pending(&ids[at])?);
    }
    fixture.fault(Fault::None);
    carol.sync()?;
    // the owner changes the tokens, so the log refuses the late commit
    // of dave, and he reads the new token
    alice.sync()?;
    alice.sync()?;
    assert_eq!(fixture.rotations(), 1);
    dave.sync()?;
    sync_all(&mut [&mut alice, &mut carol, &mut dave])?;
    let others = [(&mut alice, 0), (&mut carol, 2), (&mut dave, 3)];
    for (client, at) in others {
        shows_one_return(client, &ids[at])?;
        assert!(client.kept_returns(&ids[at])?.is_empty());
        assert!(!client.return_pending(&ids[at])?);
        assert!(view(client, &ids[at])?.problem.is_none());
    }
    assert_eq!((answers(&fixture), fixture.rotations()), (1, 1));
    let id = back.join()?;
    for (client, at) in [(&mut alice, 0), (&mut dave, 3)] {
        both_talk((client, &ids[at]), (&mut back.client, &id))?;
    }
    // the tokens that the lost device knows are over
    let write = back.client.log_write(&id)?.1;
    assert!(write == dave.log_write(&ids[3])?.1);
    assert!(write != lost_write(lost, &ids[1])?);
    Ok(())
}

#[test]
fn another_commit_only_moves_the_return() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol: lost, dave, ids } =
        four(&fixture)?;
    let mut back = ask_back(&fixture, &lost, &ids[2], "new")?;
    fixture.fault(Fault::Unavailable);
    let _ = bob.sync();
    fixture.fault(Fault::None);
    assert!(bob.return_pending(&ids[1])?);
    // the owner takes the epoch of the commit of bob
    wait(60 * 60);
    let friend = own_id(&dave, &ids[3])?;
    alice.set_role(ids[0].clone(), &friend, Role::Admin)?;
    alice.sync()?;
    bob.sync()?;
    assert!(!bob.return_pending(&ids[1])?);
    assert_eq!(bob.kept_returns(&ids[1])?, [1]);
    assert!(lines(&bob, &ids[1])?.is_empty());
    // it waits a new time
    assert!(bob.watch_plan()?.polled);
    bob.sync()?;
    assert!(lines(&bob, &ids[1])?.is_empty());
    Client::advance_clock(60 * 60);
    bob.sync()?;
    shows_one_return(&bob, &ids[1])?;
    let id = back.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))
}

#[test]
fn a_request_waits_for_an_old_client() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    Client::make_old_links(true);
    let made = four(&fixture);
    Client::make_old_links(false);
    let Four { alice, mut bob, mut carol, mut dave, ids } = made?;
    // bob and dave update; carol does not, and the caps of the lost
    // person are old too
    sync_all(&mut [&mut bob, &mut dave])?;
    let mut back = ask_back(&fixture, &alice, &ids[0], "new")?;
    for _ in 0..3 {
        bob.sync()?;
    }
    assert!(!bob.return_pending(&ids[1])?);
    assert!(lines(&bob, &ids[1])?.is_empty());
    let old = own_id(&carol, &ids[2])?;
    let shown = view(&bob, &ids[1])?;
    let member = shown.members.iter().find(|m| m.id == old);
    let [stop] = &shown.return_waits[..] else { panic!("one wait") };
    assert_eq!(stop.late, [member.unwrap().name.clone()]);
    let lost = own_id(&alice, &ids[0])?;
    let lost = shown.members.iter().find(|m| m.id == lost);
    assert_eq!(stop.name, lost.unwrap().name);
    assert!(!bob.watch_plan()?.polled, "it can wait for days");
    // carol updates
    wait(60 * 60);
    carol.sync()?;
    bob.sync()?;
    assert!(view(&bob, &ids[1])?.return_waits.is_empty());
    assert!(bob.watch_plan()?.polled, "a new wait");
    assert!(lines(&bob, &ids[1])?.is_empty());
    Client::advance_clock(60 * 60);
    bob.sync()?;
    shows_one_return(&bob, &ids[1])?;
    let id = back.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))
}

#[test]
fn a_request_waits_for_an_old_leaf() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    Client::make_old_leaves(true);
    let pair = fixture.client("a").and_then(|mut alice| {
        let mut bob = fixture.client("b")?;
        let new = common::named("Old friend");
        let code = alice.create_contact(&new)?;
        let id = bob.join(&code)?;
        alice.sync()?;
        bob.sync()?;
        Ok((alice, bob, id))
    });
    Client::make_old_leaves(false);
    let (mut alice, bob, b) = pair?;
    let a = view_id(&alice)?;
    // alice updates her leaf; the leaf of bob stays old, as bob is lost,
    // and MLS refuses the return
    alice.sync()?;
    alice.sync()?;
    ask_back(&fixture, &bob, &b, "new")?;
    for _ in 0..3 {
        alice.sync()?;
    }
    let chat = view(&alice, &a)?;
    let wait = &chat.return_waits[0];
    assert_eq!(wait.name, "Old friend");
    assert!(wait.never && wait.late.is_empty());
    assert!(chat.problem.is_none());
    assert!(lines(&alice, &a)?.is_empty());
    assert!(!alice.watch_plan()?.polled);
    Ok(())
}

fn view_id(client: &Client) -> Result<String> {
    common::devices::only_chat(client)
}

#[test]
fn a_removed_person_gets_no_answer() -> Result<()> {
    wait(60 * 60);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol: lost, mut dave, ids } =
        four(&fixture)?;
    let who = own_id(&lost, &ids[2])?;
    ask_back(&fixture, &lost, &ids[2], "new")?;
    bob.sync()?;
    assert_eq!(bob.kept_returns(&ids[1])?, [1]);
    // the removal comes before the wait ends
    alice.remove_member(ids[0].clone(), &who)?;
    alice.sync()?;
    Client::advance_clock(2 * 60 * 60);
    sync_all(&mut [&mut bob, &mut alice])?;
    // dave reads the request and the removal at one time
    wait(0);
    sync_all(&mut [&mut dave, &mut alice])?;
    let others = [(&mut alice, 0), (&mut bob, 1), (&mut dave, 3)];
    for (client, at) in others {
        assert!(client.kept_returns(&ids[at])?.is_empty());
        assert_eq!(client.leaf_count(&ids[at])?, 3);
        assert_eq!(role(client, &ids[at], &who)?, None);
    }
    assert_eq!(answers(&fixture), 0);
    // the old tokens are over, so there is no later request
    assert!(ask_back(&fixture, &lost, &ids[2], "new 2").is_err());
    Ok(())
}

#[test]
fn the_last_request_counts() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (lost, mut bob, a, b) = fixture.pair()?;
    let mut client = fixture.client("new")?;
    let low = client.ask_back(&lost, &a, 5)?;
    let high = client.ask_back(&lost, &a, 9)?;
    let last = client.ask_back(&lost, &a, 7)?;
    bob.sync()?;
    assert_eq!(answers(&fixture), 1);
    shows_one_return(&bob, &b)?;
    for leaf in [low, last] {
        assert!(client.come_back(&leaf)?.is_none());
    }
    assert!(client.come_back(&high)?.is_some());
    // a request that is not above the new leaf brings nobody back
    let old = client.ask_back(&lost, &a, 9)?;
    wait(60 * 60);
    bob.sync()?;
    assert!(bob.kept_returns(&b)?.is_empty());
    assert!(client.come_back(&old)?.is_none());
    assert_eq!(answers(&fixture), 1);
    // a newer request comes while the commit for an older one waits
    let fixture = Fixture::new()?;
    wait(0);
    let (lost, mut bob, a, b) = fixture.pair()?;
    let mut client = fixture.client("new")?;
    client.ask_back(&lost, &a, 1)?;
    fixture.fault(Fault::Unavailable);
    let _ = bob.sync();
    assert!(bob.return_pending(&b)?);
    fixture.fault(Fault::None);
    let second = client.ask_back(&lost, &a, 2)?;
    for _ in 0..3 {
        bob.sync()?;
    }
    assert!(bob.kept_returns(&b)?.is_empty());
    assert!(client.come_back(&second)?.is_some());
    Ok(())
}

#[test]
fn a_large_group_brings_a_person_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, mut bob, mut carol, ids, .. } = four(&fixture)?;
    let mut back = ask_back(&fixture, &alice, &ids[0], "new")?;
    Client::test_tree_inline(Some(0));
    // the program stops after the merge, before the tree is up
    bob.stop_before_tree_part(true);
    assert!(bob.sync().is_err());
    shows_one_return(&bob, &ids[1])?;
    assert_eq!(answers(&fixture), 0);
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    bob.sync()?;
    Client::test_tree_inline(None);
    let sent = records(&fixture, b"IMRA");
    assert_eq!(sent.len(), 1);
    let form = back.client.answer_form(&back.leaf, sent[0].data())?;
    assert_eq!(form.as_ref(), Some(b"IMW3"));
    let id = back.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))?;
    both_talk((&mut carol, &ids[2]), (&mut back.client, &id))
}

#[test]
fn a_late_answer_is_not_for_a_newer_leaf() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, mut bob, mut carol, ids, .. } = four(&fixture)?;
    ask_back(&fixture, &alice, &ids[0], "new")?;
    Client::test_tree_inline(Some(0));
    bob.stop_before_tree_part(true);
    assert!(bob.sync().is_err());
    // the person asks again, and carol commits before bob has his tree
    // on the server
    let mut client = fixture.client("newer")?;
    let leaf = client.ask_back(&alice, &ids[0], 2)?;
    carol.sync()?;
    assert_eq!(answers(&fixture), 1);
    assert!(bob.sync().is_err());
    bob.stop_before_tree_part(false);
    bob.sync()?;
    Client::test_tree_inline(None);
    assert_eq!(answers(&fixture), 1, "the welcome of bob is over");
    let mut back = Back { client, leaf };
    let id = back.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))
}

#[test]
fn a_client_with_no_access_leaves_a_large_group_to_others() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { alice, bob, mut carol, ids, .. } = four(&fixture)?;
    drop(bob);
    fixture.edit_state("b", |state| {
        let gateway = state["gateways"][0].as_object_mut().unwrap();
        gateway.remove("enrollment");
    })?;
    let mut bob = fixture.reopen("b")?;
    let mut back = ask_back(&fixture, &alice, &ids[0], "new")?;
    Client::test_tree_inline(Some(0));
    bob.sync()?;
    // bob cannot put the tree on the server, so he does not commit
    assert!(!bob.return_pending(&ids[1])?);
    assert!(lines(&bob, &ids[1])?.is_empty());
    assert!(!bob.watch_plan()?.polled);
    carol.sync()?;
    Client::test_tree_inline(None);
    shows_one_return(&carol, &ids[2])?;
    let id = back.join()?;
    // a text that bob seals before he reads the commit is not for the
    // new leaf
    bob.sync()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))
}

#[test]
fn an_answer_goes_out_after_a_stop() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    let mut back = ask_back(&fixture, &alice, &a, "new")?;
    // the log takes the commit, and then nothing more
    fixture.shared.appends.lock().unwrap().clear();
    fixture.fault(Fault::RejectPlainAppends);
    let _ = bob.sync();
    shows_one_return(&bob, &b)?;
    assert_eq!(answers(&fixture), 0);
    drop(bob);
    fixture.fault(Fault::None);
    let mut bob = fixture.reopen("b")?;
    bob.sync()?;
    assert_eq!(answers(&fixture), 1);
    let id = back.join()?;
    both_talk((&mut bob, &b), (&mut back.client, &id))
}

#[test]
fn a_refused_return_does_not_stop_the_chat() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    ask_back(&fixture, &alice, &a, "new")?;
    bob.refuse_next_append(Code::Invalid);
    bob.sync()?;
    assert!(!bob.return_pending(&b)?);
    assert!(bob.kept_returns(&b)?.is_empty());
    assert!(lines(&bob, &b)?.is_empty());
    // a new request works
    let mut client = fixture.client("new 2")?;
    let leaf = client.ask_back(&alice, &a, 2)?;
    bob.sync()?;
    shows_one_return(&bob, &b)?;
    assert!(client.come_back(&leaf)?.is_some());
    Ok(())
}

#[test]
fn a_reader_brings_nobody_back() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol: lost, mut dave, ids } =
        four(&fixture)?;
    let reader = own_id(&bob, &ids[1])?;
    alice.set_role(ids[0].clone(), &reader, Role::Reader)?;
    sync_all(&mut [&mut alice, &mut bob, &mut dave])?;
    // the lost person read its new token before the loss
    let mut lost = lost;
    lost.sync()?;
    ask_back(&fixture, &lost, &ids[2], "new")?;
    sync_all(&mut [&mut bob])?;
    assert!(!bob.return_pending(&ids[1])?);
    assert!(!bob.watch_plan()?.polled);
    assert_eq!(answers(&fixture), 0);
    dave.sync()?;
    bob.sync()?;
    assert_eq!(answers(&fixture), 1);
    shows_one_return(&bob, &ids[1])?;
    assert!(bob.kept_returns(&ids[1])?.is_empty());
    Ok(())
}

#[test]
fn a_request_goes_after_fourteen_days() -> Result<()> {
    wait(30 * DAY);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    ask_back(&fixture, &alice, &a, "new")?;
    bob.sync()?;
    assert_eq!(bob.kept_returns(&b)?, [1]);
    Client::advance_clock(13 * DAY);
    bob.sync()?;
    assert_eq!(bob.kept_returns(&b)?, [1]);
    Client::advance_clock(DAY);
    // also when the log cannot be read, and the request is still kept
    assert!(!bob.watch_plan()?.polled);
    bob.sync()?;
    assert!(bob.kept_returns(&b)?.is_empty());
    assert!(!bob.watch_plan()?.polled);
    // an old request in the log is not taken again
    let mut client = fixture.client("new 2")?;
    client.ask_back(&alice, &a, 2)?;
    bob.sync()?;
    assert!(bob.kept_returns(&b)?.is_empty());
    assert_eq!(answers(&fixture), 0);
    Ok(())
}

#[test]
fn a_request_waits_while_the_time_runs() -> Result<()> {
    wait(60 * 60);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    let mut back = ask_back(&fixture, &alice, &a, "new")?;
    assert!(!bob.watch_plan()?.polled);
    bob.sync()?;
    // the time is no news of the server
    assert!(bob.watch_plan()?.polled);
    assert!(!bob.return_pending(&b)?);
    // the request is kept over a stop
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    assert_eq!(bob.kept_returns(&b)?, [1]);
    Client::advance_clock(60 * 60);
    bob.sync()?;
    assert!(!bob.watch_plan()?.polled);
    shows_one_return(&bob, &b)?;
    back.join()?;
    Ok(())
}

#[test]
fn an_own_device_takes_part_in_the_return_of_a_peer() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (bob, b) = contact(&fixture, &mut alice, "b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    let mut bob = bob;
    common::devices::link(
        &mut alice,
        &mut phone,
        &mut [&mut bob],
        "Phone",
    )?;
    common::devices::settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let (a, p) = (view_id(&alice)?, view_id(&phone)?);
    let before = fixture.rotations();
    let mut back = ask_back(&fixture, &bob, &b, "new")?;
    // the phone commits, and the server is busy at its token change
    phone.refuse_next_rotate(Code::Unavailable, 2);
    assert!(phone.sync().is_err());
    assert_eq!(fixture.rotations(), before);
    // the other device changes the tokens when it reads the commit
    alice.sync()?;
    assert!(fixture.rotations() > before);
    sync_all(&mut [&mut phone, &mut alice])?;
    let id = back.join()?;
    sync_all(&mut [&mut alice, &mut phone, &mut back.client])?;
    let returned = |lines: Vec<String>| {
        lines.iter().filter(|line| line.ends_with(LINE)).count()
    };
    assert_eq!(returned(lines(&alice, &a)?), 1);
    assert_eq!(returned(lines(&phone, &p)?), 1);
    both_talk((&mut phone, &p), (&mut back.client, &id))?;
    both_talk((&mut alice, &a), (&mut back.client, &id))
}

/// Runs one sync whose appends reach the server and give an error.
fn lose_replies(fixture: &Fixture, client: &mut Client) {
    fixture.fault(Fault::LoseAppendReply);
    assert!(client.sync().is_err());
    fixture.fault(Fault::None);
}

#[test]
fn a_lost_append_reply_keeps_the_answer_in_a_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol: lost, mut dave, ids } =
        four(&fixture)?;
    let mut back = ask_back(&fixture, &lost, &ids[2], "new")?;
    lose_replies(&fixture, &mut bob);
    assert!(bob.return_pending(&ids[1])?);
    assert!(lines(&bob, &ids[1])?.is_empty());
    // the owner merges the return, changes the tokens, and sends them
    let before = fixture.rotations();
    sync_all(&mut [&mut alice])?;
    assert_eq!(fixture.rotations(), before + 1);
    // the program of bob stopped too
    drop(bob);
    let mut bob = fixture.reopen("b")?;
    bob.sync()?;
    bob.sync()?;
    assert!(!bob.return_pending(&ids[1])?);
    assert_eq!(answers(&fixture), 1);
    let id = back.join()?;
    both_talk((&mut bob, &ids[1]), (&mut back.client, &id))?;
    both_talk((&mut dave, &ids[3]), (&mut back.client, &id))?;
    both_talk((&mut alice, &ids[0]), (&mut bob, &ids[1]))?;
    let all = [(&alice, 0), (&bob, 1), (&dave, 3)];
    for (client, at) in all {
        shows_one_return(client, &ids[at])?;
        assert!(!view(client, &ids[at])?.history_differs);
    }
    assert!(!view(&back.client, &id)?.history_differs);
    Ok(())
}

#[test]
fn a_lost_append_reply_keeps_the_answer_in_a_direct_chat() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let mut alice = fixture.client("a")?;
    let (mut bob, b) = contact(&fixture, &mut alice, "b")?;
    let mut phone = fixture.client("a2")?;
    alice.set_link_pause(Duration::ZERO);
    common::devices::link(
        &mut alice,
        &mut phone,
        &mut [&mut bob],
        "Phone",
    )?;
    common::devices::settle(&mut [&mut alice, &mut phone, &mut bob])?;
    let (a, p) = (view_id(&alice)?, view_id(&phone)?);
    let mut back = ask_back(&fixture, &bob, &b, "new")?;
    lose_replies(&fixture, &mut phone);
    assert!(phone.return_pending(&p)?);
    // the other device merges the return and changes the tokens
    let before = fixture.rotations();
    alice.sync()?;
    assert!(fixture.rotations() > before);
    sync_all(&mut [&mut phone, &mut alice])?;
    assert!(!phone.return_pending(&p)?);
    assert_eq!(answers(&fixture), 1);
    let id = back.join()?;
    both_talk((&mut phone, &p), (&mut back.client, &id))?;
    both_talk((&mut alice, &a), (&mut back.client, &id))?;
    for (client, chat) in [(&alice, &a), (&phone, &p)] {
        let mut lines = lines(client, chat)?;
        lines.retain(|line| line.ends_with(LINE));
        assert_eq!(lines.len(), 1);
    }
    Ok(())
}

/// The server has the commit, and it refuses the second append for good.
fn refused_after_a_lost_reply(
    fixture: &Fixture,
    (member, id): (&mut Client, &str),
    back: &mut Back,
) -> Result<()> {
    lose_replies(fixture, member);
    assert!(member.return_pending(id)?);
    member.refuse_next_append(Code::Invalid);
    member.sync()?;
    assert!(!member.return_pending(id)?);
    shows_one_return(member, id)?;
    assert_eq!(answers(fixture), 1);
    let new = back.join()?;
    both_talk((member, id), (&mut back.client, &new))
}

#[test]
fn a_refusal_after_a_lost_reply_keeps_a_group() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut bob, carol: lost, ids, .. } = four(&fixture)?;
    let mut back = ask_back(&fixture, &lost, &ids[2], "new")?;
    refused_after_a_lost_reply(&fixture, (&mut bob, &ids[1]), &mut back)
}

#[test]
fn a_refusal_after_a_lost_reply_keeps_a_direct_chat() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    let mut back = ask_back(&fixture, &alice, &a, "new")?;
    refused_after_a_lost_reply(&fixture, (&mut bob, &b), &mut back)
}

#[test]
fn a_kept_answer_goes_when_its_person_is_removed() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol: lost, ids, .. } =
        four(&fixture)?;
    let who = own_id(&lost, &ids[2])?;
    ask_back(&fixture, &lost, &ids[2], "new")?;
    // the commit goes, and the answer waits in the outbox
    fixture.shared.appends.lock().unwrap().clear();
    fixture.fault(Fault::RejectPlainAppends);
    let _ = bob.sync();
    shows_one_return(&bob, &ids[1])?;
    fixture.fault(Fault::None);
    // she reads the return, and then changes the tokens
    sync_all(&mut [&mut alice])?;
    alice.remove_member(ids[0].clone(), &who)?;
    sync_all(&mut [&mut alice])?;
    // bob reads the removal before he can send
    fixture.fault(Fault::RejectPlainAppends);
    let _ = bob.sync();
    assert_eq!(role(&bob, &ids[1], &who)?, None);
    fixture.fault(Fault::None);
    sync_all(&mut [&mut bob, &mut alice])?;
    assert_eq!(answers(&fixture), 0);
    both_talk((&mut bob, &ids[1]), (&mut alice, &ids[0]))
}

#[test]
fn a_return_that_waits_for_a_token_makes_no_polls() -> Result<()> {
    wait(0);
    let fixture = Fixture::new()?;
    let (alice, mut bob, a, b) = fixture.pair()?;
    ask_back(&fixture, &alice, &a, "new")?;
    fixture.fault(Fault::RejectPlainAppends);
    bob.sync()?;
    assert!(bob.return_pending(&b)?);
    // the new token comes in the log, and that is news
    assert!(!bob.watch_plan()?.polled);
    Ok(())
}

#[test]
fn two_lost_persons_come_back_one_after_the_other() -> Result<()> {
    wait(60);
    let fixture = Fixture::new()?;
    let Four { mut alice, mut bob, carol, dave, ids } = four(&fixture)?;
    let mut one = ask_back(&fixture, &carol, &ids[2], "new")?;
    let mut two = ask_back(&fixture, &dave, &ids[3], "new 2")?;
    sync_all(&mut [&mut alice, &mut bob])?;
    assert_eq!(bob.kept_returns(&ids[1])?.len(), 2);
    Client::advance_clock(60);
    // both requests are due at both members now
    alice.sync()?;
    assert_eq!(answers(&fixture), 1);
    for _ in 0..2 {
        bob.sync()?;
        alice.sync()?;
    }
    // nobody takes the second one in the pass of the first commit
    assert_eq!(answers(&fixture), 1);
    assert_eq!(alice.kept_returns(&ids[0])?.len(), 1);
    assert_eq!(bob.kept_returns(&ids[1])?.len(), 1);
    assert!(bob.watch_plan()?.polled);
    Client::advance_clock(60);
    bob.sync()?;
    assert_eq!(answers(&fixture), 2);
    let ones = one.join()?;
    let twos = two.join()?;
    both_talk((&mut one.client, &ones), (&mut two.client, &twos))
}
