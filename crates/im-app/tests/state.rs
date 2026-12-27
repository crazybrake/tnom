use im_app::action::Action;
use im_app::recovery;
use im_app::state::{find, AppState, Panel, Phase, Unread};
use im_app::view::ViewId;
use im_app::worker::{Command, Event, UnlockFailure};
use im_core::client::{AskView, ConnectionInfo, PeerAccess};
use im_core::client::{
    ChatView, Delivery, LinkView, MemberView, MessageView, ReturnState,
    ReturnView, Setup, Snapshot, Verification,
};
use im_core::group::{GroupKind, MemberId, Rights, Role};
use im_core::identity::SYMBOLS;
use im_core::server_code::ServerCode;
use im_wire::Fixed;
use std::path::PathBuf;
use zeroize::Zeroizing;

fn message(text: &str, outgoing: bool) -> MessageView {
    MessageView {
        id: text.into(),
        outgoing,
        text: text.into(),
        timestamp: 1000,
        delivery: Delivery::PeerReceived,
        sender: None,
        deleted: false,
        can_delete: outgoing,
        event: None,
        sender_own_name: None,
        sender_clash: false,
        sender_id: None,
    }
}

fn chat(id: &str, label: &str) -> ChatView {
    ChatView {
        restored: false,
        saved: false,
        id: id.into(),
        label: label.into(),
        setup: Setup::Ready,
        verification: Verification::Verified,
        verification_code: format!("code-{id}"),
        messages: Vec::new(),
        draft: String::new(),
        problem: None,
        unread: 0,
        first_unread: None,
        kind: im_core::group::GroupKind::Direct,
        members: Vec::new(),
        title: String::new(),
        role: None,
        requests: Vec::new(),
        request_code: None,
        invites: Vec::new(),
        can_create: true,
        asks: Vec::new(),
        peer_access: None,
        return_waits: Vec::new(),
        returning: None,
        unproved: None,
        rights: Rights(0),
        admin_rights: Rights(0),
        history_differs: false,
        own_name: None,
        gateway: String::new(),
    }
}

fn snapshot(chats: Vec<ChatView>) -> Snapshot {
    Snapshot {
        has_self: true,
        has_access: true,
        chats,
        own_label: "id 00000000".into(),
        server: "127.0.0.1:7443".into(),
        gateways: Vec::new(),
        last_chat: None,
        code_warning: true,
        devices: Vec::new(),
        link: None,
        link_sas: None,
        removed: false,
        self_log_closed: false,
        removal_lost: None,
        returning: 0,
        replaced: false,
        guide: None,
        returns: Vec::new(),
        transfers: Vec::new(),
        history: None,
    }
}

fn open(chats: Vec<ChatView>) -> AppState {
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    state.apply(Event::Ready(snapshot(chats)));
    state
}

fn secret(text: &str) -> Zeroizing<String> {
    Zeroizing::new(text.to_owned())
}

fn notice(state: &AppState) -> String {
    state.notice.as_ref().map(|n| n.text.clone()).unwrap_or_default()
}

fn errored(state: &AppState) -> bool {
    state.notice.as_ref().is_some_and(|n| n.error)
}

#[test]
fn chosen_chat_colors_preview_immediately_and_keep_later_taps() {
    use im_core::client::{Appearance, AppearanceField::Background};

    let mut state = open(vec![chat("a", "ann")]);
    let edit =
        |color| Action::SetAppearance(Some("a".into()), Background, color);
    let red = Some(0xff0000);
    let blue = Some(0x0000ff);

    state.dispatch(edit(red));
    assert_eq!(state.appearance.effective(Some("a"), Background), red);
    state.dispatch(edit(blue));
    assert_eq!(state.appearance.effective(Some("a"), Background), blue);

    let mut saved = Appearance::default();
    saved.set(Some("a"), Background, red);
    state.apply(Event::AppearanceSaved(Ok(saved)));
    assert_eq!(state.appearance.effective(Some("a"), Background), blue);

    state.apply(Event::AppearanceSaved(Err("Could not save colors")));
    assert_eq!(state.appearance.effective(Some("a"), Background), red);
    assert!(errored(&state));
}

#[test]
fn the_restored_history_shows_before_the_setup() {
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::NeedsSetup);
    let old = ChatView { restored: true, ..chat("r1", "Old friend") };
    state.apply(Event::Restored(vec![old.clone()]));
    assert!(matches!(state.phase, Phase::Reading));
    assert!(state.shows_chats());
    assert_eq!(state.active_chat().unwrap().label, "Old friend");
    assert_eq!(notice(&state), "1 chat is back. You can read it");
    // with no server only the read works
    let group = Action::CreateGroup("Team".into());
    assert!(state.dispatch(group).is_empty());
    assert_eq!(notice(&state), "Set up a server first");
    state.dispatch(Action::ShowSetup);
    assert!(matches!(state.phase, Phase::NeedsSetup));
    state.dispatch(Action::ReadRestored);
    assert!(matches!(state.phase, Phase::Reading));
    state.dispatch(Action::ShowSetup);
    state.dispatch(Action::ReadRestored);
    // one can go before the setup
    let leave = || Action::Leave { confirmed: false };
    assert!(state.dispatch(leave()).is_empty());
    let commands = state.dispatch(leave());
    assert!(matches!(&commands[..], [Command::DeleteHere(_)]));
    state.apply(Event::RestoredDeleted(Vec::new()));
    assert!(matches!(state.phase, Phase::NeedsSetup));
    assert!(state.snapshot.chats.is_empty());
    assert_eq!(notice(&state), "Chat deleted on this device");
    // after the setup they come with the other chats
    state.apply(Event::Ready(snapshot(vec![old])));
    assert!(matches!(state.phase, Phase::Open));
    assert_eq!(state.snapshot.chats.len(), 1);
}

/// The three words that the form asks.
fn asked_words(state: &AppState) -> String {
    let form = state.key_form.as_ref().unwrap();
    let words = form.words();
    let all: Vec<&str> = words.split(' ').collect();
    form.asked().map(|place| all[place - 1]).join(" ")
}

/// A member who can only read brings nobody back.
#[test]
fn the_texts_name_a_member_who_can_write() {
    use im_app::recovery::{LIMITS, RETURN_GUIDE};
    assert!(LIMITS.contains("another member who can write is online"));
    let asks = RETURN_GUIDE.lines[1];
    assert!(asks.contains("one member who can write has to be online"));
}

/// The members change the tokens after a return.
#[test]
fn the_guide_says_to_save_a_new_backup() {
    let last = recovery::RETURN_GUIDE.lines.last().unwrap();
    assert_eq!(
        *last,
        "When your chats are back, make a new recovery key and save a new \
         backup. The lost device knows the old key, and the old file \
         cannot bring you back a second time."
    );
}

#[test]
fn each_return_state_has_its_line() {
    use im_core::client::{Problem, ReturnState, ReturnWait};
    let line = |chat: &ChatView| recovery::return_line(chat);
    let of = |state| ChatView {
        restored: true,
        returning: Some(state),
        ..chat("r", "Old friend")
    };
    assert_eq!(line(&chat("a", "ann")), None);
    for (state, text) in [
        (ReturnState::Waiting, "Waiting for a member to come online"),
        (
            ReturnState::NeedsInvitation,
            "Ask a member for a new invitation",
        ),
        (ReturnState::Gone, "This chat is no longer on the server"),
    ] {
        assert_eq!(line(&of(state)).as_deref(), Some(text));
    }
    // the side of a member
    let wait = |late: &[&str], never| ReturnWait {
        name: "Alice".into(),
        late: late.iter().map(|&name| name.into()).collect(),
        never,
    };
    let waits = |late: &[&str]| ChatView {
        return_waits: vec![wait(late, false)],
        ..chat("a", "Team")
    };
    assert_eq!(
        line(&waits(&["Carol"])).unwrap(),
        "Alice can come back after Carol updates tnom"
    );
    assert_eq!(
        line(&waits(&["Carol", "Dave", "Eve"])).unwrap(),
        "Alice can come back after Carol, Dave, and Eve update tnom"
    );
    // another member with the same name can update
    assert_eq!(
        line(&waits(&["Alice"])).unwrap(),
        "Alice can come back after Alice updates tnom"
    );
    // the lost device cannot, also when the others do
    let never = "Alice cannot come back here. Send a new invitation";
    let mut chat_of = waits(&[]);
    for late in [&[][..], &["Carol"]] {
        chat_of.return_waits = vec![wait(late, true)];
        assert_eq!(line(&chat_of).unwrap(), never);
    }
    // more persons that wait
    chat_of.return_waits.push(wait(&["Carol"], false));
    assert_eq!(line(&chat_of).unwrap(), format!("{never} (and 1 more)"));
    chat_of.return_waits.push(wait(&["Dave"], false));
    assert_eq!(line(&chat_of).unwrap(), format!("{never} (and 2 more)"));
    // the end of a group with no proof
    let removed = ChatView {
        problem: Some(Problem::Removed),
        unproved: Some("Bob".into()),
        ..chat("a", "Team")
    };
    assert_eq!(
        line(&removed).unwrap(),
        "Removed by Bob, in a group that was not confirmed"
    );
    let real = ChatView { unproved: None, ..removed };
    assert_eq!(line(&real), None);
}

#[test]
fn the_status_counts_the_chats_that_wait() {
    let status = |returning| {
        let chats = Snapshot { returning, ..snapshot(Vec::new()) };
        recovery::return_status(&chats)
    };
    assert_eq!(status(0), None);
    assert_eq!(status(1).unwrap(), "Coming back to 1 chat");
    assert_eq!(status(7).unwrap(), "Coming back to 7 chats");
}

#[test]
fn a_replaced_profile_has_no_composer() {
    let text = "This profile was restored on another device";
    let old = ChatView {
        problem: Some(im_core::client::Problem::Replaced),
        ..chat("a", "ann")
    };
    // the second chat is newer than the backup
    let both = Snapshot {
        replaced: true,
        ..snapshot(vec![old.clone(), chat("n", "new")])
    };
    let mut state = open(vec![chat("a", "ann"), chat("n", "new")]);
    assert_eq!(state.closed_text(), None);
    state.apply(Event::Update(both.clone(), true));
    assert_eq!(state.closed_text(), Some(text));
    // the profile says it one time
    assert_eq!(notice(&state), text);
    assert!(errored(&state));
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Update(both.clone(), true));
    assert!(state.notice.is_none());
    assert!(state.dispatch(Action::Send(secret("late"))).is_empty());
    assert_eq!(notice(&state), text);
    assert!(errored(&state));
    state.dispatch(Action::SelectChat("n".into()));
    assert_eq!(state.closed_text(), None);
    let commands = state.dispatch(Action::Send(secret("hello")));
    assert!(
        matches!(&commands[..], [.., Command::Send(id, _)] if id == "n")
    );
    // the next start says it again
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::Ready(both));
    assert_eq!(notice(&state), text);
}

fn shows_guide(state: &AppState) -> bool {
    matches!(state.view().panel, Panel::ReturnGuide)
}

#[test]
fn the_guide_opens_once_after_a_restore() {
    let restored = |guide| Snapshot {
        guide: Some(guide),
        returning: 1,
        ..snapshot(vec![ChatView { restored: true, ..chat("r", "Bob") }])
    };
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::Ready(restored(true)));
    assert!(shows_guide(&state));
    let guide = state.guide();
    assert_eq!((guide.title, guide.lines.len()), ("What happens now", 8));
    // the chat comes back under the open guide
    let live = Snapshot { returning: 0, ..restored(true) };
    let live = Snapshot { chats: vec![chat("n", "Bob")], ..live };
    state.apply(Event::Update(live, true));
    assert!(shows_guide(&state));
    let commands = state.dispatch(Action::ClosePanel);
    assert!(matches!(&commands[..], [Command::CloseGuide]));
    assert!(!shows_guide(&state));
    // a snapshot of before the close does not open it again
    state.apply(Event::Update(restored(true), true));
    assert!(!shows_guide(&state));
    state.dispatch(Action::ShowGuide);
    assert!(shows_guide(&state));
    state.dispatch(Action::ClosePanel);
    // the next start
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::Ready(restored(false)));
    assert!(!shows_guide(&state));
    state.dispatch(Action::ShowGuide);
    assert!(shows_guide(&state));
    assert!(state.dispatch(Action::ClosePanel).is_empty());
    // a profile that was never restored has none
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::ShowGuide);
    assert!(!shows_guide(&state) && errored(&state));
}

#[test]
fn each_way_out_of_the_guide_closes_it() {
    let restored = || Snapshot {
        guide: Some(true),
        returning: 1,
        ..snapshot(vec![chat("a", "ann"), chat("b", "bob")])
    };
    let closes = |commands: &[Command]| {
        let close = |c: &&Command| matches!(c, Command::CloseGuide);
        commands.iter().filter(close).count()
    };
    let ways: [fn() -> Action; 5] = [
        || Action::ClosePanel,
        || Action::SelectChat("b".into()),
        || Action::Open("bob".into()),
        || Action::ShowChats,
        || Action::Status,
    ];
    for way in ways {
        let mut state = AppState::new(false, "/p".into(), false);
        state.apply(Event::Ready(restored()));
        assert_eq!(closes(&state.dispatch(Action::MarkRead)), 0);
        assert_eq!(closes(&state.dispatch(way())), 1);
        assert_eq!(state.snapshot.guide, Some(false));
        state.dispatch(Action::ShowGuide);
        assert_eq!(closes(&state.dispatch(Action::ClosePanel)), 0);
    }
    // a stop with the open guide opens it again at the next start
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::Ready(restored()));
    assert_eq!(closes(&state.dispatch(Action::Quit)), 0);
}

#[test]
fn a_file_of_part_1_shows_one_line_for_the_guide() {
    let old = || vec![ChatView { restored: true, ..chat("r", "Bob") }];
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::NeedsSetup);
    let key = im_core::backup::RecoveryKey::generate().unwrap();
    let restore =
        Action::Restore { file: "/b".into(), words: key.words() };
    assert_eq!(state.dispatch(restore).len(), 1);
    state.apply(Event::Restored(old()));
    assert!(shows_guide(&state));
    assert_eq!(state.guide().lines, [recovery::OLD_MESSAGES_ONLY]);
    assert!(state.dispatch(Action::ClosePanel).is_empty());
    state.dispatch(Action::ShowGuide);
    assert!(shows_guide(&state));
    state.dispatch(Action::ShowSetup);
    assert!(!shows_guide(&state));
    // a later start shows the chats only
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::NeedsSetup);
    state.apply(Event::Restored(old()));
    assert!(!shows_guide(&state));
}

