//! Records of an own device and device lines, on a hand-made chat.

use super::receive;
use crate::chat_crypto::group_tests::{self as trio, Trio};
use crate::chat_crypto::tests::{self as direct, Pair};
use crate::client::gateway::Gateway;
use crate::client::state::*;
use crate::client::{names, ConnectionInfo, Delivery};
use crate::group::{GroupKind, MemberId};
use crate::vault::Vault;
use anyhow::Result;
use im_wire::{Blob, Fixed, Record, Token};

fn state(chat: Chat) -> State {
    State {
        gateways: vec![{
            let mut gateway = Gateway::new(
                0,
                ConnectionInfo {
                    endpoint: "test".into(),
                    pin: Fixed([0; 32]),
                },
            );
            gateway.enrollment = Some(Fixed([0; 32]));
            gateway
        }],
        chats: vec![chat],
        outbox: Vec::new(),
        last_chat: None,
        code_warning: true,
        returning: Vec::new(),
        replaced_at: None,
        kept: Vec::new(),
        own: None,
    }
}

fn record(seq: u64, bytes: Vec<u8>) -> Record {
    Record {
        seq,
        stored_at: 100 + seq,
        payload: Some(Blob::new(bytes).unwrap()),
        digest: Fixed([0; 32]),
    }
}

fn feed(
    vault: &mut Vault,
    state: &mut State,
    seq: u64,
    bytes: Vec<u8>,
) -> Result<()> {
    vault.transaction(|conn| receive(conn, state, 0, &record(seq, bytes)))
}

fn app(app: &App) -> Vec<u8> {
    serde_json::to_vec(app).unwrap()
}

fn hello(id: u8, text: &str) -> App {
    App::Text {
        version: 1,
        message_id: Fixed([id; 32]),
        text: text.into(),
        timestamp: 7,
        chain: None,
    }
}

/// The chat of the first person of a direct pair, with its device.
fn direct_chat(pair: &Pair) -> Chat {
    let mut chat =
        Chat::new(MemberId(pair.a_key.clone()), Stage::Ready, 0).unwrap();
    chat.group = Some(pair.gid.clone());
    chat.peer = Some(MemberId(pair.b_key.clone()));
    chat.creator = Some(MemberId(pair.a_key.clone()));
    chat
}

/// The chat of the first person of a group, which has a device.
fn group_chat(t: &mut Trio) -> Result<Chat> {
    let gid = t.gid.clone();
    let mut chat = Chat::new(t.a.id.clone(), Stage::Ready, 0)?;
    chat.kind = GroupKind::Group;
    chat.group_state = Some(
        t.a.vault
            .transaction(|conn| crate::chat_crypto::state(conn, &gid))?,
    );
    chat.group = Some(gid);
    Ok(chat)
}

fn last_event(chat: &Chat) -> Option<GroupEvent> {
    chat.messages.last().and_then(|message| message.event.clone())
}

#[test]
fn a_direct_text_from_an_own_device_shows_as_own() -> Result<()> {
    let mut p = direct::pair()?;
    let (mut a2, _) =
        direct::device_of(&mut p.a, &p.a_key, &p.a_key, &p.b_key, &p.gid)?;
    let mut st = state(direct_chat(&p));
    let bytes = app(&hello(1, "from a2"));
    let sealed = direct::text(&mut a2.vault, &p.gid, &a2.key, &bytes)?;
    feed(&mut p.a, &mut st, 3, sealed)?;
    let message = &st.chats[0].messages[0];
    assert!(message.outgoing);
    assert_eq!(message.text, "from a2");
    assert_eq!(message.delivery, Delivery::ServerAccepted);
    assert!(message.sender.is_none());
    // No receipt: the device that wrote the text knows it.
    assert!(st.outbox.is_empty());
    Ok(())
}

