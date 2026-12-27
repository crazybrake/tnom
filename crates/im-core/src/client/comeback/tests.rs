//! The steps after a return, and the keys of the requests.

use super::*;
use crate::vault::Vault;

const GID: [u8; 32] = [5; 32];

pub(in crate::client) fn id(byte: u8) -> MemberId {
    MemberId(Fixed([byte; 32]))
}

pub(in crate::client) fn gid() -> Blob {
    Blob::new(GID.to_vec()).unwrap()
}

fn log() -> LogRef {
    let token = |byte| Fixed([byte; 32]);
    LogRef { log: token(1), read: token(2), write: token(3) }
}

fn ask(leaf: u8, at: u64) -> Ask {
    Ask {
        leaf: id(leaf),
        at,
        seq: Some(1),
        request: None,
        over: false,
        package: None,
    }
}

/// A joined group chat of root 1 with one request of the time 0.
pub(in crate::client) fn joined(root: &MemberId) -> State {
    let mut state = crate::client::transfer::tests::primary_state(root);
    let mut chat = Chat::new(root.clone(), Stage::Ready, 0).unwrap();
    chat.group = Some(GID.to_vec());
    chat.log = Some(log());
    chat.manage = Some(Fixed([4; 32]));
    chat.leaf = Some(id(10));
    chat.link_number = 1;
    state.chats.push(chat);
    state.returning.push(Returning {
        gid: gid(),
        kind: GroupKind::Direct,
        root: root.clone(),
        gateway: 0,
        log: log(),
        manage: None,
        peer: None,
        creator: None,
        number: 1,
        asks: vec![ask(10, 0)],
        state: ReturnState::Waiting,
        cursor: 0,
        joined: true,
        own_name: None,
        rotate: false,
        unopened: Some(0),
        epoch: 0,
        answer: 0,
        maker: None,
        known: Vec::new(),
        spare: None,
    });
    state
}

/// The return of a group that only the maker of the welcome wrote in.
pub(in crate::client) fn unproved_return(gid: &[u8]) -> Vec<Returning> {
    let mut all = joined(&id(1)).returning;
    all[0].gid = Blob::new(gid.to_vec()).unwrap();
    all[0].maker = Some(id(2));
    all
}

fn next(state: &State, now: u64) -> Next {
    next_step(state, &gid(), now).unwrap()
}

#[test]
fn no_step_that_fails_keeps_the_return() {
    // a rekey that never merges
    let mut state = joined(&id(1));
    state.returning[0].number = 7;
    assert!(matches!(next(&state, 9), Next::Rekey(_)));
    assert_eq!(next(&state, ASK_LIFE), Next::End);
    // a name that never goes out
    let mut state = joined(&id(1));
    state.returning[0].own_name = Some("Alice".to_owned());
    assert_eq!(next(&state, 9), Next::Named);
    assert_eq!(next(&state, ASK_LIFE), Next::End);
    // a commit that waits for the server
    let mut state = joined(&id(1));
    state.chats[0].writable = false;
    state.chats[0].kind = GroupKind::Group;
    state.returning[0].number = 7;
    assert_eq!(next(&state, 9), Next::Wait);
    assert_eq!(next(&state, ASK_LIFE), Next::End);
}

#[test]
fn new_tokens_wait_longer_than_the_requests() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    let mut state = joined(&id(1));
    let one = &mut state.returning[0];
    one.rotate = true;
    one.maker = Some(id(2));
    one.number = 7;
    one.own_name = Some("Alice".to_owned());
    assert_eq!(next(&state, ASK_LIFE), Next::Shorten);
    vault.transaction(|conn| {
        settle(conn, &mut state, &gid(), ASK_LIFE).map(|_| ())
    })?;
    assert_eq!(next(&state, ASK_LIFE), Next::Wait);
    assert!(state.returning[0].asks.is_empty());
    // a third person wrote
    assert!(!state.returning[0].proves(&id(1)));
    assert!(!state.returning[0].proves(&id(2)));
    assert!(state.returning[0].proves(&id(3)));
    state.returning[0].known = vec![id(4)];
    assert!(!state.returning[0].proves(&id(3)));
    state.returning[0].maker = None;
    assert_eq!(next(&state, ASK_LIFE), Next::Rotate);
    Ok(())
}

#[test]
fn a_quiet_return_and_a_replaced_chat_have_their_step() {
    let mut state = joined(&id(1));
    assert_eq!(next(&state, 9), Next::Wait);
    state.returning[0].unopened = None;
    assert_eq!(next(&state, 9), Next::End);
    state.returning[0].number = 7;
    state.returning[0].rotate = true;
    state.chats[0].replaced = true;
    assert_eq!(next(&state, 9), Next::End);
}