#[test]
fn a_removal_in_an_unproved_group_asks_first() {
    let mut group = group(Role::Owner, Rights::ALL);
    group.unproved = Some("Dave".into());
    let id = group.members[1].id.clone();
    let name = group.members[1].name.clone();
    let mut state = open(vec![group.clone()]);
    let ways: [&dyn Fn() -> Action; 2] =
        [&|| Action::Remove(name.clone()), &|| {
            Action::RemoveMember(id.clone())
        }];
    for remove in ways {
        assert!(state.dispatch(remove()).is_empty());
        assert_eq!(
            notice(&state),
            "This group is not confirmed yet. Wait for a message from \
             someone other than Dave, or the others may lose access"
        );
        let commands = state.dispatch(remove());
        assert!(matches!(&commands[..], [Command::Remove(_, who)]
            if *who == id));
    }
    // the yes is for one member of one group
    let other = group.members[0].id.clone();
    state.dispatch(Action::RemoveMember(id.clone()));
    assert!(state.dispatch(Action::RemoveMember(other)).is_empty());
    // the yes ends with the next action, but not by typing it
    let mut state = open(vec![group.clone(), chat("b", "bob")]);
    let remove = || Action::RemoveMember(id.clone());
    let ends: [fn() -> Action; 3] = [
        || Action::SelectChat("b".into()),
        || Action::ShowMembers,
        || Action::ClosePanel,
    ];
    for end in ends {
        state.dispatch(remove());
        state.dispatch(end());
        state.dispatch(Action::SelectChat("g".into()));
        assert!(state.dispatch(remove()).is_empty());
        state.dispatch(Action::ClosePanel);
    }
    state.dispatch(remove());
    state.dispatch(Action::DismissNotice);
    state.dispatch(Action::EditDraft(secret("/remove x")));
    state.dispatch(Action::EditDraft(secret("")));
    state.dispatch(Action::MarkRead);
    // the iPhone loads the circles again after each change of the list
    state.dispatch(Action::LoadAppearance);
    assert_eq!(state.dispatch(remove()).len(), 1);
    // another maker is another question
    state.dispatch(remove());
    group.unproved = Some("Eve".into());
    let next = snapshot(vec![group.clone(), chat("b", "bob")]);
    state.apply(Event::Update(next, true));
    assert!(state.dispatch(remove()).is_empty());
    assert!(notice(&state).contains("other than Eve"));
    group.unproved = None;
    let mut state = open(vec![group]);
    assert_eq!(state.dispatch(Action::RemoveMember(id)).len(), 1);
}

/// A window keeps the question on the screen as long as it waits.
#[test]
fn a_window_sees_the_question_of_a_removal() {
    let mut group = group(Role::Owner, Rights::ALL);
    group.unproved = Some("Dave".into());
    let id = group.members[1].id.clone();
    let mut state = open(vec![group.clone()]);
    let asked = |state: &AppState| state.removal_question(ViewId::MAIN);
    assert_eq!(asked(&state), None);
    let remove = || Action::RemoveMember(id.clone());
    state.dispatch(remove());
    let text = recovery::unproved_text("Dave");
    assert_eq!(asked(&state), Some((id.clone(), text)));
    state.dispatch(Action::MarkRead);
    assert!(asked(&state).is_some());
    assert_eq!(state.dispatch(remove()).len(), 1);
    assert_eq!(asked(&state), None);
    // a cancel ends it
    let mut state = open(vec![group.clone()]);
    state.dispatch(remove());
    state.dispatch(Action::ClosePanel);
    assert_eq!(asked(&state), None);
    // a group that got its proof, and another maker, ask nothing
    for maker in [None, Some("Eve".to_owned())] {
        let mut state = open(vec![group.clone()]);
        state.dispatch(remove());
        let mut next = group.clone();
        next.unproved = maker;
        state.apply(Event::Update(snapshot(vec![next]), true));
        assert_eq!(asked(&state), None);
    }
}

#[test]
fn a_returning_chat_says_what_its_deletion_ends() {
    let mut old = chat("a", "bob");
    old.restored = true;
    let text = im_app::state::restored_goes(&old);
    assert!(!text.contains("does not return"));
    old.returning = Some(ReturnState::Waiting);
    let text = im_app::state::restored_goes(&old);
    assert!(text.contains("tnom does not return to it"), "{text}");
}

/// An error that a sheet shows must not show again behind it.
#[test]
fn the_error_of_a_sheet_belongs_to_it() {
    let in_sheet =
        |state: &AppState| state.notice.as_ref().map(|n| n.in_sheet);
    let mut state = without_words();
    state.dispatch(Action::StartTakeRoots);
    state.dispatch(Action::TakeRoots(secret("abandon zoo")));
    assert_eq!(in_sheet(&state), Some(true));
    state.apply(Event::RootsTaken(Err("other words")));
    assert_eq!(in_sheet(&state), Some(true));
    // with no form on the screen the person must still see it
    state.dispatch(Action::ClosePanel);
    state.apply(Event::RootsTaken(Err("other words")));
    assert_eq!(in_sheet(&state), Some(false));
    let mut state = open(vec![chat("a", "bob")]);
    state.dispatch(Action::StartRecoveryKey);
    state.dispatch(Action::RecoveryWords(secret("one two three")));
    assert_eq!(in_sheet(&state), Some(true));
    let view = ViewId::MAIN;
    state.dispatch(Action::StartLink);
    state.apply(Event::LinkFailed(view, "Wrong password"));
    assert_eq!(in_sheet(&state), Some(true));
    // the sheet can close before the answer comes
    state.dispatch(Action::ClosePanel);
    state.apply(Event::LinkFailed(view, "Wrong password"));
    assert_eq!(in_sheet(&state), Some(false));
    // the sheet of another window does not show it
    let other = state.add_view(false);
    state.dispatch(Action::StartLink);
    state.apply(Event::LinkFailed(other, "Wrong password"));
    assert_eq!(in_sheet(&state), Some(false));
    state.apply(Event::Failed(false, "Quota here"));
    assert_eq!(in_sheet(&state), Some(false));
    let mut team = group(Role::Owner, Rights::ALL);
    team.unproved = Some("Dave".into());
    let id = team.members[1].id.clone();
    let mut state = open(vec![team]);
    state.dispatch(Action::RemoveMember(id));
    assert_eq!(in_sheet(&state), Some(true));
}

/// The form of the words covers the place of the notices.
#[test]
fn the_form_of_the_old_words_has_its_own_error() {
    let mut state = without_words();
    state.dispatch(Action::StartTakeRoots);
    assert_eq!(state.roots_error, None);
    state.dispatch(Action::TakeRoots(secret("abandon zoo")));
    assert!(state.roots_error.is_some() && !state.roots_pending);
    let key = im_core::backup::RecoveryKey::generate().unwrap();
    let take = || Action::TakeRoots(key.words());
    assert_eq!(state.dispatch(take()).len(), 1);
    assert!(state.roots_error.is_none() && state.roots_pending);
    assert!(state.dispatch(take()).is_empty(), "one at a time");
    state.apply(Event::RootsTaken(Err("other words")));
    assert_eq!(state.roots_error.as_deref(), Some("other words"));
    assert!(!state.roots_pending);
    // a new form starts with no old error
    state.dispatch(Action::ClosePanel);
    state.dispatch(Action::StartRecoveryKey);
    assert!(shows_words(&state) && state.roots_error.is_none());
}

fn shows_words(state: &AppState) -> bool {
    matches!(state.view().panel, Panel::OldWords)
}

/// A device that took the place of a lost primary.
fn without_words() -> AppState {
    let mut state = open(vec![chat("a", "bob")]);
    state.backup.key = true;
    state.backup.stale = true;
    state.backup.words_needed = true;
    state.backup.without_root = 3;
    state
}

#[test]
fn the_old_words_come_before_a_new_key() {
    let mut state = without_words();
    let asked = recovery::request(&state.backup);
    assert_eq!(asked, Some(recovery::WORDS_NEEDED));
    for start in [
        Action::StartRecoveryKey,
        Action::StartLink,
        Action::StartTakeRoots,
    ] {
        state.dispatch(Action::ClosePanel);
        assert!(state.dispatch(start).is_empty());
        assert!(shows_words(&state) && state.key_form.is_none());
    }
    let wrong = Action::TakeRoots(secret("abandon zoo"));
    assert!(state.dispatch(wrong).is_empty());
    assert!(errored(&state) && shows_words(&state));
    let key = im_core::backup::RecoveryKey::generate().unwrap();
    let commands = state.dispatch(Action::TakeRoots(key.words()));
    assert!(matches!(&commands[..], [Command::TakeRoots { .. }]));
    let failures = state.action_failures;
    state.apply(Event::RootsTaken(Err("These words are of another one")));
    assert!(errored(&state) && shows_words(&state));
    assert_eq!(state.action_failures, failures + 1);
    let roots = |chats, kept| im_core::client::Roots { chats, kept };
    state.apply(Event::RootsTaken(Ok(roots(5, 0))));
    assert!(!shows_words(&state) && !errored(&state));
    assert_eq!(notice(&state), "Keys of 5 chats are back");
    state.apply(Event::RootsTaken(Ok(roots(1, 2))));
    assert_eq!(
        notice(&state),
        "Keys of 1 chat are back. 2 more chats are only in the backup"
    );
    // a device that needs none takes none
    let mut state = open(vec![chat("a", "bob")]);
    state.dispatch(Action::StartTakeRoots);
    assert!(errored(&state) && !shows_words(&state));
}

#[test]
fn a_key_with_a_loss_names_the_number_first() {
    let lost = |state: &AppState| match state.view().panel {
        Panel::KeyLoss(loss) => Some((loss.chats, loss.copy)),
        _ => None,
    };
    // the words are gone, or there was never a key
    let mut gone = without_words();
    gone.dispatch(Action::StartRecoveryKey);
    gone.dispatch(Action::LostWords);
    let mut never = open(vec![chat("a", "bob")]);
    never.backup.without_root = 3;
    never.dispatch(Action::StartRecoveryKey);
    for (mut state, copy) in [(gone, true), (never, false)] {
        assert_eq!(lost(&state), Some((3, copy)));
        assert!(state.key_form.is_none());
        assert!(state.dispatch(Action::AcceptLoss).is_empty());
        assert!(matches!(state.view().panel, Panel::RecoveryKey));
        let right = asked_words(&state);
        let commands =
            state.dispatch(Action::RecoveryWords(secret(&right)));
        assert!(matches!(
            &commands[..],
            [Command::RecoveryKeyWithLoss(_)]
        ));
        // the old words can still be found
        assert!(!notice(&state).contains(recovery::DESTROY_OLD));
    }
    // no yes with no question
    let mut state = without_words();
    assert!(state.dispatch(Action::AcceptLoss).is_empty());
    assert!(state.key_form.is_none());
    let text =
        |chats, copy| recovery::loss_text(recovery::Loss { chats, copy });
    let three = "New files cannot bring back 3 chats that began on the \
                 lost device";
    assert_eq!(text(3, false), three);
    let more = "More chats can be only in the old backup";
    assert_eq!(text(3, true), format!("{three}. {more}"));
    assert_eq!(
        text(1, false),
        "New files cannot bring back 1 chat that began on the lost device"
    );
}

#[test]
fn the_first_file_with_a_new_key_says_what_to_destroy() {
    use im_core::client::BackupView;
    let mut state = open(vec![chat("a", "bob")]);
    let old =
        BackupView { key: true, written: Some(5), ..Default::default() };
    state.apply(Event::Backup(old));
    state.dispatch(Action::StartRecoveryKey);
    let right = asked_words(&state);
    state.dispatch(Action::RecoveryWords(secret(&right)));
    // no file has the new key
    assert_eq!(notice(&state), "The recovery key works now");
    let new = BackupView { key: true, ..Default::default() };
    state.apply(Event::Backup(new.clone()));
    assert_eq!(notice(&state), "The recovery key works now");
    let file = BackupView {
        written: Some(9),
        last: Some(9),
        destroy_old: true,
        ..new
    };
    state.apply(Event::Backup(file.clone()));
    let text = "The backup is written. Destroy the old files and the old \
                words";
    assert_eq!(notice(&state), text);
    let page = state.backup_page();
    assert!(page.iter().any(|line| line == recovery::DESTROY_OLD));
    // one time, and not at the next start
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Backup(file.clone()));
    assert!(state.notice.is_none());
    let mut state = open(vec![chat("a", "bob")]);
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Backup(file));
    assert!(state.notice.is_none());
}

#[test]
fn after_a_loss_the_page_says_to_keep_the_old_files() {
    use im_core::client::BackupView;
    let mut state = open(vec![chat("a", "bob")]);
    let old =
        BackupView { key: true, keep_old: true, ..Default::default() };
    state.apply(Event::Backup(old.clone()));
    let has = |state: &AppState, text| {
        state.backup_page().iter().any(|line| line == text)
    };
    assert!(has(&state, recovery::KEEP_OLD));
    // the two texts never stand together
    state.apply(Event::Backup(BackupView { destroy_old: true, ..old }));
    assert!(has(&state, recovery::KEEP_OLD));
    assert!(!has(&state, recovery::DESTROY_OLD));
    assert!(!notice(&state).contains(recovery::DESTROY_OLD));
}

#[test]
fn a_recovery_key_works_after_the_three_words() {
    let mut state = open(vec![chat("a", "bob")]);
    assert!(state.dispatch(Action::StartRecoveryKey).is_empty());
    assert!(matches!(state.view().panel, Panel::RecoveryKey));
    let wrong = Action::RecoveryWords(secret("one two three"));
    assert!(state.dispatch(wrong).is_empty());
    assert!(errored(&state));
    assert!(matches!(state.view().panel, Panel::RecoveryKey));
    let words = state.key_form.as_ref().unwrap().words();
    let right = asked_words(&state);
    let commands = state.dispatch(Action::RecoveryWords(secret(&right)));
    let [Command::RecoveryKey(key)] = &commands[..] else {
        panic!("no key")
    };
    assert_eq!(key.words().as_str(), words.as_str());
    assert!(state.key_form.is_none());
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn a_closed_form_drops_the_words() {
    let mut state = open(vec![chat("a", "bob")]);
    state.dispatch(Action::StartRecoveryKey);
    state.dispatch(Action::ClosePanel);
    assert!(state.key_form.is_none());
    // another own device makes the key
    state.backup.primary = Some("Mac".into());
    state.dispatch(Action::StartRecoveryKey);
    assert!(state.key_form.is_none() && errored(&state));
}

#[test]
fn a_restore_needs_24_good_words() {
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(Event::NeedsSetup);
    let restore = |words: &str| Action::Restore {
        file: "/b.tnombackup".into(),
        words: secret(words),
    };
    assert!(state.dispatch(restore("abandon zoo")).is_empty());
    assert!(errored(&state));
    let words = im_core::backup::RecoveryKey::generate().unwrap().words();
    let commands = state.dispatch(restore(&words));
    assert!(matches!(&commands[..], [Command::Restore { .. }]));
}

#[test]
fn a_restored_chat_is_only_to_read() {
    let old = ChatView { restored: true, ..chat("r1", "Old friend") };
    let mut state = open(vec![old]);
    let only = "This chat is from a backup. You can only read it";
    for action in [
        Action::Send(secret("hello?")),
        Action::Rename("Other".into()),
        Action::DeleteMessage("m1".into()),
        Action::Invite,
    ] {
        assert!(state.dispatch(action).is_empty());
        assert_eq!(notice(&state), only);
    }
    assert!(state.dispatch(Action::EditDraft(secret("x"))).is_empty());
    assert!(state.take_draft_command().is_none());
    // a leave asks once, and tells no server
    let leave = || Action::Leave { confirmed: false };
    assert!(state.dispatch(leave()).is_empty());
    let commands = state.dispatch(leave());
    assert!(matches!(&commands[..],
        [Command::DeleteHere(id)] if id == "r1"));
}

#[test]
fn the_first_chat_opens_after_unlock() {
    let state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    assert!(matches!(state.phase, Phase::Open));
    assert_eq!(state.view().active.as_deref(), Some("a"));
}

#[test]
fn a_send_drops_spaces_and_empty_lines_at_both_ends() {
    let typed = " \n\t\n  one  two\n\n  three \n \n";
    let clean = "one  two\n\n  three";
    let mut state = open(vec![chat("a", "ann")]);
    let commands = state.dispatch(Action::Send(secret(typed)));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, draft), Command::Send(_, text)]
            if draft.as_str() == clean && text.as_str() == clean
    ));

    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret(typed)));
    let commands = state.dispatch(Action::PreviewSend(secret(typed)));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, draft), Command::PreviewSend(_, _, text)]
            if draft.as_str() == clean && text.as_str() == clean
    ));
}