#[test]
fn a_group_text_from_an_own_device_shows_as_own() -> Result<()> {
    let mut t = trio::trio()?;
    let (mut a2, _) = trio::device_of(&mut t.a, &t.gid)?;
    let mut st = state(group_chat(&mut t)?);
    let sealed = trio::text(&mut a2, &t.gid, &app(&hello(1, "g")))?;
    feed(&mut t.a.vault, &mut st, 3, sealed)?;
    let message = &st.chats[0].messages[0];
    assert!(message.outgoing);
    assert_eq!(message.delivery, Delivery::ServerAccepted);
    assert!(message.sender.is_none());
    // A text of the peer still has its sender.
    let sealed = trio::text(&mut t.b, &t.gid, &app(&hello(2, "b")))?;
    feed(&mut t.a.vault, &mut st, 4, sealed)?;
    let message = &st.chats[0].messages[1];
    assert!(!message.outgoing);
    assert_eq!(message.sender.as_ref(), Some(&t.b.id));
    Ok(())
}

#[test]
fn a_receipt_from_an_own_device_is_not_a_delivery() -> Result<()> {
    let mut p = direct::pair()?;
    let (mut a2, _) =
        direct::device_of(&mut p.a, &p.a_key, &p.a_key, &p.b_key, &p.gid)?;
    let mut st = state(direct_chat(&p));
    let id: Token = Fixed([1; 32]);
    let own = History {
        id: id.encode(),
        outgoing: true,
        text: "hi".into(),
        timestamp: 7,
        delivery: Delivery::ServerAccepted,
        sender: None,
        seq: Some(2),
        record_token: None,
        deleted: false,
        event: None,
    };
    st.chats[0].messages.push(own);
    let receipt = App::Receipt { version: 1, acknowledged: id.clone() };
    let sealed =
        direct::text(&mut a2.vault, &p.gid, &a2.key, &app(&receipt))?;
    feed(&mut p.a, &mut st, 3, sealed)?;
    let first = &st.chats[0].messages[0];
    assert_eq!(first.delivery, Delivery::ServerAccepted);
    // A receipt of the peer marks the text as now.
    let sealed = direct::text(&mut p.b, &p.gid, &p.b_key, &app(&receipt))?;
    feed(&mut p.a, &mut st, 4, sealed)?;
    assert_eq!(st.chats[0].messages[0].delivery, Delivery::PeerReceived);
    Ok(())
}

#[test]
fn a_delete_from_an_own_device_is_an_own_delete() -> Result<()> {
    let mut p = direct::pair()?;
    let (mut a2, _) =
        direct::device_of(&mut p.a, &p.a_key, &p.a_key, &p.b_key, &p.gid)?;
    let mut st = state(direct_chat(&p));
    let sealed = direct::text(
        &mut a2.vault,
        &p.gid,
        &a2.key,
        &app(&hello(1, "gone")),
    )?;
    feed(&mut p.a, &mut st, 3, sealed)?;
    let delete = App::Delete {
        version: 1,
        message_id: Fixed([1; 32]),
        seq: None,
        chain: None,
    };
    let sealed =
        direct::text(&mut a2.vault, &p.gid, &a2.key, &app(&delete))?;
    feed(&mut p.a, &mut st, 4, sealed)?;
    assert!(st.chats[0].messages[0].deleted);
    Ok(())
}

#[test]
fn a_new_device_of_the_peer_gives_a_line_in_a_direct_chat() -> Result<()> {
    let mut p = direct::pair()?;
    let (_b2, commit) =
        direct::device_of(&mut p.b, &p.b_key, &p.b_key, &p.a_key, &p.gid)?;
    let mut st = state(direct_chat(&p));
    let peer = MemberId(p.b_key.clone());
    assert_eq!(st.chats[0].devices_of(&peer), 1);
    feed(&mut p.a, &mut st, 3, commit)?;
    let chat = &st.chats[0];
    let event = last_event(chat).expect("a line");
    assert_eq!(
        event,
        GroupEvent::Device { root: peer.clone(), added: true }
    );
    assert!(names::event_line(chat, &event).ends_with("has a new device"));
    // Info shows the number of devices.
    assert_eq!(chat.devices_of(&peer), 2);
    assert_eq!(chat.devices_of(&chat.own), 1);
    Ok(())
}

