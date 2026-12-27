use super::*;
use crate::group::LogRef;

fn member(byte: u8) -> MemberId {
    MemberId(Fixed([byte; 32]))
}

fn ask(root: u8, late: &[u8]) -> ReturnAsk {
    ReturnAsk {
        request: Request {
            package: Blob::new(vec![1]).unwrap(),
            leaf: member(100 + root),
            root: member(root),
            number: 1,
        },
        due_at: 0,
        asked_at: 0,
        late: late.iter().copied().map(member).collect(),
    }
}

/// A direct chat of person 0 with person 1, with these requests.
fn chat(returns: Vec<ReturnAsk>) -> Chat {
    let mut chat = Chat::new(member(0), Stage::Ready, 0).unwrap();
    chat.group = Some(vec![3; 32]);
    chat.peer = Some(member(1));
    chat.log = Some(LogRef {
        log: Fixed([1; 32]),
        read: Fixed([2; 32]),
        write: Fixed([4; 32]),
    });
    chat.returns = returns;
    chat
}

fn pending(root: Option<u8>) -> PendingCommit {
    PendingCommit {
        commit: Blob::new(vec![1]).unwrap(),
        seq: None,
        welcome: None,
        replies: Vec::new(),
        access: Vec::new(),
        close: Vec::new(),
        user: false,
        rotated: false,
        exclude: Vec::new(),
        leaving: None,
        device: None,
        rekey: None,
        returned: root.map(member),
        title: None,
    }
}

#[test]
fn only_a_request_with_a_time_needs_a_pass() {
    let waits = |chat: &Chat| waits_for_time(chat, 1);
    assert!(!waits(&chat(vec![])));
    assert!(waits(&chat(vec![ask(1, &[])])));
    // the caps of an old client are news of the server
    assert!(!waits(&chat(vec![ask(1, &[5])])));
    assert!(waits(&chat(vec![ask(1, &[5]), ask(2, &[])])));
    // the request is over, also when no pass could drop it
    assert!(waits_for_time(&chat(vec![ask(1, &[])]), RETURN_LIFE - 1));
    assert!(!waits_for_time(&chat(vec![ask(1, &[])]), RETURN_LIFE));
    let mut own = chat(vec![ask(1, &[])]);
    own.pending_commit = Some(pending(Some(1)));
    assert!(!waits(&own));
    let mut lost = chat(vec![ask(1, &[])]);
    lost.lost = true;
    assert!(!waits(&lost));
}

#[test]
fn each_wait_names_the_others_only() {
    let asks = vec![ask(1, &[0, 3]), ask(2, &[3]), ask(4, &[0])];
    let mut waiting = chat(asks);
    let late = |chat: &Chat| {
        waits(chat).iter().map(|one| one.late.len()).collect::<Vec<_>>()
    };
    // the own old client gives no line
    assert_eq!(late(&waiting), [1, 1]);
    waiting.departing = true;
    assert!(waits(&waiting).is_empty());
}

#[test]
fn a_wait_knows_the_lost_person_by_its_id() {
    // all members have one name; 1 and 2 are the lost persons
    let asks = vec![ask(1, &[3]), ask(1, &[1]), ask(2, &[0, 2, 3])];
    let mut waiting = chat(asks);
    waiting.label = Some("Ann".into());
    waiting.aliases =
        [1, 2, 3].map(|one| (member(one), "Ann".to_owned())).to_vec();
    let seen: Vec<_> = waits(&waiting)
        .into_iter()
        .map(|one| (one.name, one.late, one.never))
        .collect();
    let name = || "Ann".to_owned();
    assert_eq!(
        seen,
        [
            (name(), vec![name()], false),
            (name(), vec![], true),
            // the others can update, and it does not help
            (name(), vec![name()], true),
        ]
    );
}

#[test]
fn a_merged_commit_moves_each_due_request() -> Result<()> {
    let later = crate::client::state::now()? + RETURN_WAIT;
    let mut now = chat(vec![ask(1, &[]), ask(2, &[]), ask(3, &[5])]);
    now.returns.push(ReturnAsk { due_at: later, ..ask(4, &[]) });
    let mut pair = crate::chat_crypto::tests::pair()?;
    pair.a.transaction(|conn| after_commit(conn, &mut now, None))?;
    let due: Vec<u64> = now.returns.iter().map(|ask| ask.due_at).collect();
    assert!(due[0] > 0 && due[1] > 0);
    // one waits for an old client, and one is not due
    assert_eq!(due[2..], [0, later]);
    Ok(())
}