#[test]
fn a_send_of_only_spaces_and_empty_lines_does_nothing() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(state.dispatch(Action::Send(secret(" \n\t "))).is_empty());
}

#[test]
fn the_size_limit_counts_the_text_without_its_outer_spaces() {
    let mut state = open(vec![chat("a", "ann")]);
    let text = format!("  {}\n", "x".repeat(32768));
    assert!(!state.dispatch(Action::Send(secret(&text))).is_empty());
}

#[test]
fn a_code_with_outer_spaces_goes_after_one_confirm() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = real_code(false);
    let typed = format!(" {code}\n");
    assert!(state.dispatch(Action::Send(secret(&typed))).is_empty());
    let commands = state.dispatch(Action::Send(secret(&typed)));
    assert!(commands.iter().any(
        |c| matches!(c, Command::Send(_, text) if text.as_str() == code)
    ));
}

#[test]
fn send_is_refused_for_a_changed_key_and_keeps_the_draft() {
    let mut changed = chat("a", "ann");
    changed.verification = Verification::KeyChanged;
    let mut state = open(vec![changed]);
    let commands = state.dispatch(Action::Send(secret("hello")));
    assert!(commands.is_empty());
    assert!(errored(&state));
    assert_eq!(state.draft("a"), "hello");
}

#[test]
fn send_is_refused_until_setup_is_ready() {
    let mut pending = chat("a", "ann");
    pending.setup = Setup::Pending;
    let mut state = open(vec![pending]);
    assert!(state.dispatch(Action::Send(secret("hello"))).is_empty());
    assert!(notice(&state).contains("Setup"));
}

#[test]
fn send_in_a_closed_chat_explains_closure_and_keeps_the_draft() {
    let mut closed = chat("a", "ann");
    closed.setup = Setup::Expired;
    closed.problem = Some(im_core::client::Problem::PeerLeft);
    let mut state = open(vec![closed]);
    assert!(state.dispatch(Action::Send(secret("keep me"))).is_empty());
    assert_eq!(notice(&state), "This chat is closed; draft kept");
    assert_eq!(state.draft("a"), "keep me");
}

#[test]
fn send_over_32768_bytes_gives_an_error_notice_and_no_command() {
    let mut state = open(vec![chat("a", "ann")]);
    let text = "x".repeat(32769);
    assert!(state.dispatch(Action::Send(secret(&text))).is_empty());
    assert!(notice(&state).contains("32768"));
    assert!(errored(&state));
    let text = "x".repeat(32768);
    assert!(!state.dispatch(Action::Send(secret(&text))).is_empty());
}

#[test]
fn send_stores_the_draft_before_the_send_command() {
    let mut state = open(vec![chat("a", "ann")]);
    let commands = state.dispatch(Action::Send(secret("hello")));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, _), Command::Send(_, _)]
    ));
}

#[test]
fn a_second_phone_message_is_accepted_before_the_first_write_finishes() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("first")));
    assert!(!state
        .dispatch(Action::PreviewSend(secret("first")))
        .is_empty());
    state.dispatch(Action::EditDraft(secret("second")));
    assert!(!state
        .dispatch(Action::PreviewSend(secret("second")))
        .is_empty());
}

#[test]
fn an_immediate_send_keeps_the_failed_message_in_the_feed() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("hello")));
    let commands = state.dispatch(Action::PreviewSend(secret("hello")));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, _), Command::PreviewSend(_, _, _)]
    ));
    let preview = &state.send_previews("a")[0].message;
    let preview_id = preview.id.clone();
    assert_eq!(preview.text, "hello");
    assert!(state.snapshot.chats[0].messages.is_empty());
    assert!(state
        .dispatch(Action::PreviewSend(secret("hello")))
        .is_empty());
    assert!(state.draft("a").is_empty());
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), false));
    assert_eq!(state.send_previews("a").len(), 1);
    state.apply(Event::PreviewSendFailed("a".into(), preview_id));
    assert!(state.send_previews("a").is_empty());
    assert!(state.draft("a").is_empty());
    assert!(state.notice.is_none());
    let message = &state.failed_sends("a")[0].message;
    assert_eq!(message.text, "hello");
    assert_eq!(message.delivery, im_core::client::Delivery::Failed);
}

#[test]
fn a_second_send_goes_at_once() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(!state.dispatch(Action::Send(secret("one"))).is_empty());
    assert!(!state.dispatch(Action::Send(secret("two"))).is_empty());
}

fn shown(state: &AppState) -> Vec<(String, bool, Delivery)> {
    state
        .active_chat()
        .unwrap()
        .messages
        .iter()
        .map(|m| (m.text.clone(), m.outgoing, m.delivery))
        .collect()
}

#[test]
fn a_sent_text_shows_at_once_and_clears_the_composer() {
    let mut state = open(vec![chat("a", "ann")]);
    state.take_composer_update();
    state.dispatch(Action::Send(secret("hello")));
    assert_eq!(shown(&state), [("hello".into(), true, Delivery::Queued)]);
    assert_eq!(state.take_composer_update().unwrap().as_str(), "");
    assert_eq!(state.draft("a"), "");
}

#[test]
fn a_sync_update_keeps_the_waiting_text() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), true));
    assert_eq!(shown(&state), [("hello".into(), true, Delivery::Queued)]);
}

#[test]
fn the_confirmed_text_takes_the_place_of_the_waiting_one() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    let mut sent = chat("a", "ann");
    let mut row = message("hello", true);
    row.delivery = Delivery::Queued;
    sent.messages.push(row);
    state.apply(Event::Sent(
        "a".into(),
        secret("hello"),
        snapshot(vec![sent]),
    ));
    assert_eq!(shown(&state), [("hello".into(), true, Delivery::Queued)]);
}

#[test]
fn a_failed_send_takes_the_text_back_to_the_composer() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    state.take_composer_update();
    state.apply(Event::SendFailed(
        "a".into(),
        secret("hello"),
        "Send failed",
    ));
    assert!(shown(&state).is_empty());
    assert_eq!(state.draft("a"), "hello");
    assert_eq!(state.take_composer_update().unwrap().as_str(), "hello");
    assert!(errored(&state));
}

#[test]
fn a_stored_send_stays_queued_and_goes_with_the_next_snapshot() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    state.take_composer_update();
    state.apply(Event::SendStored("a".into(), secret("hello")));
    assert_eq!(shown(&state), [("hello".into(), true, Delivery::Queued)]);
    assert_eq!(state.draft("a"), "");
    assert!(state.take_composer_update().is_none());
    assert!(errored(&state));
    // the same text again is a second message, not the stored one
    state.dispatch(Action::Send(secret("hello")));
    let mut sent = chat("a", "ann");
    for id in ["one", "two"] {
        let mut row = message("hello", true);
        row.id = id.into();
        row.delivery = Delivery::Queued;
        sent.messages.push(row);
    }
    state.apply(Event::Sent(
        "a".into(),
        secret("hello"),
        snapshot(vec![sent]),
    ));
    assert_eq!(shown(&state).len(), 2);
}

#[test]
fn a_stored_phone_send_is_not_failed() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("hello")));
    state.dispatch(Action::PreviewSend(secret("hello")));
    let id = state.send_previews("a")[0].message.id.clone();
    state.apply(Event::PreviewStored("a".into(), id));
    assert!(state.failed_sends("a").is_empty());
    assert_eq!(state.send_previews("a").len(), 1);
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), false));
    assert!(state.send_previews("a").is_empty());
    assert!(state.failed_sends("a").is_empty());
}

#[test]
fn a_sent_message_clears_the_matching_composer() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    state.apply(Event::Sent(
        "a".into(),
        secret("hello"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert_eq!(state.draft("a"), "");
    assert_eq!(state.take_composer_update().unwrap().as_str(), "");
}

#[test]
fn a_sent_message_keeps_newer_composer_text() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Send(secret("hello")));
    // the view takes the empty composer of the send.
    state.take_composer_update();
    state.dispatch(Action::EditDraft(secret("hello more")));
    state.apply(Event::Sent(
        "a".into(),
        secret("hello"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert_eq!(state.draft("a"), "hello more");
    assert!(state.take_composer_update().is_none());
}

#[test]
fn leave_deletes_a_direct_chat_after_a_second_leave() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(state.dispatch(Action::Leave { confirmed: false }).is_empty());
    let asked = state.notice.as_ref().expect("a question");
    assert!(asked.text.contains("again"), "{}", asked.text);
    let commands = state.dispatch(Action::Leave { confirmed: false });
    let [Command::Leave(id)] = commands.as_slice() else {
        panic!("expected a leave command");
    };
    assert_eq!(id, "a");
}

#[test]
fn the_leave_question_names_all_devices_with_many() {
    use im_core::client::DeviceView;
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.devices = vec![
        DeviceView {
            name: "Laptop".into(),
            this: true,
            primary: true,
            leaf: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            added_at: 0,
        },
        DeviceView {
            name: "Phone".into(),
            this: false,
            primary: false,
            leaf: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            added_at: 0,
        },
    ];
    state.apply(Event::Update(shot, true));
    assert!(state.dispatch(Action::Leave { confirmed: false }).is_empty());
    let asked = state.notice.as_ref().expect("a question");
    assert!(asked.text.contains("on all your devices"), "{}", asked.text);
}

#[test]
fn a_confirmed_leave_deletes_a_direct_chat_at_once() {
    let mut state = open(vec![chat("a", "ann")]);
    let commands = state.dispatch(Action::Leave { confirmed: true });
    assert!(matches!(commands.as_slice(), [Command::Leave(_)]));
}

#[test]
fn verify_waits_for_the_other_person() {
    for setup in [Setup::Pending, Setup::Expired] {
        let mut waiting = chat("a", "ann");
        waiting.setup = setup;
        let mut state = open(vec![waiting]);
        assert!(state.dispatch(Action::ShowVerify(None)).is_empty());
        assert!(!matches!(state.view().panel, Panel::Verify { .. }));
        assert!(errored(&state));
        assert!(notice(&state).contains("other person"));
    }
}

#[test]
fn verify_uses_the_code_that_was_displayed() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::ShowVerify(None));
    let mut changed = chat("a", "ann");
    changed.verification_code = "newer".into();
    state.apply(Event::Update(snapshot(vec![changed]), true));
    let commands = state.dispatch(Action::ConfirmVerify);
    let [Command::Verify(_, code)] = commands.as_slice() else {
        panic!("expected a verify command");
    };
    assert_eq!(code, "code-a");
}

#[test]
fn edit_draft_with_slash_text_is_not_stored() {
    let mut stored = chat("a", "ann");
    stored.draft = "a".into();
    let mut state = open(vec![stored]);
    state.dispatch(Action::EditDraft(secret("/join tnom:x")));
    let command = state.take_draft_command().expect("clears stored draft");
    let Command::Draft(_, text) = command else {
        panic!("expected a draft command");
    };
    assert_eq!(text.as_str(), "");
    assert!(state.take_draft_command().is_none());
    state.dispatch(Action::EditDraft(secret("/join tnom:xy")));
    assert!(state.take_draft_command().is_none());
    assert_eq!(state.draft("a"), "/join tnom:xy");
}

#[test]
fn a_multi_line_join_draft_is_not_stored() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("/join tnom:x\ny")));
    assert!(state.take_draft_command().is_none());
    state.dispatch(Action::EditDraft(secret("/join\ntnom:x")));
    assert!(state.take_draft_command().is_none());
}

#[test]
fn a_double_slash_draft_is_stored() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("//text")));
    assert!(state.take_draft_command().is_some());
}

#[test]
fn a_multi_line_slash_draft_is_stored() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("/x\ny")));
    assert!(state.take_draft_command().is_some());
}

#[test]
fn edit_draft_with_plain_text_is_stored_with_coalescing() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("h")));
    state.dispatch(Action::EditDraft(secret("he")));
    let command = state.take_draft_command().expect("latest draft");
    let Command::Draft(_, text) = command else {
        panic!("expected a draft command");
    };
    assert_eq!(text.as_str(), "he");
    assert!(state.take_draft_command().is_none());
}

#[test]
fn an_over_limit_draft_is_kept_in_memory_only() {
    let mut state = open(vec![chat("a", "ann")]);
    let text = "x".repeat(32769);
    state.dispatch(Action::EditDraft(secret(&text)));
    assert!(state.take_draft_command().is_none());
    assert_eq!(state.draft("a").len(), 32769);
}

#[test]
fn quit_flushes_the_last_draft_before_command_quit() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::EditDraft(secret("last")));
    let commands = state.dispatch(Action::Quit);
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, _), Command::Quit]
    ));
}

#[test]
fn open_selects_an_exact_name_then_a_unique_prefix() {
    let mut state =
        open(vec![chat("a", "ann"), chat("b", "bob"), chat("c", "bobby")]);
    state.dispatch(Action::Open("bob".into()));
    assert_eq!(state.view().active.as_deref(), Some("b"));
    state.dispatch(Action::Open("BOBB".into()));
    assert_eq!(state.view().active.as_deref(), Some("c"));
}

#[test]
fn open_with_an_ambiguous_name_selects_nothing_and_gives_a_notice() {
    let mut state =
        open(vec![chat("a", "ann"), chat("b", "bob"), chat("c", "bob")]);
    state.dispatch(Action::Open("bob".into()));
    assert_eq!(state.view().active.as_deref(), Some("a"));
    assert!(errored(&state));
    state.dispatch(Action::Open("nobody".into()));
    assert_eq!(state.view().active.as_deref(), Some("a"));
    assert!(errored(&state));
}

#[test]
fn selecting_a_chat_gives_its_draft_to_the_composer() {
    let mut stored = chat("b", "bob");
    stored.draft = "saved".into();
    let mut state = open(vec![chat("a", "ann"), stored]);
    state.take_composer_update();
    state.dispatch(Action::SelectChat("b".into()));
    assert_eq!(state.take_composer_update().unwrap().as_str(), "saved");
}

#[test]
fn other_unread_shows_one_chat_or_a_total() {
    let unread = |id: &str, label: &str, count: usize| {
        let mut view = chat(id, label);
        view.unread = count;
        view
    };
    let state = open(vec![unread("a", "ann", 9), chat("b", "bob")]);
    assert!(matches!(state.other_unread(), Unread::None));
    let state = open(vec![chat("a", "ann"), unread("b", "bob", 2)]);
    let Unread::One { label, count } = state.other_unread() else {
        panic!("expected one chat");
    };
    assert_eq!((label.as_str(), count), ("bob", 2));
    let state = open(vec![
        chat("a", "ann"),
        unread("b", "bob", 2),
        unread("c", "cid", 3),
    ]);
    assert!(matches!(state.other_unread(), Unread::Many { count: 5 }));
}