#[test]
fn a_new_device_of_a_member_gives_a_line_in_a_group() -> Result<()> {
    let mut t = trio::trio()?;
    let (_b2, commit) = trio::device_of(&mut t.b, &t.gid)?;
    let mut st = state(group_chat(&mut t)?);
    feed(&mut t.a.vault, &mut st, 3, commit)?;
    let chat = &st.chats[0];
    let event = last_event(chat).expect("a line");
    assert_eq!(
        event,
        GroupEvent::Device { root: t.b.id.clone(), added: true }
    );
    assert_eq!(chat.devices_of(&t.b.id), 2);
    assert_eq!(chat.devices_of(&t.c.id), 1);
    Ok(())
}

#[test]
fn device_lines_name_the_person() {
    let chat =
        Chat::new(MemberId(Fixed([1; 32])), Stage::Ready, 0).unwrap();
    let line = |root: &MemberId, added| {
        let event = GroupEvent::Device { root: root.clone(), added };
        names::event_line(&chat, &event)
    };
    assert_eq!(line(&chat.own, true), "you have a new device");
    assert_eq!(line(&chat.own, false), "you removed a device");
    let other = MemberId(Fixed([2; 32]));
    let name = names::shown(&chat, &other);
    assert_eq!(line(&other, true), format!("{name} has a new device"));
    assert_eq!(line(&other, false), format!("{name} removed a device"));
}

#[test]
fn a_device_line_of_a_direct_chat_uses_the_chat_name() {
    let mut chat =
        Chat::new(MemberId(Fixed([1; 32])), Stage::Ready, 0).unwrap();
    let peer = MemberId(Fixed([2; 32]));
    chat.peer = Some(peer.clone());
    let event = GroupEvent::Device { root: peer, added: true };
    assert_eq!(
        names::event_line(&chat, &event),
        "peer 02020202 has a new device"
    );
    chat.label = Some("bob".into());
    assert_eq!(names::event_line(&chat, &event), "bob has a new device");
}

#[test]
fn an_own_commit_that_adds_a_device_counts_it() -> Result<()> {
    let mut p = direct::pair()?;
    let (_a2, package) =
        direct::device_package(
            Some(&p.a.transaction(|conn| {
                Ok(direct::signer_of(conn, &p.a_key))
            })?),
            &p.gid,
        )?;
    let (commit, _welcome) = p.a.transaction(|conn| {
        let signer = direct::signer_of(conn, &p.a_key);
        crate::chat_crypto::change_devices(
            conn,
            &p.gid,
            &signer,
            &p.a_key,
            &p.b_key,
            &[package],
            &[],
        )
    })?;
    let mut chat = direct_chat(&p);
    chat.own_records.push(3);
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit)?,
        seq: Some(3),
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: None,
        returned: None,
        title: None,
    });
    let mut st = state(chat);
    feed(&mut p.a, &mut st, 3, vec![1])?;
    let chat = &st.chats[0];
    assert_eq!(chat.devices_of(&chat.own), 2);
    Ok(())
}

