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
    assert!(!waits_for_time(&chat(vec![])));
    assert!(waits_for_time(&chat(vec![ask(1, &[])])));
    // the caps of an old client are news of the server
    assert!(!waits_for_time(&chat(vec![ask(1, &[5])])));
    assert!(waits_for_time(&chat(vec![ask(1, &[5]), ask(2, &[])])));
    let mut lost = chat(vec![ask(1, &[])]);
    lost.lost = true;
    assert!(!waits_for_time(&lost));
}

#[test]
fn the_names_have_no_own_and_no_second_one() {
    let mut waiting = chat(vec![ask(1, &[0, 1]), ask(2, &[1])]);
    assert_eq!(waits(&waiting).len(), 1);
    waiting.departing = true;
    assert!(waits(&waiting).is_empty());
}

#[test]
fn a_commit_of_another_member_ends_or_moves_a_request() -> Result<()> {
    let due = |chat: &Chat| -> Vec<bool> {
        chat.returns.iter().map(|ask| ask.due_at > 0).collect()
    };
    // a commit with no return, and no own commit: nothing changes
    let mut now = chat(vec![ask(1, &[]), ask(2, &[])]);
    after_commit(&mut now, None, None)?;
    after_commit(&mut now, Some(&pending(None)), None)?;
    assert_eq!(due(&now), [false, false]);
    // the own return lost the epoch: only its request waits again
    after_commit(&mut now, Some(&pending(Some(1))), None)?;
    assert_eq!(due(&now), [true, false]);
    // another member made the return
    after_commit(&mut now, Some(&pending(Some(1))), Some(&member(1)))?;
    assert_eq!(due(&now), [false]);
    assert!(now.returns[0].request.root == member(2));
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
    use crate::client::direct_tokens::{start, start_after_return};
    let mut own = chat(vec![]);
    // only the holder of the manage token can do it
    start_after_return(&mut own)?;
    assert!(own.rotation.is_none());
    own.manage = Some(Fixed([9; 32]));
    start(&mut own)?;
    assert!(own.rotation.is_none(), "an old client takes no new token");
    start_after_return(&mut own)?;
    let first = own.rotation.clone().expect("a rotation").write;
    // one that did not end covers this return too
    start_after_return(&mut own)?;
    assert!(own.rotation.unwrap().write == first);
    Ok(())
}