#[test]
fn mark_read_is_sent_only_when_active_at_bottom_with_unread() {
    let mut view = chat("a", "ann");
    view.unread = 1;
    view.first_unread = Some(0);
    view.messages.push(message("hi", false));
    let mut state = open(vec![view.clone()]);
    state.view_mut().at_bottom = false;
    assert!(state.dispatch(Action::MarkRead).is_empty());
    state.view_mut().at_bottom = true;
    let commands = state.dispatch(Action::MarkRead);
    assert!(matches!(commands.as_slice(), [Command::MarkRead(_)]));
    assert!(state.dispatch(Action::MarkRead).is_empty());
    state.apply(Event::Read(snapshot(vec![view])));
    assert!(!state.dispatch(Action::MarkRead).is_empty());
    let mut state = open(vec![chat("a", "ann")]);
    state.view_mut().at_bottom = true;
    assert!(state.dispatch(Action::MarkRead).is_empty());
}

#[test]
fn the_new_marker_stays_after_the_chat_is_read() {
    let mut view = chat("a", "ann");
    view.messages.push(message("old", false));
    view.messages.push(message("new", false));
    view.unread = 1;
    view.first_unread = Some(1);
    let mut state = open(vec![view.clone(), chat("b", "bob")]);
    assert_eq!(state.view().new_marker, Some(1));
    view.unread = 0;
    view.first_unread = None;
    state.apply(Event::Read(snapshot(vec![view, chat("b", "bob")])));
    assert_eq!(state.view().new_marker, Some(1));
    state.dispatch(Action::SelectChat("b".into()));
    assert_eq!(state.view().new_marker, None);
}

#[test]
fn invitation_panel_keeps_the_code_until_closed() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Invitation(
        secret("tnom:code"),
        snapshot(vec![chat("a", "ann")]),
    ));
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), true));
    assert!(matches!(&state.view().panel, Panel::Invitation(code)
        if code.as_str() == "tnom:code"));
    state.dispatch(Action::ClosePanel);
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn bound_invitation_output_discards_a_dismissed_late_result() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.bind_invitation_output(7, ViewId::MAIN, "a".into()));
    state.dismiss_invitation_output(7);
    state.apply(Event::Invitation(
        secret("tnom:late"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn bound_invitation_output_closes_only_its_own_code() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.bind_invitation_output(7, ViewId::MAIN, "a".into()));
    state.apply(Event::Invitation(
        secret("tnom:code"),
        snapshot(vec![chat("a", "ann")]),
    ));
    state.dismiss_invitation_output(9);
    assert!(matches!(state.view().panel, Panel::Invitation(_)));
    state.dismiss_invitation_output(7);
    assert!(matches!(state.view().panel, Panel::None));
    state.apply(Event::Invitation(
        secret("tnom:legacy"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert!(matches!(&state.view().panel, Panel::Invitation(code)
        if code.as_str() == "tnom:legacy"));
}

#[test]
fn bound_invitation_output_does_not_follow_a_chat_switch() {
    let chats = vec![chat("a", "ann"), chat("b", "bob")];
    let mut state = open(chats.clone());
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.bind_invitation_output(7, ViewId::MAIN, "a".into()));
    state.dispatch(Action::SelectChat("b".into()));
    state.apply(Event::Invitation(secret("tnom:late"), snapshot(chats)));
    assert!(matches!(state.view().panel, Panel::None));
    assert_eq!(state.view().active.as_deref(), Some("b"));
}

#[test]
fn bound_invitation_output_failure_does_not_hide_a_later_code() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.bind_invitation_output(7, ViewId::MAIN, "a".into()));
    state.dismiss_invitation_output(7);
    state.apply(Event::Failed(false, "Could not make invitation"));
    state.apply(Event::Invitation(
        secret("tnom:legacy"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert!(matches!(state.view().panel, Panel::Invitation(_)));
}

#[test]
fn bound_invitation_output_never_opens_under_a_lock() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.bind_invitation_output(7, ViewId::MAIN, "a".into()));
    state.phase = Phase::Locked { first: false };
    state.apply(Event::Invitation(
        secret("tnom:late"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn unavailable_debug_gives_a_notice_and_keeps_state() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Debug);
    assert!(matches!(state.view().panel, Panel::None));
    assert!(errored(&state));
    let mut state = AppState::new(false, PathBuf::from("/p"), true);
    state.apply(Event::Ready(snapshot(vec![chat("a", "ann")])));
    state.dispatch(Action::Debug);
    assert!(matches!(state.view().panel, Panel::Debug));
}

#[test]
fn chat_actions_need_an_active_chat() {
    let mut state = open(Vec::new());
    for action in [
        Action::Rename("x".into()),
        Action::Search("x".into()),
        Action::ShowVerify(None),
        Action::Send(secret("x")),
    ] {
        state.notice = None;
        assert!(state.dispatch(action).is_empty());
        assert!(errored(&state));
    }
}

#[test]
fn rename_refused_by_the_worker_reports_the_failure() {
    let mut state = open(vec![chat("a", "ann")]);
    let commands = state.dispatch(Action::Rename("x".into()));
    assert!(matches!(commands.as_slice(), [Command::Rename(_, _)]));
    state.apply(Event::Failed(false, "Action could not complete"));
    assert!(errored(&state));
    assert_eq!(state.snapshot.chats[0].label, "ann");
}

#[test]
fn help_for_one_command_shows_only_that_command() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Help(Some("verify".into())));
    let Panel::Help(lines) = &state.view().panel else {
        panic!("expected help");
    };
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("/verify"));
    state.dispatch(Action::Help(Some("nope".into())));
    assert!(errored(&state));
}

#[test]
fn a_failed_unlock_returns_to_the_locked_phase() {
    let mut state = AppState::new(false, PathBuf::from("/missing"), false);
    state.apply(Event::Failed(true, "Unlock or setup failed"));
    assert!(matches!(state.phase, Phase::Locked { .. }));
    assert!(errored(&state));
}

#[test]
fn a_busy_profile_shows_the_busy_text() {
    let mut state = AppState::new(false, PathBuf::from("/x"), false);
    state.apply(Event::UnlockFailed(UnlockFailure::Busy));
    assert_eq!(
        notice(&state),
        "The profile is open in another client; close it first"
    );
    assert_eq!(state.unlock_failure, Some(UnlockFailure::Busy));
    assert_eq!(state.startup_failures, 1);
    assert!(matches!(state.phase, Phase::Locked { .. }));
}

#[test]
fn a_wrong_password_keeps_the_old_text() {
    let mut state = AppState::new(false, PathBuf::from("/x"), false);
    state.apply(Event::UnlockFailed(UnlockFailure::Password));
    assert_eq!(notice(&state), "Unlock or setup failed");
    assert_eq!(state.unlock_failure, Some(UnlockFailure::Password));
    state.apply(Event::UnlockFailed(UnlockFailure::Other));
    assert_eq!(state.unlock_failure, Some(UnlockFailure::Other));
    assert_eq!(state.startup_failures, 2);
    assert!(errored(&state));
}

#[test]
fn search_is_case_insensitive_for_unicode() {
    let messages = [message("сказал привет!", false)];
    let hits = find(&messages, "ПРИВЕТ");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message, 0);
    let start = hits[0].start;
    assert!(messages[0].text[start..].starts_with("привет"));
}

#[test]
fn search_skips_events() {
    let mut line = message("bob joined", false);
    line.event = Some("bob joined".into());
    let messages = [line, message("hi bob", false)];
    let hits = find(&messages, "bob");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].message, 1);
}

#[test]
fn search_finds_each_hit_and_an_empty_query_finds_nothing() {
    let messages = [message("aa a", false), message("b", true)];
    assert_eq!(find(&messages, "a").len(), 3);
    assert!(find(&messages, "").is_empty());
    assert!(find(&messages, "zzz").is_empty());
}

#[test]
fn search_next_and_previous_wrap_around() {
    let mut view = chat("a", "ann");
    view.messages.push(message("x", false));
    view.messages.push(message("x", true));
    let mut state = open(vec![view]);
    state.dispatch(Action::Search("x".into()));
    let current = |s: &AppState| s.view().search.as_ref().unwrap().current;
    assert_eq!(current(&state), 1);
    state.dispatch(Action::SearchNext);
    assert_eq!(current(&state), 0);
    state.dispatch(Action::SearchPrevious);
    assert_eq!(current(&state), 1);
    state.dispatch(Action::ClosePanel);
    assert!(state.view().search.is_none());
}

#[test]
fn a_session_reaches_stopped_after_quit() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("profile");
    let mut session = im_app::session::Session::new(path, false).unwrap();
    assert!(matches!(session.state.phase, Phase::Locked { first: true }));
    session.perform(Action::Quit);
    for _ in 0..500 {
        session.tick();
        if matches!(session.state.phase, Phase::Stopped) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the worker did not stop");
}

#[test]
fn stats_update_the_debug_data() {
    let mut state = AppState::new(false, PathBuf::from("/p"), true);
    state.apply(Event::Synced(25));
    state.apply(Event::Failed(false, "Service quota reached"));
    let debug = state.debug.as_ref().unwrap();
    assert_eq!(debug.last_sync_ms, Some(25));
    assert_eq!(debug.errors, ["Service quota reached"]);
}

#[test]
fn stats_keep_only_recent_errors() {
    let mut state = AppState::new(false, PathBuf::from("/p"), true);
    for _ in 0..20 {
        state.apply(Event::Failed(false, "Service quota reached"));
    }
    assert_eq!(state.debug.as_ref().unwrap().errors.len(), 8);
}

#[test]
fn stats_are_ignored_without_debug() {
    let mut state = AppState::new(false, PathBuf::from("/p"), false);
    state.apply(Event::Synced(25));
    assert!(state.debug.is_none());
}

#[test]
fn a_new_chat_gives_a_notice_and_a_lasting_mark() {
    let mut state = open(vec![chat("a", "ann")]);
    state.notice = None;
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
        true,
    ));
    assert_eq!(notice(&state), "New chat with bob");
    assert_eq!(
        state.notice.as_ref().unwrap().hint,
        Some("Ctrl-O opens chats")
    );
    assert!(state.is_new("b"));
    state.notice = None;
    let Unread::One { label, count } = state.other_unread() else {
        panic!("expected one chat");
    };
    assert_eq!((label.as_str(), count), ("bob", 0));
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
        true,
    ));
    assert!(state.notice.is_none());
    assert!(state.is_new("b"));
}

#[test]
fn opening_a_new_chat_clears_its_mark() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
        true,
    ));
    state.dispatch(Action::SelectChat("b".into()));
    assert!(!state.is_new("b"));
    assert!(matches!(state.other_unread(), Unread::None));
}

#[test]
fn chats_that_exist_at_unlock_are_not_new() {
    let state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    assert!(!state.is_new("b"));
    assert!(matches!(state.other_unread(), Unread::None));
}

#[test]
fn a_chat_from_your_own_join_is_not_new() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Imported(
        "b".into(),
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
    ));
    assert!(!state.is_new("b"));
    assert_eq!(state.view().active.as_deref(), Some("b"));
    assert!(notice(&state).contains("accepted"));
}

#[test]
fn a_first_chat_opens_and_is_reported() {
    let mut state = open(Vec::new());
    state.notice = None;
    state.apply(Event::Update(snapshot(vec![chat("b", "bob")]), true));
    assert_eq!(state.view().active.as_deref(), Some("b"));
    assert!(notice(&state).contains("bob"));
    assert!(!state.is_new("b"));
}

#[test]
fn several_new_chats_add_to_the_total() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut noisy = chat("b", "bob");
    noisy.unread = 2;
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), noisy, chat("c", "cid")]),
        true,
    ));
    assert!(matches!(state.other_unread(), Unread::Many { count: 3 }));
}

#[test]
fn text_with_an_invitation_code_is_not_stored() {
    let voucher = im_wire::voucher::VoucherCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        right: Fixed([2; 32]),
    }
    .encode();
    let bare = voucher.as_str();
    for text in [
        " /join tnom:x".to_owned(),
        "/JOIN tnom:x".to_owned(),
        bare.to_owned(),
        format!("\n {bare}"),
    ] {
        let text = text.as_str();
        let mut state = open(vec![chat("a", "ann")]);
        state.dispatch(Action::EditDraft(secret(text)));
        assert!(state.take_draft_command().is_none(), "{text:?}");
    }
}

#[test]
fn a_sync_problem_keeps_the_waiting_text() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(!state.dispatch(Action::Send(secret("one"))).is_empty());
    state.apply(Event::Problem("Service quota reached"));
    assert!(errored(&state));
    assert_eq!(shown(&state), [("one".into(), true, Delivery::Queued)]);
}

#[test]
fn a_pending_chat_is_marked_when_it_becomes_ready() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut waiting = chat("b", "new chat");
    waiting.setup = Setup::Pending;
    state.notice = None;
    state.apply(Event::Invitation(
        secret("tnom:code"),
        snapshot(vec![chat("a", "ann"), waiting]),
    ));
    assert!(!state.is_new("b"));
    assert!(!notice(&state).contains("New chat"));
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
        true,
    ));
    assert!(state.is_new("b"));
    assert!(notice(&state).contains("bob"));
}

fn member(byte: u8, name: &str, own: bool) -> MemberView {
    MemberView {
        id: MemberId(Fixed([byte; 32])),
        name: name.into(),
        own_name: None,
        alias: None,
        name_clash: false,
        role: Role::Member,
        verified: false,
        own,
        code: format!("code-{name}"),
        devices: 1,
        access: true,
    }
}

fn group(role: Role, rights: u8) -> ChatView {
    let mut view = chat("g", "Team");
    view.kind = GroupKind::Group;
    view.title = "Team".into();
    view.role = Some(role);
    view.rights = Rights(rights);
    view.members = vec![
        member(1, "fox-owl", false),
        member(2, "fox-cat", false),
        member(3, "bee-dog", true),
    ];
    view
}

#[test]
fn member_names_resolve_by_unique_prefix() {
    let mut state = open(vec![group(Role::Admin, Rights::ALL)]);
    let commands = state.dispatch(Action::Remove("fox".into()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "More than one member has this name");
    assert!(errored(&state));
    let commands = state.dispatch(Action::Remove("zz".into()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "No member has this name");
    let commands = state.dispatch(Action::Remove("FOX-O".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::Remove(chat, id)]
            if chat == "g" && *id == MemberId(Fixed([1; 32]))
    ));
    let commands =
        state.dispatch(Action::SetRole("fox-cat".into(), Role::Reader));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetRole(_, id, Role::Reader)]
            if *id == MemberId(Fixed([2; 32]))
    ));
}

#[test]
fn a_reader_sees_no_send_suggestion_and_send_is_refused() {
    let mut state = open(vec![group(Role::Reader, 0)]);
    let place = state.place();
    assert!(place.group);
    assert_eq!(place.rights, Rights(0));
    let commands = state.dispatch(Action::Send(secret("hello")));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "You do not have this right");
}

#[test]
fn group_panels_open_in_a_group() {
    let mut state = open(vec![group(Role::Owner, Rights::ALL)]);
    state.dispatch(Action::ShowMembers);
    assert!(matches!(state.view().panel, Panel::Members));
    state.dispatch(Action::ShowRequests);
    assert!(matches!(state.view().panel, Panel::Requests));
    state.dispatch(Action::ShowInvites);
    assert!(matches!(state.view().panel, Panel::Invites));
    let commands = state.dispatch(Action::Link { uses: 3, days: 2 });
    let [Command::CreateInvite(_, options)] = commands.as_slice() else {
        panic!("expected an invitation");
    };
    // A link always waits for approval.
    assert!(options.approval);
    assert_eq!(options.uses, 3);
}