#[test]
fn a_manager_with_no_proof_keeps_the_return() {
    // the maker of a false group can claim to be a manager too
    let mut state = joined(&id(1));
    let one = &mut state.returning[0];
    one.maker = Some(id(2));
    one.unopened = None;
    for now in [9, ASK_LIFE] {
        assert!(matches!(next(&state, now), Next::Wait | Next::Shorten));
    }
    state.returning[0].maker = None;
    assert_eq!(next(&state, 9), Next::End);
    state.returning[0].maker = Some(id(2));
    state.chats[0].manage = None;
    assert_eq!(next(&state, 9), Next::End);
    // the group is false, and the person manages the real one
    state.returning[0].manage = Some(Fixed([4; 32]));
    state.returning[0].rotate = true;
    assert_eq!(next(&state, 9), Next::Wait);
    assert_eq!(next(&state, ASK_LIFE), Next::Shorten);
    state.returning[0].asks.clear();
    assert_eq!(next(&state, ASK_LIFE), Next::Wait);
    // the group is the real one, and the person manages it no more
    state.returning[0].maker = None;
    assert_eq!(next(&state, ASK_LIFE), Next::End);
    state.returning[0].asks = vec![ask(10, 0)];
    assert_eq!(next(&state, 9), Next::End);
}

#[test]
fn a_leave_waits_for_a_request_that_is_not_over() {
    let mut state = joined(&id(1));
    let waits = |state: &State, now| holds_leave(state, 0, now);
    assert!(!waits(&state, 9), "the group is the real one");
    state.returning[0].maker = Some(id(2));
    assert!(waits(&state, 9));
    assert!(!waits(&state, ASK_LIFE));
    state.chats[0].stage = Stage::Closed;
    assert!(!waits(&state, 9), "the leaf is gone");
    state.chats[0].stage = Stage::Ready;
    state.returning[0].joined = false;
    state.chats[0].lost = true;
    for (at, stays) in [
        (ReturnState::Waiting, true),
        (ReturnState::NeedsInvitation, true),
        (ReturnState::Gone, false),
    ] {
        state.returning[0].state = at;
        assert_eq!(waits(&state, 9), stays);
        assert!(!waits(&state, ASK_LIFE));
    }
    state.returning[0].state = ReturnState::Waiting;
    state.returning[0].asks.clear();
    assert!(!waits(&state, 9), "no request");
}

#[test]
fn new_tokens_that_wait_keep_the_return_and_its_spare() {
    let mut state = joined(&id(1));
    state.returning[0].unopened = None;
    crate::client::direct_tokens::set_new(&mut state.chats[0]).unwrap();
    assert_eq!(next(&state, 9), Next::Wait);
    assert_eq!(next(&state, ASK_LIFE), Next::Shorten);
    state.returning[0].asks.clear();
    assert_eq!(next(&state, ASK_LIFE), Next::Wait);
    state.chats[0].rotation = None;
    assert_eq!(next(&state, ASK_LIFE), Next::End);
}

#[test]
fn a_new_request_ends_the_ones_that_are_over() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    vault.transaction(|conn| {
        let (_, _, root) = new_identity(conn)?;
        let mut state = joined(&root);
        state.chats.clear();
        state.returning[0].asks.clear();
        for day in [0, 8, 16] {
            make_ask(conn, &mut state, &gid(), day * DAY)?;
            if day == 8 {
                assert_eq!(state.returning[0].asks.len(), 2);
            }
            if day == 0 {
                let first = &state.returning[0].asks[0];
                assert!(load_signer(conn, &first.leaf).is_ok());
                state.returning[0].known = vec![first.leaf.clone()];
            }
        }
        let one = &state.returning[0];
        assert_eq!(one.asks.len(), 2);
        assert_eq!(one.asks[0].at, 8 * DAY);
        assert!(load_signer(conn, &one.known[0]).is_err());
        for ask in &one.asks {
            assert!(load_signer(conn, &ask.leaf).is_ok());
            let package = ask.package.as_ref().unwrap();
            assert!(chat_crypto::package_keys(conn, package)?.is_some());
        }
        Ok(())
    })
}

#[test]
fn a_copy_of_the_keys_takes_the_newest_tokens() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    vault.transaction(|conn| {
        let (_, _, root) = new_identity(conn)?;
        let mut state = joined(&root);
        state.chats[0].lost = true;
        let one = &mut state.returning[0];
        one.joined = false;
        one.manage = Some(Fixed([4; 32]));
        let tokens = |state: &State| -> Result<_> {
            let mut copy = KeyCopy::of(conn, state)?;
            let chat = copy.chats.remove(0);
            Ok((chat.log.write, chat.manage))
        };
        let old = (Fixed([3; 32]), Some(Fixed([4; 32])));
        assert!(tokens(&state)? == old);
        let spare =
            Tokens { write: Fixed([8; 32]), manage: None, older: false };
        state.returning[0].spare = Some(spare);
        let new = (Fixed([8; 32]), Some(Fixed([4; 32])));
        assert!(tokens(&state)? == new);
        Ok(())
    })
}