#[test]
fn a_joiner_counts_the_devices_that_exist() -> Result<()> {
    use crate::chat_crypto::{commit, key_package, Plan};
    use crate::group::new_identity;
    let mut t = trio::trio()?;
    let (_b2, bc) = trio::device_of(&mut t.b, &t.gid)?;
    t.a.vault.transaction(|conn| {
        crate::chat_crypto::open_group(conn, &t.gid, &bc, true)
    })?;
    let home = tempfile::tempdir()?;
    let mut d = Vault::create(&home.path().join("d"), b"synthetic pw 4")?;
    let (package, d_id) = d.transaction(|conn| {
        let (signer, credential, id) = new_identity(conn)?;
        let none = openmls::prelude::Extensions::empty();
        Ok((key_package(conn, &signer, credential, none)?, id))
    })?;
    let gid = t.gid.clone();
    let a_id = t.a.id.clone();
    let welcome = t.a.vault.transaction(|conn| {
        let signer = crate::group::load_signer(conn, &a_id)?;
        let mut next = crate::chat_crypto::state(conn, &gid)?;
        next.roles.insert(d_id.clone(), crate::group::Role::Member);
        next.invites[0].uses_left -= 1;
        let plan = Plan {
            adds: vec![package],
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: Some(next),
            own_name: None,
        };
        let made = commit(conn, &gid, &signer, plan, usize::MAX)?;
        crate::chat_crypto::merge_pending(conn, &gid)?;
        Ok(made.welcome.expect("welcome"))
    })?;
    let mut data = b"IMW2".to_vec();
    data.extend_from_slice(&3u64.to_be_bytes());
    data.extend_from_slice(&[0; 32]);
    data.extend_from_slice(&welcome);
    let mut chat = Chat::new(d_id.clone(), Stage::Ready, 0)?;
    let expected: Token = Fixed(gid.as_slice().try_into()?);
    let joined = d.transaction(|conn| {
        crate::client::group::join_from_welcome(
            conn,
            &mut chat,
            &data,
            Some(&expected),
            &[],
            (&d_id, &d_id),
        )
    })?;
    assert!(joined.is_some());
    assert_eq!(chat.devices_of(&t.b.id), 2);
    assert_eq!(chat.devices_of(&t.c.id), 1);
    Ok(())
}

/// The person of `a` comes back by a commit of the leaf `helper`.
fn return_of_a(
    a: &mut Vault,
    a_key: &Token,
    b: &mut Vault,
    helper: &Token,
    gid: &[u8],
) -> Result<Vec<u8>> {
    use crate::group::device::{sign_numbered, LinkKind, Numbered};
    let root = a.transaction(|conn| Ok(direct::signer_of(conn, a_key)))?;
    let numbered = Numbered { number: 1, kind: LinkKind::Return };
    let (_, package) = direct::device_package_with(|id| {
        sign_numbered(&root, gid, id, numbered).map(Some)
    })?;
    b.transaction(|conn| {
        let signer = direct::signer_of(conn, helper);
        let made = crate::chat_crypto::bring_back(
            conn,
            gid,
            &signer,
            package,
            usize::MAX,
        )?;
        Ok(made.commit)
    })
}

/// Stages a rekey of the own leaf as the pending commit, which the log
/// has at `seq`.
fn stage_own(
    vault: &mut Vault,
    chat: &mut Chat,
    key: &Token,
    seq: u64,
) -> Result<Vec<u8>> {
    let gid = chat.group.clone().unwrap();
    let commit = vault.transaction(|conn| {
        let signer = direct::signer_of(conn, key);
        let made = crate::chat_crypto::rekey_leaf(
            conn, &gid, &signer, &signer, None,
        )?;
        Ok(made.0)
    })?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit.clone())?,
        seq: Some(seq),
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: None,
        returned: None,
        title: None,
    });
    chat.note_own_record(seq);
    Ok(commit)
}

/// The old leaf skips the return, and its own commit that lost the
/// epoch does not merge when its record comes.
fn skips_the_return(
    vault: &mut Vault,
    chat: Chat,
    commits: [Vec<u8>; 2],
) -> Result<State> {
    let gid = chat.group.clone().unwrap();
    let mut st = state(chat);
    let look = |vault: &mut Vault| {
        vault.transaction(|conn| {
            let waits = crate::chat_crypto::pending_commit(conn, &gid)?;
            Ok((crate::chat_crypto::epoch(conn, &gid)?, waits))
        })
    };
    let (epoch, waits) = look(vault)?;
    assert!(waits);
    let [back, own] = commits;
    feed(vault, &mut st, 3, back)?;
    assert!(st.chats[0].pending_commit.is_none());
    assert_eq!(look(vault)?, (epoch, false));
    feed(vault, &mut st, 4, own)?;
    assert_eq!(look(vault)?, (epoch, false));
    let chat = &st.chats[0];
    assert!(chat.lost && chat.replaced);
    assert!(chat.messages.iter().next().is_none());
    Ok(st)
}