#[test]
fn an_import_of_a_known_group_opens_it_with_a_fitting_notice() {
    let ready = group(Role::Member, Rights::SEND);
    let mut state = open(vec![ready.clone()]);
    state.apply(Event::Imported("g".into(), snapshot(vec![ready])));
    let text = &state.notice.as_ref().expect("notice").text;
    assert!(text.contains("already"), "{text}");
    let mut waiting = group(Role::Member, Rights::SEND);
    waiting.setup = Setup::Pending;
    let mut state = open(vec![waiting.clone()]);
    state.apply(Event::Imported("g".into(), snapshot(vec![waiting])));
    let text = &state.notice.as_ref().expect("notice").text;
    assert!(text.contains("Waiting to join"), "{text}");
}

#[test]
fn rights_change_from_the_current_admin_rights() {
    let mut view = group(Role::Owner, Rights::ALL);
    view.admin_rights = Rights(Rights::SEND | Rights::REMOVE);
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::Rights(vec![
        (true, Rights::INVITE),
        (false, Rights::REMOVE),
    ]));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetAdminRights(_, rights)]
            if *rights == Rights(Rights::SEND | Rights::INVITE)
    ));
}

#[test]
fn verify_names_a_member_in_a_group() {
    let mut state = open(vec![group(Role::Member, Rights::SEND)]);
    state.dispatch(Action::ShowVerify(Some("fox-c".into())));
    let Panel::Verify { code, member, .. } = &state.view().panel else {
        panic!("expected the verify panel");
    };
    assert_eq!(code, "code-fox-cat");
    assert_eq!(*member, Some(MemberId(Fixed([2; 32]))));
    let commands = state.dispatch(Action::ConfirmVerify);
    assert!(matches!(
        commands.as_slice(),
        [Command::VerifyMember(_, id, code)]
            if *id == MemberId(Fixed([2; 32])) && code == "code-fox-cat"
    ));
}

#[test]
fn a_new_enrollment_secret_goes_to_the_worker() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::ShowEnroll);
    assert!(matches!(state.view().panel, Panel::Enroll));
    let commands = state.dispatch(Action::Enroll(Fixed([3; 32])));
    assert!(matches!(
        commands.as_slice(),
        [Command::Enroll(token)] if *token == Fixed([3; 32])
    ));
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn a_member_is_found_by_alias_and_not_by_own_name() {
    let mut view = group(Role::Admin, Rights::ALL);
    view.members[0].alias = Some("Boss".into());
    view.members[1].own_name = Some("Anna".into());
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::Remove("boss".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::Remove(_, id)] if *id == MemberId(Fixed([1; 32]))
    ));
    let commands = state.dispatch(Action::Remove("Anna".into()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "No member has this name");
    let commands = state
        .dispatch(Action::Alias("fox-owl".into(), Some("Chef".into())));
    assert!(matches!(
        commands.as_slice(),
        [Command::Alias(chat, id, Some(name))]
            if chat == "g"
                && *id == MemberId(Fixed([1; 32]))
                && name == "Chef"
    ));
}

#[test]
fn the_name_warning_is_shown_as_a_notice() {
    let mut state = open(vec![group(Role::Member, Rights::SEND)]);
    let commands = state.dispatch(Action::SetName(Some("anna".into())));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetName(chat, Some(name))]
            if chat == "g" && name == "anna"
    ));
    state.apply(Event::Named(
        vec!["Work".into()],
        snapshot(vec![group(Role::Member, Rights::SEND)]),
    ));
    assert!(notice(&state).contains("Work"));
    assert!(errored(&state));
    state.apply(Event::Named(
        Vec::new(),
        snapshot(vec![group(Role::Member, Rights::SEND)]),
    ));
    assert!(!errored(&state));
}

#[test]
fn title_needs_edit() {
    let mut state = open(vec![group(Role::Member, Rights::SEND)]);
    assert!(state.dispatch(Action::Title("X".into())).is_empty());
    assert_eq!(notice(&state), "You do not have this right");
    let mut state = open(vec![group(Role::Admin, Rights::ALL)]);
    let commands = state.dispatch(Action::Title("X".into()));
    assert!(
        matches!(commands.as_slice(), [Command::Title(_, t)] if t == "X")
    );
}

#[test]
fn delete_message_needs_the_right_for_another_message() {
    let mut view = group(Role::Member, Rights::SEND);
    view.messages = vec![message("mine", true), message("theirs", false)];
    view.messages[1].can_delete = false;
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::DeleteMessage("theirs".into()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "You do not have this right");
    let commands = state.dispatch(Action::DeleteMessage("mine".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::DeleteMessage(chat, id)] if chat == "g" && id == "mine"
    ));
}

fn server_code(endpoint: &str) -> ServerCode {
    ServerCode {
        connection: ConnectionInfo {
            endpoint: endpoint.into(),
            pin: Fixed([1; 32]),
        },
        enrollment: Fixed([3; 32]),
    }
}

#[test]
fn a_server_code_for_another_server_is_refused() {
    let mut state = open(vec![]);
    let commands =
        state.dispatch(Action::EnrollCode(server_code("other.example:1")));
    assert!(commands.is_empty());
    assert!(errored(&state));
    assert_eq!(notice(&state), "This server code is for another server");
}

#[test]
fn a_server_code_for_this_server_enrolls() {
    let mut state = open(vec![]);
    let commands =
        state.dispatch(Action::EnrollCode(server_code("127.0.0.1:7443")));
    assert!(matches!(
        commands.as_slice(),
        [Command::Enroll(token)] if *token == Fixed([3; 32])
    ));
}

fn ant_and_bee(rights: u8) -> ChatView {
    let mut view = group(Role::Admin, rights);
    view.members = vec![
        member(1, "ant", false),
        member(2, "bee", false),
        member(3, "own", true),
    ];
    view.members[1].alias = Some("ant".into());
    view
}

#[test]
fn a_role_change_by_id_works_when_an_alias_equals_a_name() {
    let mut state = open(vec![ant_and_bee(Rights::ALL)]);
    assert!(state
        .dispatch(Action::SetRole("ant".into(), Role::Admin))
        .is_empty());
    assert_eq!(notice(&state), "More than one member has this name");
    let ant = MemberId(Fixed([1; 32]));
    let commands =
        state.dispatch(Action::SetRoleOf(ant.clone(), Role::Admin));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetRole(chat, id, Role::Admin)]
            if chat == "g" && *id == ant
    ));
}

#[test]
fn remove_by_id_needs_the_right() {
    let ant = MemberId(Fixed([1; 32]));
    let mut state = open(vec![ant_and_bee(Rights::SEND)]);
    let commands = state.dispatch(Action::RemoveMember(ant.clone()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "You do not have this right");
    let mut state = open(vec![ant_and_bee(Rights::ALL)]);
    let commands = state.dispatch(Action::RemoveMember(ant.clone()));
    assert!(matches!(
        commands.as_slice(),
        [Command::Remove(chat, id)] if chat == "g" && *id == ant
    ));
}

#[test]
fn an_alias_and_a_verify_panel_work_by_id() {
    let bee = MemberId(Fixed([2; 32]));
    let mut state = open(vec![ant_and_bee(0)]);
    let commands =
        state.dispatch(Action::AliasOf(bee.clone(), Some("Bea".into())));
    assert!(matches!(
        commands.as_slice(),
        [Command::Alias(_, id, Some(alias))]
            if *id == bee && alias == "Bea"
    ));
    state.dispatch(Action::ShowVerifyMember(bee.clone()));
    let Panel::Verify { code, member, .. } = &state.view().panel else {
        panic!("no verify panel");
    };
    assert_eq!(code, "code-bee");
    assert_eq!(member.as_ref(), Some(&bee));
}

#[test]
fn an_unknown_member_id_fails() {
    let nobody = MemberId(Fixed([9; 32]));
    for action in [
        Action::SetRoleOf(nobody.clone(), Role::Reader),
        Action::RemoveMember(nobody.clone()),
        Action::AliasOf(nobody.clone(), None),
        Action::ShowVerifyMember(nobody.clone()),
    ] {
        let mut state = open(vec![ant_and_bee(Rights::ALL)]);
        assert!(state.dispatch(action).is_empty());
        assert_eq!(notice(&state), "No member has this name");
        assert!(errored(&state));
    }
}

#[test]
fn an_own_name_equal_to_the_shown_name_is_left_out() {
    use im_app::text::own_name_beside;
    assert_eq!(own_name_beside("Ann", Some("Ann"), false), None);
    assert_eq!(own_name_beside("Ann", Some("Ann"), true), Some("Ann"));
    assert_eq!(own_name_beside("Ann", Some("ann"), false), Some("ann"));
    // a Cyrillic "А" looks the same and is another name
    assert_eq!(own_name_beside("Ann", Some("Аnn"), false), Some("Аnn"));
    assert_eq!(own_name_beside("Ann", None, false), None);
}

#[test]
fn member_hint_marks_a_clash() {
    use im_app::text::member_hint;
    assert_eq!(member_hint(Some("Ann"), true).as_deref(), Some("~Ann!"));
    assert_eq!(member_hint(Some("Ann"), false).as_deref(), Some("~Ann"));
    assert_eq!(member_hint(None, false), None);
}

#[test]
fn only_a_new_snapshot_changes_the_generation() {
    let mut state = AppState::new(false, PathBuf::from("/p"), false);
    let start = state.generation();
    state.apply(Event::Ready(Snapshot {
        has_self: true,
        has_access: true,
        chats: vec![chat("a", "Alice")],
        own_label: String::new(),
        server: String::new(),
        gateways: Vec::new(),
        last_chat: None,
        code_warning: true,
        devices: Vec::new(),
        link: None,
        link_sas: None,
        removed: false,
        self_log_closed: false,
        removal_lost: None,
        returning: 0,
        replaced: false,
        guide: None,
        returns: Vec::new(),
        transfers: Vec::new(),
        history: None,
    }));
    let ready = state.generation();
    assert_ne!(ready, start);
    state.apply(Event::Synced(12));
    assert_eq!(state.generation(), ready);
}

#[test]
fn device_link_asks_for_the_password() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(state.dispatch(Action::StartLink).is_empty());
    assert!(matches!(state.view().panel, Panel::LinkPassword));
    let commands = state
        .dispatch(Action::LinkPassword(Zeroizing::new("pw".to_owned())));
    assert!(matches!(
        commands.as_slice(),
        [Command::LinkDevice(ViewId::MAIN, password)]
            if password.as_str() == "pw"
    ));
    assert!(matches!(state.view().panel, Panel::Devices));
    state.dispatch(Action::ShowDevices);
    assert!(matches!(state.view().panel, Panel::Devices));
}

#[test]
fn link_authorization_is_scoped_and_only_one_can_run() {
    let mut state = open(vec![chat("a", "ann")]);
    let other = state.add_view(false);
    let commands = state.dispatch_in(
        other,
        Action::LinkPassword(Zeroizing::new("secret".into())),
    );
    assert!(matches!(commands.as_slice(),
        [Command::LinkDevice(view, _)] if *view == other));
    state.apply(Event::Failed(false, "Another operation"));
    assert!(state.view_of(other).unwrap().link_pending);
    assert!(state
        .dispatch(Action::LinkPassword(Zeroizing::new("other".into())))
        .is_empty());
    state.apply(Event::LinkFailed(other, "Wrong password"));
    assert!(!state.view_of(other).unwrap().link_pending);
    assert_eq!(
        state.view_of(other).unwrap().link_error,
        Some("Wrong password")
    );
    assert_ne!(state.view().link_error, Some("Wrong password"));
    assert_eq!(
        state
            .dispatch_in(
                other,
                Action::LinkPassword(Zeroizing::new("retry".into()))
            )
            .len(),
        1
    );
    state.apply(Event::LinkCode(
        other,
        Zeroizing::new("code".into()),
        state.snapshot.clone(),
    ));
    assert!(!state.view_of(other).unwrap().link_pending);
    assert!(state.view_of(other).unwrap().link_error.is_none());
}

#[test]
fn device_join_and_link_events_open_the_devices_panel() {
    let mut state = open(vec![chat("a", "ann")]);
    let commands = state.dispatch(Action::JoinDevice {
        code: Zeroizing::new("im2:abc".to_owned()),
        name: "phone".into(),
    });
    assert!(matches!(
        commands.as_slice(),
        [Command::JoinDevice(code, name)]
            if code.as_str() == "im2:abc" && name == "phone"
    ));
    let snapshot = state.snapshot.clone();
    state.apply(Event::LinkSas("fox-cat".into(), snapshot.clone()));
    assert!(matches!(state.view().panel, Panel::Devices));
    state.apply(Event::LinkCode(
        ViewId::MAIN,
        Zeroizing::new("c".into()),
        snapshot,
    ));
    assert!(matches!(state.view().panel, Panel::Devices));
}

fn requested(name: &str, sas: &str) -> Snapshot {
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.link = Some(LinkView {
        code: None,
        request: Some((name.into(), sas.into())),
        expires_at: u64::MAX,
    });
    shot
}

#[test]
fn a_link_request_opens_devices_with_its_code() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(requested("Phone", "123 456"), true));
    assert!(matches!(state.view().panel, Panel::Devices));
    let text = notice(&state);
    assert!(text.contains("Phone") && text.contains("123 456"), "{text}");
    // the same request at the next sync does not open it again.
    state.dispatch(Action::ClosePanel);
    state.apply(Event::Update(requested("Phone", "123 456"), true));
    assert!(matches!(state.view().panel, Panel::None));
}

#[test]
fn confirm_needs_a_waiting_request() {
    let mut state = open(vec![chat("a", "ann")]);
    assert!(state.dispatch(Action::ConfirmLink(true)).is_empty());
    assert!(errored(&state));
    state.apply(Event::Update(requested("Phone", "123 456"), true));
    let commands = state.dispatch(Action::ConfirmLink(true));
    assert!(matches!(commands.as_slice(), [Command::ConfirmLink(true)]));
}

#[test]
fn a_confirmed_link_names_the_device() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::LinkDone(true, "Phone".into(), snapshot(vec![])));
    assert!(notice(&state).contains("Phone is linked"));
    state.apply(Event::LinkDone(false, "Phone".into(), snapshot(vec![])));
    assert!(notice(&state).contains("Phone was not linked"));
}

#[test]
fn a_profile_with_no_self_group_answers_the_no_access_text() {
    let text =
        "You have no access to this server. Ask a member for access.";
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(
        Snapshot {
            has_self: false,
            has_access: false,
            ..snapshot(vec![chat("a", "ann")])
        },
        false,
    ));
    for action in [
        Action::Contact(direct()),
        Action::CreateGroup("Team".into()),
        Action::StartLink,
    ] {
        state.notice = None;
        assert!(state.dispatch(action).is_empty());
        assert_eq!(notice(&state), text);
    }
    assert!(!matches!(state.view().panel, Panel::LinkPassword));
}