#[test]
fn a_copy_of_an_unproved_group_keeps_the_manage_token() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    vault.transaction(|conn| {
        let (_, _, root) = new_identity(conn)?;
        let mut state = joined(&root);
        state.chats[0].kind = GroupKind::Group;
        let LogRef { log, read, .. } = log();
        let group = GroupState::group(log, read, "Team", id(2))?;
        state.chats[0].group_state = Some(group);
        state.chats[0].manage = None;
        state.returning[0].kind = GroupKind::Group;
        state.returning[0].manage = Some(Fixed([4; 32]));
        state.returning[0].maker = Some(id(2));
        let manage = |state: &State| -> Result<_> {
            Ok(KeyCopy::of(conn, state)?.chats.remove(0).manage)
        };
        assert!(manage(&state)? == Some(Fixed([4; 32])));
        // the one of the chat goes first
        state.chats[0].manage = Some(Fixed([5; 32]));
        assert!(manage(&state)? == Some(Fixed([5; 32])));
        // a proved group knows whether the person is a manager
        state.chats[0].manage = None;
        state.returning[0].maker = None;
        assert!(manage(&state)?.is_none());
        Ok(())
    })
}

fn record(seq: u64, payload: &[u8]) -> Record {
    Record {
        seq,
        stored_at: 0,
        digest: Fixed([0; 32]),
        payload: Some(Blob::new(payload.to_vec()).unwrap()),
    }
}

#[test]
fn a_chat_that_waits_again_keeps_the_newest_tokens() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    vault.transaction(|conn| {
        let (signer, credential, root) = new_identity(conn)?;
        let LogRef { log, read, write } = log();
        let group = GroupState::direct(log, read, write);
        let made =
            chat_crypto::create_group(conn, &signer, credential, &group)?;
        let mut state = joined(&root);
        state.chats[0].group = Some(made.clone());
        let new: (Token, Token) = (Fixed([8; 32]), Fixed([9; 32]));
        state.chats[0].log.as_mut().unwrap().write = new.0.clone();
        state.chats[0].manage = Some(new.1.clone());
        let one = &mut state.returning[0];
        one.gid = Blob::new(made)?;
        one.answer = 3;
        // junk of a member is no sign of a false group
        let bad = anyhow!("invalid");
        for seq in 4..9 {
            let junk = record(seq, b"junk");
            assert!(!judge(conn, &mut state, 0, &junk, Err(&bad))?);
        }
        // another own request took the leaf
        let own = anyhow::Error::from(ReplacedByReturn(id(10)));
        let commit = record(9, b"commit");
        assert!(judge(conn, &mut state, 0, &commit, Err(&own))?);
        let one = &state.returning[0];
        assert!(!one.joined && one.cursor == 3);
        // a false group can hold that commit too
        let spare = one.spare.as_ref().map(|spare| &spare.write);
        assert!(spare == Some(&Fixed([3; 32])));
        assert!(one.log.write == new.0);
        assert!(one.manage.as_ref() == Some(&new.1));
        assert!(state.chats[0].lost && !state.chats[0].replaced);
        // a late copy of the commit does not end the return
        assert!(judge(conn, &mut state, 0, &commit, Err(&own))?);
        assert_eq!(state.returning.len(), 1);
        // a new copy of the keys takes the newest ones
        let copy = KeyCopy::of(conn, &state)?;
        assert!(copy.chats[0].log.write == new.0);
        // the return of another device ends it, in the same change
        state.returning[0].joined = true;
        state.chats[0].leaf = Some(root.clone());
        state.returning[0].asks[0].leaf = root.clone();
        crate::client::transfer::replaced(conn, &mut state, 0)?;
        assert!(state.returning.is_empty() && state.chats[0].replaced);
        assert!(load_signer(conn, &root).is_ok());
        Ok(())
    })
}

#[test]
fn only_a_record_of_a_known_epoch_counts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vault =
        Vault::create(&dir.path().join("a"), b"long enough password")?;
    vault.transaction(|conn| {
        let (signer, credential, root) = new_identity(conn)?;
        let LogRef { log, read, .. } = log();
        let group = GroupState::group(log, read, "Team", root)?;
        let gid =
            chat_crypto::create_group(conn, &signer, credential, &group)?;
        let plan = chat_crypto::Plan {
            adds: Vec::new(),
            removes: Vec::new(),
            remove_leaves: Vec::new(),
            state: None,
            own_name: Some(Some("Alice".to_owned())),
        };
        let made =
            chat_crypto::commit(conn, &gid, &signer, plan, usize::MAX)?;
        let commit = made.commit;
        let counts = |gid: &[u8], from, bytes: &[u8]| {
            chat_crypto::can_open(conn, gid, from, bytes)
        };
        assert!(counts(&gid, 0, &commit)?);
        assert!(!counts(&gid, 1, &commit)?, "before the join");
        assert!(!counts(&GID, 0, &commit)?, "of another group");
        assert!(!counts(&gid, 0, b"junk")?);
        chat_crypto::merge_pending(conn, &gid)?;
        assert!(!counts(&gid, 0, &commit)?, "its epoch is over");
        Ok(())
    })
}

#[test]
fn a_closed_chat_ends_its_return() {
    let mut state = joined(&id(1));
    let one = &mut state.returning[0];
    one.maker = Some(id(2));
    one.manage = Some(Fixed([4; 32]));
    assert_ne!(next(&state, 9), Next::End);
    state.chats[0].stage = Stage::Closed;
    assert_eq!(next(&state, 9), Next::End);
}