#[test]
fn a_return_drops_the_own_commit_in_a_direct_chat() -> Result<()> {
    let mut p = direct::pair()?;
    let (a_key, b_key, gid) =
        (p.a_key.clone(), p.b_key.clone(), p.gid.clone());
    // the own rekey needs the device capability
    let (_a2, commit) =
        direct::device_of(&mut p.a, &a_key, &a_key, &b_key, &gid)?;
    p.b.transaction(|conn| {
        crate::chat_crypto::open(
            conn, &gid, &b_key, &a_key, &a_key, &commit,
        )
    })?;
    let back = return_of_a(&mut p.a, &a_key, &mut p.b, &b_key, &gid)?;
    let mut chat = direct_chat(&p);
    let own = stage_own(&mut p.a, &mut chat, &a_key, 4)?;
    skips_the_return(&mut p.a, chat, [back, own])?;
    Ok(())
}

#[test]
fn a_return_drops_the_own_commit_in_a_group() -> Result<()> {
    for departing in [false, true] {
        let mut t = trio::trio()?;
        let gid = t.gid.clone();
        let (a_key, b_key) = (t.a.id.0.clone(), t.b.id.0.clone());
        let (_a2, commit) = trio::device_of(&mut t.a, &gid)?;
        t.b.vault.transaction(|conn| {
            crate::chat_crypto::open_group(conn, &gid, &commit, true)
        })?;
        let back = return_of_a(
            &mut t.a.vault,
            &a_key,
            &mut t.b.vault,
            &b_key,
            &gid,
        )?;
        let mut chat = group_chat(&mut t)?;
        chat.departing = departing;
        let own = stage_own(&mut t.a.vault, &mut chat, &a_key, 4)?;
        let st = skips_the_return(&mut t.a.vault, chat, [back, own])?;
        // a departing chat is at its end, and `depart` deletes it
        let closed = matches!(st.chats[0].stage, Stage::Closed);
        assert_eq!(closed, departing);
    }
    Ok(())
}

#[test]
fn an_own_commit_with_a_lost_reply_merges_one_time() -> Result<()> {
    let mut p = direct::pair()?;
    let mut chat = direct_chat(&p);
    let (_a2, package) =
        direct::device_package(
            Some(&p.a.transaction(|conn| {
                Ok(direct::signer_of(conn, &p.a_key))
            })?),
            &p.gid,
        )?;
    let commit = p.a.transaction(|conn| {
        let signer = direct::signer_of(conn, &p.a_key);
        let made = crate::chat_crypto::change_devices(
            conn,
            &p.gid,
            &signer,
            &p.a_key,
            &p.b_key,
            &[package],
            &[],
        )?;
        Ok(made.0)
    })?;
    chat.pending_commit = Some(PendingCommit {
        commit: Blob::new(commit.clone())?,
        seq: None,
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: Some(Vec::new()),
        device: None,
        rekey: None,
        returned: None,
        title: None,
    });
    let mut st = state(chat);
    // another record is not the pending commit
    let mut other = commit.clone();
    *other.last_mut().unwrap() ^= 1;
    feed(&mut p.a, &mut st, 3, other)?;
    assert!(st.chats[0].pending_commit.is_some());
    let gid = p.gid.clone();
    let waits = |vault: &mut Vault| {
        vault.transaction(|conn| {
            crate::chat_crypto::pending_commit(conn, &gid)
        })
    };
    assert!(waits(&mut p.a)?);
    feed(&mut p.a, &mut st, 4, commit.clone())?;
    assert!(st.chats[0].pending_commit.is_none());
    assert!(!waits(&mut p.a)?);
    // a second copy, and one with a number that is known by now
    st.chats[0].own_records.push(6);
    for seq in [5, 6] {
        feed(&mut p.a, &mut st, seq, commit.clone())?;
    }
    assert_eq!(st.chats[0].devices_of(&st.chats[0].own), 2);
    assert!(st.chats[0].pending_commit.is_none());
    Ok(())
}