#[test]
fn a_chat_with_no_access_answers_the_no_access_text_on_invite() {
    let text =
        "You have no access to this server. Ask a member for access.";
    let mut team = chat("g", "Team");
    team.kind = GroupKind::Group;
    team.role = Some(Role::Owner);
    team.rights = Rights(Rights::ALL);
    team.can_create = false;
    let mut state = open(vec![team]);
    state.dispatch(Action::SelectChat("g".into()));
    assert!(state.dispatch(Action::Invite).is_empty());
    assert_eq!(notice(&state), text);
    state.notice = None;
    assert!(state.dispatch(Action::Link { uses: 1, days: 1 }).is_empty());
    assert_eq!(notice(&state), text);
}

fn ask_view(id: &str, from: &str, offer: bool, mine: bool) -> AskView {
    AskView {
        id: Fixed([id.as_bytes()[0]; 32]),
        from: MemberId(Fixed([1; 32])),
        to: MemberId(Fixed([3; 32])),
        from_name: from.into(),
        to_name: "bee-dog".into(),
        pin: None,
        end: None,
        mine,
        offer,
        made_at: 10,
    }
}

#[test]
fn an_ask_goes_to_a_member_who_names_access() {
    let mut state = open(vec![group(Role::Member, 0)]);
    let commands = state.dispatch(Action::AskAccess("fox-owl".into()));
    assert!(matches!(&commands[..], [Command::AskAccess(chat, _)]
        if chat == "g"));
    // the own entry is no target
    let commands = state.dispatch(Action::AskAccess("bee-dog".into()));
    assert!(commands.is_empty());
}

#[test]
fn an_ask_to_an_old_peer_shows_the_reason_at_once() {
    let mut view = group(Role::Member, 0);
    view.members[0].access = false;
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::AskAccess("fox-owl".into()));
    assert!(commands.is_empty());
    assert_eq!(notice(&state), "This member's app cannot give access yet");
    assert!(errored(&state));
}

#[test]
fn an_offer_without_access_shows_the_no_access_text() {
    let mut view = group(Role::Member, 0);
    view.can_create = false;
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::OfferAccess("fox-owl".into()));
    assert!(commands.is_empty());
    assert_eq!(
        notice(&state),
        "You have no access to this server. Ask a member for access."
    );
}

#[test]
fn an_access_failure_keeps_its_chat_after_navigation_and_can_be_dismissed()
{
    let mut state = open(vec![chat("a", "Alpha"), chat("b", "Beta")]);
    state.dispatch(Action::SelectChat("b".into()));
    state.apply(Event::AccessAnswerFailed("a".into(), "Access failed"));
    assert!(state.notice_of(ViewId::MAIN).is_none());
    state.dispatch(Action::SelectChat("a".into()));
    assert_eq!(
        state.notice_of(ViewId::MAIN).unwrap().text,
        "Access failed"
    );
    state.dispatch(Action::DismissNotice);
    assert!(state.notice_of(ViewId::MAIN).is_none());
    state.dispatch(Action::SelectChat("b".into()));
    assert!(state.notice_of(ViewId::MAIN).is_none());
}

#[test]
fn an_access_retry_clears_the_previous_error_before_its_result() {
    let mut alpha = group(Role::Member, 0);
    alpha.asks.push(ask_view("a", "User", false, false));
    let mut state = open(vec![alpha]);
    state.apply(Event::AccessAnswerFailed("g".into(), "Access failed"));
    assert!(state.notice_of(ViewId::MAIN).is_some());
    let commands = state.dispatch(Action::AnswerAsk(None, false));
    assert!(matches!(&commands[..], [Command::AnswerAsk(..)]));
    assert!(state.notice.is_none());
    state.apply(Event::Changed("Answer sent: no", state.snapshot.clone()));
    assert!(!state.notice.as_ref().unwrap().error);
}

#[test]
fn accept_answers_the_open_ask_to_this_person() {
    let mut view = group(Role::Member, 0);
    // an own ask is no ask to this person
    view.asks = vec![
        ask_view("a", "bee-dog", false, true),
        ask_view("b", "fox-owl", false, false),
    ];
    let mut state = open(vec![view]);
    let commands = state.dispatch(Action::AnswerAsk(None, true));
    assert!(matches!(&commands[..],
        [Command::AnswerAsk(_, ask, true)] if ask.0[0] == b'b'));
    let commands = state.dispatch(Action::CancelAsk);
    assert!(matches!(&commands[..],
        [Command::CancelAsk(_, ask)] if ask.0[0] == b'a'));
}

#[test]
fn an_ask_in_another_chat_is_named_by_the_notice() {
    let other = chat("a", "Bob");
    let mut state = open(vec![other.clone(), direct_with_peer(true)]);
    state.dispatch(Action::SelectChat("a".into()));
    let mut asked = direct_with_peer(true);
    asked.asks = vec![ask_view("x", "dave", false, false)];
    state.apply(Event::Update(snapshot(vec![other, asked]), true));
    assert_eq!(
        notice(&state),
        "dave asks for access to the server in Ann"
    );
    assert!(state.dispatch(Action::AnswerAsk(None, true)).is_empty());
    assert_eq!(notice(&state), "The ask is in Ann; open it to answer");
}

#[test]
fn accept_with_no_invitation_left_fails_at_once() {
    use im_core::client::GatewayView;
    let mut asked = direct_with_peer(true);
    asked.gateway = "home".into();
    asked.asks = vec![ask_view("x", "dave", false, false)];
    let mut state = open(vec![asked.clone()]);
    let mut shot = snapshot(vec![asked]);
    shot.gateways = vec![GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: "home".into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: Some((0, 0)),
        invite_delayed: false,
        self_group: true,
    }];
    state.apply(Event::Update(shot.clone(), true));
    assert!(state.dispatch(Action::AnswerAsk(None, true)).is_empty());
    assert_eq!(
        notice(&state),
        "You have no invitations left on this server now"
    );
    // a new ask does not offer an accept that cannot work
    shot.gateways[0].invite_balance = Some((0, 1_800_000_000));
    shot.chats[0].asks.push(ask_view("y", "eve", false, false));
    state.apply(Event::Update(shot, true));
    let shown = notice(&state).to_owned();
    assert!(
        shown.starts_with("eve asks for access to the server in "),
        "{shown}"
    );
    assert!(
        shown.contains("; the next one comes on 2027-01-15"),
        "{shown}"
    );
    let hint = state.notice.as_ref().and_then(|notice| notice.hint);
    assert_eq!(hint, Some("/access refuse"));
    // a refusal spends nothing
    let commands = state.dispatch(Action::AnswerAsk(None, false));
    assert!(matches!(&commands[..], [Command::AnswerAsk(_, _, false)]));
}

#[test]
fn an_answer_without_an_ask_shows_a_notice() {
    let mut state = open(vec![group(Role::Member, 0)]);
    assert!(state.dispatch(Action::AnswerAsk(None, true)).is_empty());
    assert!(errored(&state));
    assert!(state.dispatch(Action::CancelAsk).is_empty());
}

#[test]
fn an_enrolled_profile_with_no_self_group_can_make_a_contact() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.has_self = false;
    shot.has_access = true;
    state.apply(Event::Update(shot, true));
    let commands = state.dispatch(Action::Contact(direct()));
    assert!(matches!(&commands[..], [Command::CreateContact(_)]));
}

#[test]
fn a_code_start_profile_gets_the_no_access_text_for_a_contact() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.has_self = false;
    shot.has_access = false;
    state.apply(Event::Update(shot, true));
    assert!(state.dispatch(Action::Contact(direct())).is_empty());
    assert_eq!(
        notice(&state),
        "You have no access to this server. Ask a member for access."
    );
}

#[test]
fn an_enrolled_profile_needs_a_self_group_to_link_a_device() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(
        Snapshot {
            has_self: false,
            has_access: true,
            ..snapshot(vec![chat("a", "ann")])
        },
        false,
    ));
    assert!(state.dispatch(Action::StartLink).is_empty());
    assert!(errored(&state));
}

fn direct_with_peer(access: bool) -> ChatView {
    let mut view = chat("d", "Ann");
    view.peer_access =
        Some(PeerAccess { id: MemberId(Fixed([7; 32])), access });
    view
}

#[test]
fn an_ask_in_a_direct_chat_goes_to_the_other_person() {
    let mut state = open(vec![direct_with_peer(true)]);
    for name in ["", "an"] {
        let commands = state.dispatch(Action::AskAccess(name.into()));
        assert!(matches!(&commands[..],
            [Command::AskAccess(chat, to)] if chat == "d" && to.0 .0[0] == 7));
    }
    let commands = state.dispatch(Action::OfferAccess(String::new()));
    assert!(matches!(&commands[..], [Command::OfferAccess(..)]));
    // another name is not the peer
    assert!(state.dispatch(Action::AskAccess("bob".into())).is_empty());
    assert!(errored(&state));
}

#[test]
fn an_ask_in_a_direct_chat_to_an_old_peer_shows_the_reason() {
    let mut state = open(vec![direct_with_peer(false)]);
    assert!(state.dispatch(Action::AskAccess(String::new())).is_empty());
    assert_eq!(notice(&state), "This member's app cannot give access yet");
}

#[test]
fn an_ask_in_a_group_needs_a_name() {
    let mut state = open(vec![group(Role::Member, 0)]);
    assert!(state.dispatch(Action::AskAccess(String::new())).is_empty());
    assert!(errored(&state));
}

fn enrolled_only() -> im_core::client::GatewayView {
    im_core::client::GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 0,
        name: String::new(),
        endpoint: "127.0.0.1:7443".into(),
        registered: false,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: None,
        invite_delayed: false,
        self_group: true,
    }
}

#[test]
fn an_enrolled_profile_cannot_offer_or_accept_and_gets_the_reason() {
    let text =
        "Invitations need a registration on this server; redeem a voucher";
    let mut view = group(Role::Member, 0);
    view.asks = vec![ask_view("b", "fox-owl", false, false)];
    let mut state = open(vec![view.clone()]);
    state.apply(Event::Update(
        Snapshot {
            gateways: vec![enrolled_only()],
            ..snapshot(vec![view])
        },
        false,
    ));
    assert!(state
        .dispatch(Action::OfferAccess("fox-owl".into()))
        .is_empty());
    assert_eq!(notice(&state), text);
    state.notice = None;
    assert!(state.dispatch(Action::AnswerAsk(None, true)).is_empty());
    assert_eq!(notice(&state), text);
    // a refuse and an ask need no invitation
    state.notice = None;
    assert!(!state.dispatch(Action::AnswerAsk(None, false)).is_empty());
    assert!(!state
        .dispatch(Action::AskAccess("fox-owl".into()))
        .is_empty());
}

#[test]
fn the_notice_of_an_ask_has_no_command_and_the_hint_has_it() {
    let mut state = open(vec![group(Role::Member, 0)]);
    let mut view = group(Role::Member, 0);
    view.asks = vec![ask_view("b", "fox-owl", false, false)];
    state.apply(Event::Update(snapshot(vec![view]), false));
    let shown = state.notice.as_ref().unwrap();
    assert_eq!(
        shown.text,
        "fox-owl asks for access to the server in Team"
    );
    assert!(!shown.text.contains('/'));
    assert_eq!(shown.hint, Some("/access accept or /access refuse"));
    let mut view = group(Role::Member, 0);
    view.asks = vec![ask_view("c", "fox-owl", true, true)];
    let mut state = open(vec![group(Role::Member, 0)]);
    state.apply(Event::Update(snapshot(vec![view]), false));
    let shown = state.notice.as_ref().unwrap();
    assert_eq!(shown.text, "fox-owl offers you access in Team");
}

fn home_gateway(
    registered: bool,
    balance: Option<(u32, u64)>,
) -> im_core::client::GatewayView {
    im_core::client::GatewayView {
        registered,
        can_create: true,
        invite_balance: balance,
        invite_delayed: false,
        ..enrolled_only()
    }
}

fn open_with_gateway(gateway: im_core::client::GatewayView) -> AppState {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(
        Snapshot {
            gateways: vec![gateway],
            ..snapshot(vec![chat("a", "ann")])
        },
        true,
    ));
    state
}

#[test]
fn contact_access_makes_a_personal_invitation() {
    let mut state = open_with_gateway(home_gateway(true, Some((2, 0))));
    let commands = state.dispatch(Action::ContactAccess(direct()));
    assert!(matches!(&commands[..], [Command::CreateInvitation(_)]));
}

#[test]
fn contact_access_with_no_balance_known_asks_the_core() {
    let mut state = open_with_gateway(home_gateway(true, None));
    let commands = state.dispatch(Action::ContactAccess(direct()));
    assert!(matches!(&commands[..], [Command::CreateInvitation(_)]));
}

#[test]
fn contact_access_is_refused_with_no_invitation_left() {
    let mut state =
        open_with_gateway(home_gateway(true, Some((0, 1_700_000_000))));
    assert!(state.dispatch(Action::ContactAccess(direct())).is_empty());
    assert!(errored(&state));
    assert_eq!(
        notice(&state),
        "You have no invitations left on this server now"
    );
}

#[test]
fn contact_access_is_refused_with_no_registration() {
    let mut state = open_with_gateway(home_gateway(false, None));
    assert!(state.dispatch(Action::ContactAccess(direct())).is_empty());
    assert_eq!(
        notice(&state),
        "Invitations need a registration on this server; redeem a voucher"
    );
}

#[test]
fn contact_access_with_no_access_gets_the_no_access_text() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Update(
        Snapshot { has_access: false, ..snapshot(vec![chat("a", "ann")]) },
        true,
    ));
    assert!(state.dispatch(Action::ContactAccess(direct())).is_empty());
    assert_eq!(
        notice(&state),
        "You have no access to this server. Ask a member for access."
    );
}

#[test]
fn shared_texts_hold_no_terminal_command() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::Created(
        "a".into(),
        snapshot(vec![chat("a", "ann")]),
    ));
    let notice = state.notice.as_ref().unwrap();
    assert!(!notice.text.contains('/'), "{}", notice.text);
    assert_eq!(notice.hint, Some("/invite or /link"));
    let text = im_core::client::Problem::EnrollmentRejected.description();
    state.apply(Event::Failed(false, text));
    let notice = state.notice.as_ref().unwrap();
    assert!(!notice.text.contains('/'), "{}", notice.text);
    assert_eq!(notice.hint, Some("/enroll"));
    state.apply(Event::Failed(false, im_app::worker::ACTION_FAILED));
    let notice = state.notice.as_ref().unwrap();
    assert!(!notice.text.contains('/'), "{}", notice.text);
    assert_eq!(notice.hint, Some("/status"));
}

#[test]
fn the_answer_of_a_contact_names_the_server() {
    let mut gateway = home_gateway(true, Some((2, 0)));
    gateway.name = "alpha".into();
    let mut state = open_with_gateway(gateway);
    let commands = state.dispatch(Action::ContactAccess(direct()));
    assert!(matches!(&commands[..], [Command::CreateInvitation(_)]));
    state.apply(Event::Invitation(
        secret("code"),
        snapshot(vec![chat("a", "ann")]),
    ));
    assert_eq!(notice(&state), "Code made on alpha");
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.gateways = vec![home_gateway(true, None)];
    shot.gateways[0].name = "alpha".into();
    shot.chats[0].gateway = "alpha".into();
    state.apply(Event::Created("a".into(), shot));
    assert!(notice(&state).starts_with("Group created on alpha;"));
}