/// The clock was days ahead when the request came, and then it was set
/// right.
#[test]
fn a_time_behind_the_longest_wait_is_due() -> Result<()> {
    let now = crate::client::state::now()?;
    let at = |due_at| ReturnAsk { due_at, ..ask(1, &[]) };
    assert!(at(now).is_due(now));
    assert!(!at(now + 1).is_due(now));
    assert!(!at(now + RETURN_WAIT).is_due(now));
    assert!(at(now + RETURN_WAIT + 1).is_due(now));
    assert!(at(u64::MAX).is_due(now));
    // another commit gives such a request a good time again
    let mut chat = chat(vec![at(now + 14 * 24 * 3600)]);
    let mut pair = crate::chat_crypto::tests::pair()?;
    pair.a.transaction(|conn| after_commit(conn, &mut chat, None))?;
    assert!(chat.returns[0].due_at <= now + 2 * RETURN_WAIT);
    Ok(())
}

#[test]
fn a_return_ends_only_requests_that_are_not_newer() -> Result<()> {
    let mut pair = crate::chat_crypto::tests::pair()?;
    let numbered = |number| {
        let mut one = ask(1, &[]);
        one.request.root = MemberId(pair.b_key.clone());
        one.request.number = number;
        one
    };
    // the leaf of the pair has the number 0
    for (number, kept) in [(0, 0), (1, 1)] {
        let mut now = chat(vec![numbered(number), ask(2, &[])]);
        now.group = Some(pair.gid.clone());
        now.peer = Some(MemberId(pair.b_key.clone()));
        let root = now.peer.clone();
        pair.a.transaction(|conn| {
            after_commit(conn, &mut now, root.as_ref())
        })?;
        assert_eq!(now.returns.len(), kept + 1);
        assert!(now.returns.iter().all(|ask| ask.due_at > 0));
    }
    Ok(())
}

#[test]
fn the_wait_is_random_and_at_most_ten_seconds() -> Result<()> {
    let waits: BTreeSet<u64> =
        (0..500).map(|_| next_try(100)).collect::<Result<_>>()?;
    assert!(waits.first() == Some(&100) && waits.last() == Some(&110));
    Ok(())
}

#[test]
fn a_stored_chat_with_no_returns_loads() -> Result<()> {
    let mut stored = serde_json::to_value(chat(vec![ask(1, &[])]))?;
    let object = stored.as_object_mut().unwrap();
    assert!(object.remove("returns").is_some());
    let loaded: Chat = serde_json::from_value(stored)?;
    assert!(loaded.returns.is_empty());
    let mut stored = serde_json::to_value(pending(Some(1)))?;
    stored.as_object_mut().unwrap().remove("returned");
    let loaded: PendingCommit = serde_json::from_value(stored)?;
    assert!(loaded.returned.is_none());
    Ok(())
}

#[test]
fn the_answer_gives_the_tokens_of_the_role() {
    let mut own = chat(vec![]);
    own.manage = Some(Fixed([9; 32]));
    let manage = |chat: &Chat| {
        let access = access_for(chat, &member(1)).unwrap();
        assert!(access.write == Fixed([4; 32]));
        access.manage.is_some()
    };
    assert!(!manage(&own));
    own.creator = Some(member(1));
    assert!(manage(&own));
}

#[test]
fn the_caps_of_the_lost_person_are_not_told() {
    let mut own = chat(vec![]);
    let old = BTreeSet::from(["old".to_owned()]);
    for person in [0, 1, 2] {
        own.caps.insert(member(person), old.clone());
    }
    let told = told_caps(&own, &member(1));
    let people: Vec<_> = told.iter().map(|(who, _)| who.clone()).collect();
    assert!(people == [member(2), member(0)]);
    assert!(told[1].1.contains(RETURN_V1), "the caps of this build");
}

#[test]
fn a_return_changes_the_tokens_with_no_caps_of_the_peer() -> Result<()> {
    use crate::client::direct_tokens::{start, start_by_itself};
    let mut state = crate::client::transfer::tests::primary_state(
        &MemberId(Fixed([1; 32])),
    );
    state.chats.push(chat(vec![]));
    // only the holder of the manage token can do it
    start_by_itself(&mut state, 0)?;
    assert!(state.chats[0].rotation.is_none());
    state.chats[0].manage = Some(Fixed([9; 32]));
    start(&mut state, 0)?;
    assert!(
        state.chats[0].rotation.is_none(),
        "an old client takes no new token"
    );
    start_by_itself(&mut state, 0)?;
    let first = state.chats[0].rotation.clone().expect("a rotation").write;
    // one that did not end covers this return too
    start_by_itself(&mut state, 0)?;
    assert!(state.chats[0].rotation.as_ref().unwrap().write == first);
    Ok(())
}