#[test]
fn requests_list_shows_note_and_code() {
    use im_app::text::request_line;
    use im_core::client::RequestView;
    let mut request = RequestView {
        name: "ann".into(),
        note: Some("from work".into()),
        code: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    };
    let symbols: Vec<&str> = (0..12).map(|i| SYMBOLS[i].0).collect();
    let line = request_line(2, &request);
    assert_eq!(
        line,
        format!("2. ann  note: from work  code: {}", symbols.join(" "))
    );
    request.note = None;
    assert!(!request_line(1, &request).contains("note:"));
}

#[test]
fn a_preview_line_names_the_code_or_its_problem() {
    use im_app::text::preview_line;
    assert_eq!(preview_line(""), None);
    assert_eq!(
        preview_line("tnom:abc").as_deref(),
        Some(im_core::client::JoinProblem::Invalid.description())
    );
    // A device link code in "Enter a code" or `/join` says what it is.
    assert_eq!(
        preview_line(&link_code()).as_deref(),
        Some(im_app::commands::LINK_CODE_REFUSED)
    );
}

fn direct() -> im_core::client::NewDirect {
    im_core::client::NewDirect { name: "Ann".into(), note: None }
}

// A real code: a group code with no right, or a personal code with a
// right to the server.
fn real_code(right: bool) -> String {
    use im_core::group::contact::{ContactCode, GroupAdmission, LIFETIME};
    use im_core::group::InviteKind;
    let pin = Fixed([1; 32]);
    let expires_at = 1_800_000_000 + LIFETIME;
    let access = im_wire::AccessRight {
        endpoint: "127.0.0.1:7443".into(),
        pin: pin.clone(),
        right: Fixed([5; 32]),
        expires_at,
        chat_key: im_wire::KeyId([6; 32]),
        invite_key: im_wire::KeyId([7; 32]),
        chat_start: 11,
        invite_start: 12,
    };
    let (kind, title, admission) = if right {
        (GroupKind::Direct, None, None)
    } else {
        let admission = GroupAdmission {
            group_id: Fixed([9; 32]),
            kind: InviteKind::Link,
        };
        (GroupKind::Group, Some("Plans".into()), Some(admission))
    };
    ContactCode {
        endpoint: "127.0.0.1:7443".into(),
        pin,
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: Zeroizing::new([4; 32]),
        expires_at,
        kind,
        title,
        admission,
        right: right.then_some(access),
        note: None,
    }
    .encode()
    .unwrap()
    .to_string()
}

fn link_code() -> String {
    im_core::group::link_code::LinkCode {
        endpoint: "127.0.0.1:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: Zeroizing::new([4; 32]),
        expires_at: 1_800_000_600,
        primary: MemberId(Fixed([5; 32])),
    }
    .encode()
    .unwrap()
    .to_string()
}

fn sends(commands: &[Command]) -> bool {
    commands.iter().any(|c| matches!(c, Command::Send(_, _)))
}

fn warning(state: &AppState) -> Option<String> {
    state.view().code_confirm.as_ref().map(|c| c.warning.clone())
}

#[test]
fn a_code_in_a_chat_waits_for_a_confirm() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = real_code(false);
    let commands = state.dispatch(Action::Send(secret(&code)));
    assert!(commands.is_empty());
    assert_eq!(
        warning(&state).as_deref(),
        Some("This is an invitation code. Send it to ann?")
    );
    // The text stays in the composer: no update, and the draft is kept
    // in memory only.
    assert!(state.take_composer_update().is_none_or(|t| t.is_empty()));
    assert_eq!(state.draft("a"), code);
    let mut group = group(Role::Member, Rights::SEND);
    group.id = "g".into();
    let mut state = open(vec![group]);
    let personal = real_code(true);
    assert!(state.dispatch(Action::Send(secret(&personal))).is_empty());
    assert_eq!(
        warning(&state).as_deref(),
        Some(
            "This code gives access to your server. Anyone in the 2 \
             members of Team can use it first. Send it?"
        )
    );
}

#[test]
fn a_second_send_of_the_same_code_goes_out() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = real_code(true);
    assert!(state.dispatch(Action::Send(secret(&code))).is_empty());
    let commands = state.dispatch(Action::Send(secret(&code)));
    assert!(sends(&commands));
    assert!(warning(&state).is_none());
    // The draft write before the send has no code in it.
    for command in &commands {
        if let Command::Draft(_, text) = command {
            assert_eq!(text.as_str(), "");
        }
    }
}

#[test]
fn an_edit_clears_the_confirm() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    let code = real_code(false);
    state.dispatch(Action::Send(secret(&code)));
    state.dispatch(Action::EditDraft(secret(&format!("{code} "))));
    assert!(warning(&state).is_none());
    assert!(state.dispatch(Action::Send(secret(&code))).is_empty());
    // Esc clears it too.
    state.dispatch(Action::ClosePanel);
    assert!(warning(&state).is_none());
    assert!(state.dispatch(Action::Send(secret(&code))).is_empty());
    // A chat switch clears it, and the other chat asks again.
    state.dispatch(Action::SelectChat("b".into()));
    assert!(warning(&state).is_none());
    state.dispatch(Action::SelectChat("a".into()));
    assert!(state.dispatch(Action::Send(secret(&code))).is_empty());
    assert!(warning(&state).is_some());
    // An edit back to the same text keeps it.
    state.dispatch(Action::EditDraft(secret(&code)));
    assert!(sends(&state.dispatch(Action::Send(secret(&code)))));
}

#[test]
fn a_link_code_is_still_refused() {
    for on in [true, false] {
        let mut state = open(vec![chat("a", "ann")]);
        let mut snap = snapshot(vec![chat("a", "ann")]);
        snap.code_warning = on;
        state.apply(Event::Update(snap, false));
        let code = link_code();
        for _ in 0..2 {
            let commands = state.dispatch(Action::Send(secret(&code)));
            assert!(commands.is_empty());
            assert!(errored(&state));
            assert_eq!(
                notice(&state),
                im_app::commands::LINK_CODE_REFUSED
            );
            assert!(warning(&state).is_none());
        }
    }
}

#[test]
fn a_code_inside_a_sentence_asks_first() {
    let mut state = open(vec![chat("a", "ann")]);
    let text = format!("join us: {} see you", real_code(false));
    assert!(state.dispatch(Action::Send(secret(&text))).is_empty());
    assert!(warning(&state).is_some());
    assert!(sends(&state.dispatch(Action::Send(secret(&text)))));
}

#[test]
fn with_the_warning_off_a_code_goes_at_once() {
    for right in [false, true] {
        let mut state = open(vec![chat("a", "ann")]);
        let mut snap = snapshot(vec![chat("a", "ann")]);
        snap.code_warning = false;
        state.apply(Event::Update(snap, false));
        let code = real_code(right);
        assert!(sends(&state.dispatch(Action::Send(secret(&code)))));
        assert!(warning(&state).is_none());
    }
    // `/set code-warning on|off` writes the setting to the profile.
    let mut state = open(vec![chat("a", "ann")]);
    let im_app::commands::Parsed::Run(action) =
        im_app::commands::parse("/set code-warning on")
    else {
        panic!("expected a set");
    };
    let commands = state.dispatch(action);
    assert!(matches!(
        commands.as_slice(),
        [Command::SetCodeWarning(true)]
    ));
}

#[test]
fn the_code_warning_is_on_in_a_new_profile() {
    let state = AppState::new(false, PathBuf::from("/p/default"), false);
    assert!(state.snapshot.code_warning);
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::ShowSettings);
    let Panel::Help(lines) = &state.view().panel else {
        panic!("expected the settings");
    };
    assert_eq!(lines, &["code-warning: on".to_owned()]);
}

fn join_line(state: &AppState) -> Option<String> {
    state.view().join_confirm.as_ref().map(|c| c.line.clone())
}

fn imports(commands: &[Command]) -> bool {
    commands.iter().any(|c| matches!(c, Command::Import(_, _)))
}

#[test]
fn a_join_shows_the_code_first_and_joins_at_a_second_enter() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = secret(&real_code(false));
    let note = Some("met at the club".to_owned());
    let ask = || Action::JoinAsk(code.clone(), note.clone());
    assert!(state.dispatch(ask()).is_empty());
    assert_eq!(
        join_line(&state).as_deref(),
        Some("Group: Plans; your note: met at the club")
    );
    assert!(imports(&state.dispatch(ask())));
    assert!(join_line(&state).is_none());
    // A code that does not read joins at once, and the join tells why.
    let mut state = open(vec![chat("a", "ann")]);
    assert!(imports(
        &state.dispatch(Action::JoinAsk(secret("tnom:abc"), None))
    ));
}

#[test]
fn an_edit_esc_or_a_chat_change_clears_the_join_confirm() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    let code = real_code(false);
    let ask = || Action::JoinAsk(secret(&code), None);
    state.dispatch(ask());
    // The same text in the composer keeps it; another text drops it.
    state.dispatch(Action::EditDraft(secret(&format!("/join {code}"))));
    assert!(join_line(&state).is_some());
    state.dispatch(Action::EditDraft(secret(&format!("/join {code} x"))));
    assert!(join_line(&state).is_none());
    assert!(state.dispatch(ask()).is_empty());
    state.dispatch(Action::ClosePanel);
    assert!(join_line(&state).is_none());
    assert!(state.dispatch(ask()).is_empty());
    state.dispatch(Action::SelectChat("b".into()));
    assert!(join_line(&state).is_none());
    assert!(state.dispatch(ask()).is_empty());
    assert!(imports(&state.dispatch(ask())));
}

#[test]
fn a_chat_is_offline_only_when_its_gateway_is_down() {
    use im_core::client::{GatewayView, Problem};
    let gateway = |id, name: &str, problem| GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id,
        name: name.into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem,
        halted: None,
        halted_chat: None,
        invite_balance: None,
        invite_delayed: false,
        self_group: id == 1,
    };
    let on = |id: &str, gw: &str| {
        let mut c = chat(id, id);
        c.gateway = gw.into();
        c
    };
    let (one, two, three) = (on("a", "one"), on("b", "two"), on("c", "x"));
    let mut state = open(vec![one.clone(), two.clone(), three.clone()]);
    assert_eq!(state.chat_online(&one), None, "no sync yet");
    let mut shot = snapshot(vec![one.clone(), two.clone(), three.clone()]);
    shot.gateways = vec![
        gateway(1, "one", Some(Problem::Unavailable)),
        gateway(2, "two", None),
    ];
    state.apply(Event::Update(shot, true));
    assert_eq!(state.chat_online(&one), Some(false));
    assert_eq!(state.chat_online(&two), Some(true));
    assert_eq!(state.chat_online(&three), Some(true), "unknown gateway");
}

#[test]
fn a_group_leave_blocks_sends_until_the_worker_answers() {
    let mut state = open(vec![group(Role::Member, Rights::SEND)]);
    let commands = state.dispatch(Action::Leave { confirmed: true });
    assert!(
        matches!(commands.as_slice(), [Command::Leave(id)] if id == "g")
    );
    assert!(state.dispatch(Action::Send(secret("draft"))).is_empty());

    state.apply(Event::LeaveFailed("g".into(), "Could not leave"));
    let commands = state.dispatch(Action::Send(secret("draft")));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, _), Command::Send(id, _)] if id == "g"
    ));
}

#[test]
fn a_group_leave_blocks_previews_until_the_worker_answers() {
    let mut state = open(vec![group(Role::Member, Rights::SEND)]);
    state.dispatch(Action::EditDraft(Zeroizing::new("draft".into())));
    let commands = state.dispatch(Action::Leave { confirmed: true });
    assert!(
        matches!(commands.as_slice(), [Command::Leave(id)] if id == "g")
    );
    assert!(state
        .dispatch(Action::PreviewSend(Zeroizing::new("draft".into())))
        .is_empty());
    assert!(state.send_previews("g").is_empty());
    assert_eq!(state.draft("g"), "draft");

    state.apply(Event::LeaveFailed("g".into(), "Could not leave"));
    let commands = state
        .dispatch(Action::PreviewSend(Zeroizing::new("draft".into())));
    assert!(matches!(
        commands.as_slice(),
        [Command::Draft(_, _), Command::PreviewSend(id, _, _)] if id == "g"
    ));
}

#[test]
fn a_failed_leave_on_a_down_server_offers_the_delete_here() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::ServerDown("a".into()));
    assert_eq!(state.delete_here.as_deref(), Some("a"));
    let shown = state.notice.as_ref().expect("a question");
    assert_eq!(
        shown.text,
        "The server of ann does not answer. Delete ann on this device \
         only? The other people do not see that you left."
    );
    assert_eq!(state.delete_here_text().as_deref(), Some(&shown.text[..]));
    assert_eq!(shown.hint, Some("/leave here"));
    let commands = state.dispatch(Action::DeleteHereOf("a".into()));
    let [Command::DeleteHere(id)] = commands.as_slice() else {
        panic!("expected a delete here command");
    };
    assert_eq!(id, "a");
    assert_eq!(state.delete_here, None);
}

#[test]
fn a_typed_leave_here_acts_on_the_active_chat() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    state.dispatch(Action::SelectChat("a".into()));
    state.apply(Event::ServerDown("a".into()));
    state.dispatch(Action::SelectChat("b".into()));
    assert_eq!(state.delete_here, None, "another chat drops the question");
    let commands = state.dispatch(Action::DeleteHere);
    let [Command::DeleteHere(id)] = commands.as_slice() else {
        panic!("expected a delete here command");
    };
    assert_eq!(id, "b");
}

#[test]
fn cancel_drops_the_delete_here_question() {
    let mut state = open(vec![chat("a", "ann")]);
    state.apply(Event::ServerDown("a".into()));
    assert!(state.dispatch(Action::CancelDeleteHere).is_empty());
    assert_eq!(state.delete_here, None);
}

fn voucher() -> Zeroizing<String> {
    use im_wire::voucher::VoucherCode;
    VoucherCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        right: Fixed([2; 32]),
    }
    .encode()
}

#[test]
fn a_voucher_in_join_redeems() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = voucher();
    let commands = state.dispatch(Action::Join(code.clone(), None));
    let [Command::Redeem { code: sent }] = commands.as_slice() else {
        panic!("expected a redeem");
    };
    assert_eq!(sent, &code);
}

#[test]
fn a_typed_join_of_a_voucher_names_it_first() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = voucher();
    assert!(state
        .dispatch(Action::JoinAsk(code.clone(), None))
        .is_empty());
    let line = &state.view_in(im_app::view::ViewId::MAIN).join_confirm;
    let line = line.as_ref().expect("a confirm").line.clone();
    assert_eq!(line, "A voucher for gw.test");
    let commands = state.dispatch(Action::JoinAsk(code, None));
    assert!(matches!(&commands[..], [Command::Redeem { .. }]));
}

fn once_code() -> Zeroizing<String> {
    use im_core::group::contact::{ContactCode, GroupAdmission};
    use im_core::group::InviteKind;
    let code = ContactCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: Zeroizing::new([4; 32]),
        expires_at: u64::MAX / 2,
        kind: GroupKind::Group,
        title: Some("Team".into()),
        admission: Some(GroupAdmission {
            group_id: Fixed([8; 32]),
            kind: InviteKind::Once,
        }),
        right: None,
        note: None,
    };
    code.encode().unwrap()
}

#[test]
fn a_note_with_an_at_once_code_is_refused() {
    let mut state = open(vec![chat("a", "ann")]);
    let code = once_code();
    let commands =
        state.dispatch(Action::Join(code.clone(), Some("hi".into())));
    assert!(commands.is_empty());
    assert_eq!(
        notice(&state),
        "This code admits you at once; nobody reads a note"
    );
    let commands = state.dispatch(Action::Join(code, None));
    assert!(matches!(&commands[..], [Command::Import(_, None)]));
}

#[test]
fn accept_in_the_delay_names_its_end() {
    use im_core::client::GatewayView;
    let mut asked = direct_with_peer(true);
    asked.gateway = "home".into();
    asked.asks = vec![ask_view("x", "dave", false, false)];
    let mut state = open(vec![asked.clone()]);
    let mut shot = snapshot(vec![asked]);
    shot.gateways = vec![GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: "home".into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: Some((0, 1_800_000_000)),
        invite_delayed: true,
        self_group: true,
    }];
    state.apply(Event::Update(shot, true));
    assert!(state.dispatch(Action::AnswerAsk(None, true)).is_empty());
    let day = im_app::time::day(1_800_000_000);
    assert_eq!(
        notice(&state),
        format!("A new member can invite from {day}")
    );
}

#[test]
fn an_ask_for_a_gateway_with_a_registration_is_refused_at_once() {
    use im_core::client::GatewayView;
    let mut view = direct_with_peer(true);
    view.gateway = "home".into();
    let mut state = open(vec![view.clone()]);
    let mut shot = snapshot(vec![view]);
    shot.gateways = vec![GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: "home".into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: None,
        invite_delayed: false,
        self_group: true,
    }];
    state.apply(Event::Update(shot, true));
    assert!(state.dispatch(Action::AskAccess(String::new())).is_empty());
    assert_eq!(
        notice(&state),
        im_core::client::AccessProblem::HasAccess.description()
    );
}

fn two_devices() -> Vec<im_core::client::DeviceView> {
    use im_core::client::DeviceView;
    let device = |name: &str, this: bool, byte: u8| DeviceView {
        name: name.into(),
        this,
        primary: this,
        leaf: im_core::group::MemberId(im_wire::Fixed([byte; 32])),
        added_at: 0,
    };
    vec![device("Laptop", true, 1), device("Phone", false, 2)]
}

#[test]
fn a_remove_needs_the_password() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.devices = two_devices();
    state.apply(Event::Update(shot, true));
    assert!(state
        .dispatch(Action::StartRemove("Phone".into()))
        .is_empty());
    assert!(matches!(state.view().panel, Panel::RemovePassword));
    let commands = state
        .dispatch(Action::RemovePassword(Zeroizing::new("pw".to_owned())));
    assert!(matches!(
        commands.as_slice(),
        [Command::RemoveDevice(leaf, password)]
            if leaf.0 .0 == [2; 32] && password.as_str() == "pw"
    ));
    // an unknown name or this device asks nothing
    assert!(state
        .dispatch(Action::StartRemove("Laptop".into()))
        .is_empty());
    assert!(!matches!(state.view().panel, Panel::RemovePassword));
}

#[test]
fn the_removed_notice_shows() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.removed = true;
    state.apply(Event::Update(shot, true));
    let notice = state.notice_of(ViewId::MAIN).expect("a notice");
    assert!(
        notice.text.contains("This device was removed"),
        "{}",
        notice.text
    );
}

#[test]
fn the_self_log_notice_shows() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.self_log_closed = true;
    state.apply(Event::Update(shot.clone(), true));
    let notice = state.notice_of(ViewId::MAIN).expect("a notice");
    assert_eq!(
        notice.text,
        "This device cannot write to the log of your devices. Another \
         device may have taken it. Remove the devices that you do not \
         trust."
    );
    // it shows when it turns on, not with each snapshot
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Update(shot, true));
    assert!(state.notice_of(ViewId::MAIN).is_none());
}

#[test]
fn a_self_log_closed_by_a_send_shows_its_notice() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.self_log_closed = true;
    shot.removal_lost = Some("Laptop".into());
    // the flush of a send makes the third count
    state.apply(Event::Sent(
        "a".into(),
        Zeroizing::new("hi".to_owned()),
        shot.clone(),
    ));
    state.apply(Event::Update(shot, true));
    let notice = state.notice_of(ViewId::MAIN).expect("a notice");
    assert!(notice.text.contains("cannot write"), "{}", notice.text);
    assert!(notice.text.contains("of Laptop"), "{}", notice.text);
}

#[test]
fn the_lost_removal_notice_shows() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.removal_lost = Some("Laptop".into());
    state.apply(Event::Update(shot.clone(), true));
    let notice = state.notice_of(ViewId::MAIN).expect("a notice");
    assert_eq!(
        notice.text,
        "The removal of Laptop did not go through. Try again."
    );
    // the notice shows once
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Update(shot, true));
    assert!(state.notice_of(ViewId::MAIN).is_none());
}

#[test]
fn the_return_notice_shows() {
    let mut state = open(vec![chat("a", "ann")]);
    let back = |at| ReturnView {
        device: "Laptop".into(),
        chat: "Team".into(),
        at,
    };
    // a return of before the open shows nothing
    let mut shot = snapshot(vec![chat("a", "ann")]);
    shot.returns = vec![back(3)];
    state.apply(Event::Ready(shot.clone()));
    assert!(state.notice_of(ViewId::MAIN).is_none());
    state.apply(Event::Update(shot.clone(), true));
    assert!(state.notice_of(ViewId::MAIN).is_none());
    shot.returns.push(back(5));
    state.apply(Event::Update(shot.clone(), true));
    let notice = state.notice_of(ViewId::MAIN).expect("a notice");
    assert!(
        notice.text.contains("Laptop is back in Team"),
        "{}",
        notice.text
    );
    // the same entry shows no second notice
    state.dispatch(Action::DismissNotice);
    state.apply(Event::Update(shot, true));
    assert!(state.notice_of(ViewId::MAIN).is_none());
}

#[test]
fn a_remove_by_a_name_of_two_devices_asks_nothing() {
    let mut state = open(vec![chat("a", "ann")]);
    let mut shot = snapshot(vec![chat("a", "ann")]);
    let mut devices = two_devices();
    let mut twin = devices[1].clone();
    twin.leaf = im_core::group::MemberId(im_wire::Fixed([3; 32]));
    devices.push(twin);
    shot.devices = devices;
    state.apply(Event::Update(shot, true));
    assert!(state
        .dispatch(Action::StartRemove("Phone".into()))
        .is_empty());
    assert!(!matches!(state.view().panel, Panel::RemovePassword));
    // the screen names the device by its leaf
    let leaf = im_core::group::MemberId(im_wire::Fixed([3; 32]));
    state.dispatch(Action::StartRemoveLeaf(leaf));
    let commands = state
        .dispatch(Action::RemovePassword(Zeroizing::new("pw".to_owned())));
    assert!(matches!(
        commands.as_slice(),
        [Command::RemoveDevice(leaf, _)] if leaf.0 .0 == [3; 32]
    ));
}

#[test]
fn phone_list_does_not_mark_the_hidden_selected_chat_read() {
    let mut chat = chat("a", "ann");
    chat.unread = 1;
    chat.first_unread = Some(0);
    chat.messages.push(message("unopened", false));
    let dir = tempfile::tempdir().unwrap();
    let mut session =
        im_app::session::Session::new(dir.path().join("profile"), false)
            .unwrap();
    session.state = open(vec![chat]);
    session.state.view_mut().at_bottom = true;
    session.set_main_chat_visible(false);
    // Returning to the app makes its window active, not its hidden chat.
    session.set_interface_active(true);
    assert!(session.state.dispatch(Action::MarkRead).is_empty());
    assert_eq!(session.state.snapshot.chats[0].unread, 1);
    session.set_main_chat_visible(true);
    assert!(matches!(session.state.dispatch(Action::MarkRead).as_slice(),
        [Command::MarkRead(id)] if id == "a"));
}

#[test]
fn hidden_phone_main_does_not_block_reading_in_another_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut session =
        im_app::session::Session::new(dir.path().join("profile"), false)
            .unwrap();
    let mut other_chat = chat("b", "bob");
    other_chat.unread = 1;
    session.state = open(vec![chat("a", "ann"), other_chat]);
    session.set_main_chat_visible(false);
    let other = session.state.add_view(false);
    session.state.dispatch_in(other, Action::SelectChat("b".into()));
    session.state.view_mut_of(other).unwrap().at_bottom = true;
    assert!(matches!(
        session.state.dispatch_in(other, Action::MarkRead).as_slice(),
        [Command::MarkRead(id)] if id == "b"
    ));
}

#[test]
fn hidden_retained_interface_does_not_mark_messages_read() {
    let mut chat = chat("a", "ann");
    chat.unread = 1;
    chat.first_unread = Some(0);
    chat.messages.push(message("hidden", false));
    let dir = tempfile::tempdir().unwrap();
    let mut session =
        im_app::session::Session::new(dir.path().join("profile"), false)
            .unwrap();
    session.state = open(vec![chat.clone()]);
    session.state.view_mut().at_bottom = true;
    session.set_interface_active(false);
    session.perform(Action::MarkRead);
    assert!(matches!(
        session.state.dispatch(Action::MarkRead).as_slice(),
        [Command::MarkRead(_)]
    ));
    session.state.apply(Event::Read(snapshot(vec![chat])));
    session.set_interface_active(true);
    session.perform(Action::MarkRead);
    assert!(session.state.dispatch(Action::MarkRead).is_empty());
}

#[test]
fn no_snowflake_drops_only_snowflake() {
    use im_app::action::Action;
    use im_core::client::Bridges;
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    state.apply(Event::Bridges(Bridges::Snowflake));
    assert!(matches!(
        state.dispatch(Action::DropSnowflake).as_slice(),
        [Command::SetBridges(Bridges::Off)]
    ));
    state.apply(Event::Bridges(Bridges::Off));
    assert!(state.dispatch(Action::DropSnowflake).is_empty());
    assert_eq!(state.notice.as_ref().unwrap().text, "No Snowflake is set");
    let own = Bridges::Lines(vec!["obfs4 a".into()]);
    state.apply(Event::Bridges(own.clone()));
    assert!(state.dispatch(Action::DropSnowflake).is_empty());
    assert!(state
        .notice
        .as_ref()
        .unwrap()
        .text
        .contains("/tor no-bridges"));
    assert_eq!(state.bridges, own);
}

#[test]
fn tor_off_says_that_tor_stays() {
    use im_app::action::Action;
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    assert!(state.dispatch(Action::TorStaysOn).is_empty());
    let notice = state.notice.as_ref().unwrap();
    assert!(notice.error);
    assert!(notice.text.contains("/tor no-bridges"), "{}", notice.text);
}

#[test]
fn a_new_bridge_line_joins_the_own_lines() {
    use im_app::action::Action;
    use im_core::client::Bridges;
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    state.apply(Event::Bridges(Bridges::Snowflake));
    let commands = state.dispatch(Action::AddBridge("obfs4 a".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetBridges(Bridges::Lines(lines))] if lines == &["obfs4 a"]
    ));
    state.apply(Event::Bridges(Bridges::Lines(vec!["obfs4 a".into()])));
    let commands = state.dispatch(Action::AddBridge("webtunnel b".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::SetBridges(Bridges::Lines(lines))]
            if lines == &["obfs4 a", "webtunnel b"]
    ));
    assert_eq!(state.bridges, Bridges::Lines(vec!["obfs4 a".into()]));
}

#[test]
fn explicit_group_creation_uses_access_on_the_selected_server() {
    let mut state = open_with_gateway(home_gateway(false, None));
    state.snapshot.gateways[0].can_create = false;
    state.snapshot.has_access = false;
    let mut second = home_gateway(true, Some((2, 0)));
    second.id = 7;
    second.self_group = false;
    second.name = "Second".into();
    state.snapshot.gateways.push(second);
    let commands = state.dispatch(Action::CreateGroupOn(7, "Team".into()));
    assert!(matches!(&commands[..],
        [Command::CreateGroupOn(7, title)] if title == "Team"));
    assert!(state.group_creation_pending());
    assert!(state
        .dispatch(Action::CreateGroupOn(7, "Again".into()))
        .is_empty());
    state.apply(Event::GroupCreationFailed("Server unavailable"));
    assert!(!state.group_creation_pending());
    assert!(matches!(
        state.view().group_creation_result,
        Some(Err("Server unavailable"))
    ));
}

#[test]
fn implicit_group_creation_never_chooses_between_equal_servers() {
    let mut state = open_with_gateway(home_gateway(true, None));
    let mut second = home_gateway(true, None);
    second.id = 7;
    second.self_group = false;
    state.snapshot.gateways.push(second);
    assert!(state.dispatch(Action::CreateGroup("Team".into())).is_empty());
    assert_eq!(notice(&state), "Choose a server for this operation");
    assert!(!state.group_creation_pending());
    assert!(state
        .dispatch(Action::CreateGroupOn(99, "Missing".into()))
        .is_empty());
}

#[test]
fn explicit_invitation_uses_the_selected_servers_budget() {
    let mut state = open_with_gateway(home_gateway(true, Some((0, 0))));
    let mut second = home_gateway(true, Some((2, 0)));
    second.id = 7;
    second.self_group = false;
    state.snapshot.gateways.push(second);
    let commands = state.dispatch(Action::ContactAccessOn(7, direct()));
    assert!(matches!(&commands[..], [Command::CreateInvitationOn(7, _)]));
    assert!(state
        .dispatch(Action::ContactAccessOn(0, direct()))
        .is_empty());
}

#[test]
fn a_group_result_belongs_to_its_view_even_after_navigation() {
    let mut state = open_with_gateway(home_gateway(true, None));
    let owner = state.add_view(false);
    state.dispatch_in(owner, Action::CreateGroupOn(0, "Team".into()));
    state.cancel_group_auto_open(owner);
    state.dispatch(Action::Status);
    state.apply(Event::GroupCreationFailed("Offline"));
    assert!(matches!(
        state.view_in(owner).group_creation_result,
        Some(Err("Offline"))
    ));
    assert!(state.view_in(ViewId::MAIN).group_creation_result.is_none());
    state.dispatch_in(owner, Action::CreateGroupOn(0, "Team".into()));
    state.cancel_group_auto_open(owner);
    let mut shot = state.snapshot.clone();
    shot.chats.push(chat("made", "Team"));
    state.apply(Event::Created("made".into(), shot));
    assert!(matches!(&state.view_in(owner).group_creation_result,
        Some(Ok(id)) if id == "made"));
    assert_ne!(state.view_in(owner).active.as_deref(), Some("made"));
}

#[test]
fn a_long_note_is_refused_with_its_length() {
    use im_core::client::NewDirect;
    let mut state = open(vec![chat("one", "Ann")]);
    let new =
        |note: String| NewDirect { name: "Bob".into(), note: Some(note) };
    // 33 Cyrillic letters are 66 bytes
    let long = "я".repeat(33);
    for action in [
        Action::Contact(new(long.clone())),
        Action::Join(secret("tnom:abc"), Some(long)),
    ] {
        assert!(state.dispatch(action).is_empty());
        assert_eq!(notice(&state), "The note is too long: 66 of 64 bytes");
        assert!(errored(&state));
    }
    let bad = Action::Contact(new("a\u{202e}b".into()));
    assert!(state.dispatch(bad).is_empty());
    assert_eq!(
        notice(&state),
        "The note has a character that is not allowed"
    );
}
