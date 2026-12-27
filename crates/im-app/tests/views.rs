//! The state of more windows: each window has its own `ViewState`.
use im_app::action::Action;
use im_app::state::{AppState, Panel};
use im_app::view::ViewId;
use im_app::worker::{Command, Event};
use im_core::client::{
    ChatView, Delivery, MessageView, Setup, Snapshot, Verification,
};
use im_core::group::Rights;
use std::path::PathBuf;
use zeroize::Zeroizing;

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

fn with_text(id: &str, text: &str) -> ChatView {
    let mut chat = chat(id, id);
    chat.messages.push(MessageView {
        id: text.into(),
        outgoing: false,
        text: text.into(),
        timestamp: 1000,
        delivery: Delivery::PeerReceived,
        sender: None,
        sender_own_name: None,
        sender_clash: false,
        sender_id: None,
        deleted: false,
        can_delete: false,
        event: None,
    });
    chat
}

fn unread(id: &str) -> ChatView {
    let mut chat = chat(id, id);
    chat.unread = 2;
    chat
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

fn active(state: &AppState, id: ViewId) -> Option<String> {
    state.view_of(id).and_then(|view| view.active.clone())
}

#[test]
fn saved_messages_opens_in_its_requesting_view_once() {
    let mut state = open(vec![chat("a", "Alpha")]);
    let second = state.add_view(false);
    let commands = state.dispatch_in(second, Action::OpenSaved);
    assert!(matches!(&commands[..], [Command::OpenSaved]));
    let mut notes = chat("s", "Saved messages");
    notes.saved = true;
    state.apply(Event::Opened(
        "s".into(),
        snapshot(vec![chat("a", "Alpha"), notes]),
    ));
    assert_eq!(active(&state, second).as_deref(), Some("s"));
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    assert!(state.take_opened_chat(second));
    assert!(!state.take_opened_chat(second));
    assert!(!state.take_opened_chat(ViewId::MAIN));
}

#[test]
fn two_views_have_separate_search() {
    let mut state = open(vec![with_text("a", "x"), with_text("b", "x")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("b".into()));
    state.dispatch_in(second, Action::Search("x".into()));
    assert!(state.view_of(second).unwrap().search.is_some());
    assert!(state.view_of(ViewId::MAIN).unwrap().search.is_none());
}

#[test]
fn a_chat_shows_in_one_view() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("a".into()));
    assert_eq!(active(&state, ViewId::MAIN), None);
    assert_eq!(active(&state, second).as_deref(), Some("a"));
    assert_eq!(state.view_showing(&"a".to_owned()), Some(second));
}

#[test]
fn a_view_without_auto_select_stays_empty() {
    let mut state = open(Vec::new());
    let second = state.add_view(false);
    state.apply(Event::Update(
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
        true,
    ));
    assert_eq!(active(&state, second), None);
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
}

#[test]
fn set_auto_select_off_keeps_the_main_view_empty() {
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    state.set_auto_select(ViewId::MAIN, false);
    state.apply(Event::Ready(snapshot(vec![chat("a", "ann")])));
    assert_eq!(active(&state, ViewId::MAIN), None);
}

#[test]
fn unselect_leaves_the_view_without_a_chat() {
    let mut state = open(vec![chat("a", "ann")]);
    state.set_auto_select(ViewId::MAIN, false);
    state.dispatch(Action::Unselect);
    assert_eq!(active(&state, ViewId::MAIN), None);
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), true));
    assert_eq!(active(&state, ViewId::MAIN), None);
}

#[test]
fn mark_read_uses_the_view() {
    let mut state = open(vec![unread("a"), unread("b")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("b".into()));
    state.view_mut_of(second).unwrap().at_bottom = false;
    assert!(state.dispatch_in(second, Action::MarkRead).is_empty());
    let commands = state.dispatch_in(ViewId::MAIN, Action::MarkRead);
    assert!(matches!(commands.as_slice(),
        [Command::MarkRead(id)] if id == "a"));
}

#[test]
fn a_gone_chat_leaves_each_view() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("b".into()));
    state.apply(Event::Update(snapshot(vec![chat("a", "ann")]), true));
    assert_eq!(active(&state, second), None);
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
}

#[test]
fn an_event_panel_goes_to_the_sender_view() {
    let mut state = open(vec![chat("a", "ann")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::Contact(direct()));
    state.apply(Event::Invitation(
        Zeroizing::new("tnom:code".to_owned()),
        snapshot(vec![chat("a", "ann")]),
    ));
    let panel = &state.view_of(second).unwrap().panel;
    assert!(matches!(panel, Panel::Invitation(_)));
    let main = &state.view_of(ViewId::MAIN).unwrap().panel;
    assert!(matches!(main, Panel::None));
}

#[test]
fn sent_moves_the_view_of_the_chat_to_the_bottom() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("b".into()));
    state.dispatch_in(
        second,
        Action::Send(Zeroizing::new("hello".to_owned())),
    );
    state.view_mut_of(second).unwrap().at_bottom = false;
    state.view_mut_of(ViewId::MAIN).unwrap().at_bottom = false;
    state.take_composer_update_of(ViewId::MAIN);
    state.apply(Event::Sent(
        "b".into(),
        Zeroizing::new("hello".to_owned()),
        snapshot(vec![chat("a", "ann"), chat("b", "bob")]),
    ));
    assert!(state.view_of(second).unwrap().at_bottom);
    assert!(!state.view_of(ViewId::MAIN).unwrap().at_bottom);
    let update = state.take_composer_update_of(second);
    assert_eq!(update.as_deref().map(String::as_str), Some(""));
    assert!(state.take_composer_update_of(ViewId::MAIN).is_none());
}

#[test]
fn removing_a_view_frees_its_chat() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("b".into()));
    state.remove_view(second);
    assert!(state.view_of(second).is_none());
    assert_eq!(state.view_showing(&"b".to_owned()), None);
    state.remove_view(ViewId::MAIN);
    assert!(state.view_of(ViewId::MAIN).is_some());
}

#[test]
fn a_rename_says_so() {
    let mut state = open(vec![chat("a", "ann")]);
    state.dispatch(Action::Rename("Ann B".into()));
    state.apply(Event::Renamed(snapshot(vec![chat("a", "Ann B")])));
    let notice = state.notice.as_ref().map(|n| n.text.as_str());
    assert_eq!(notice, Some("Chat renamed on this device"));
}

#[test]
fn the_chat_of_the_main_view_is_kept_in_the_profile() {
    let mut state = open(vec![chat("a", "ann"), chat("b", "bob")]);
    // the first snapshot opens "a" in the main view.
    assert!(matches!(state.take_last_chat_command(),
        Some(Command::LastChat(Some(id))) if id == "a"));
    assert!(state.take_last_chat_command().is_none());
    state.dispatch(Action::SelectChat("b".into()));
    assert!(matches!(state.take_last_chat_command(),
        Some(Command::LastChat(Some(id))) if id == "b"));
    let second = state.add_view(false);
    state.dispatch_in(second, Action::SelectChat("a".into()));
    assert!(state.take_last_chat_command().is_none());
}

#[test]
fn a_kept_chat_is_not_written_again() {
    let mut state =
        AppState::new(false, PathBuf::from("/p/default"), false);
    let mut first = snapshot(vec![chat("a", "ann")]);
    first.last_chat = Some("a".into());
    state.apply(Event::Ready(first));
    assert!(state.take_last_chat_command().is_none());
}

fn gateway(
    name: &str,
    registered: bool,
    balance: Option<(u32, u64)>,
) -> im_core::client::GatewayView {
    im_core::client::GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: name.into(),
        endpoint: String::new(),
        registered,
        can_create: registered,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: balance,
        invite_delayed: false,
        self_group: true,
    }
}

#[test]
fn the_info_line_is_only_the_gateway_of_the_chat() {
    use im_app::text::chat_gateway_line;
    let mut on_two = chat("a", "alice");
    on_two.gateway = "two".into();
    let mut on_three = chat("b", "bob");
    on_three.gateway = "three".into();
    let mut shot = snapshot(vec![on_two.clone(), on_three.clone()]);
    shot.gateways = vec![
        gateway("one", true, Some((3, 0))),
        gateway("two", true, Some((1, 0))),
    ];
    assert_eq!(
        chat_gateway_line(&shot, &on_two),
        Some(("two".to_owned(), "1 left".to_owned()))
    );
    assert_eq!(chat_gateway_line(&shot, &on_three), None);
}

#[test]
fn a_gateway_line_says_offline() {
    use im_app::text::gateway_lines;
    use im_core::client::Problem;
    let mut down = gateway("old", true, Some((0, 0)));
    down.problem = Some(Problem::Unavailable);
    let mut shot = snapshot(Vec::new());
    shot.gateways = vec![down, gateway("new", true, Some((2, 0)))];
    let lines = gateway_lines(&shot);
    assert!(lines[0].1.starts_with("offline, "), "{}", lines[0].1);
    assert!(!lines[1].1.contains("offline"), "{}", lines[1].1);
}

#[test]
fn the_balance_text_names_the_delay() {
    use im_app::text::balance_text;
    let day = im_app::time::day(1_700_000_000);
    assert_eq!(
        balance_text(Some((0, 1_700_000_000)), true),
        Some(format!("0 left, you can invite from {day}"))
    );
    assert_eq!(
        balance_text(Some((0, 1_700_000_000)), false),
        Some(format!("0 left, next on {day}"))
    );
}

#[test]
fn the_balance_text_says_how_many_are_left() {
    use im_app::text::balance_text;
    let day = im_app::time::day(1_700_000_000);
    assert_eq!(
        balance_text(Some((0, 1_700_000_000)), false),
        Some(format!("0 left, next on {day}"))
    );
    assert_eq!(
        balance_text(Some((0, 0)), false),
        Some("0 left".to_owned())
    );
    assert_eq!(
        balance_text(Some((3, 0)), false),
        Some("3 left".to_owned())
    );
    assert_eq!(
        balance_text(Some((1, 99)), false),
        Some("1 left".to_owned())
    );
    assert_eq!(balance_text(None, false), None);
}

#[test]
fn status_shows_the_invitation_balance() {
    use im_app::text::gateway_lines;
    use im_core::client::GatewayView;
    let gateway = |name: &str, registered, balance| GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: name.into(),
        endpoint: String::new(),
        registered,
        can_create: registered,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: balance,
        invite_delayed: false,
        self_group: true,
    };
    let mut shot = snapshot(Vec::new());
    shot.gateways = vec![
        gateway("home", true, Some((3, 0))),
        gateway("work", true, Some((0, 1_700_000_000))),
        gateway("new", true, None),
        gateway("guest", false, None),
    ];
    let lines = gateway_lines(&shot);
    assert_eq!(lines.len(), 3, "a gateway with no registration is off");
    assert_eq!(lines[0], ("home".to_owned(), "3 left".to_owned()));
    // in the delay the balance is 0 and the time is its end
    assert_eq!(lines[1].0, "work");
    assert!(
        lines[1].1.starts_with("0 left, next on 2023-11-1"),
        "{}",
        lines[1].1
    );
    assert!(lines[2].1.starts_with("invitations not known"));
}

fn direct() -> im_core::client::NewDirect {
    im_core::client::NewDirect { name: "Ann".into(), note: None }
}

#[test]
fn action_forms_do_not_claim_the_visible_chat() {
    let mut state = open(vec![chat("a", "Ann"), chat("b", "Bob")]);
    let form = state.add_action_view("a".into()).unwrap();
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    assert_eq!(state.view_showing(&"a".into()), Some(ViewId::MAIN));
    assert_eq!(active(&state, form).as_deref(), Some("a"));
    state.dispatch_in(ViewId::MAIN, Action::SelectChat("b".into()));
    state.dispatch_in(ViewId::MAIN, Action::SelectChat("a".into()));
    assert_eq!(active(&state, form).as_deref(), Some("a"));
    let commands = state.dispatch_in(form, Action::Rename("New".into()));
    assert!(matches!(commands.as_slice(), [Command::Rename(id, name)]
        if id == "a" && name == "New"));
    state.remove_view(form);
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
}

#[test]
fn an_action_context_targets_another_chat_without_opening_it() {
    let mut state = open(vec![chat("a", "Ann"), chat("b", "Bob")]);
    let form = state.add_action_view("b".into()).unwrap();
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    assert_eq!(state.view_showing(&"b".into()), None);
    let commands =
        state.dispatch_in(form, Action::Leave { confirmed: true });
    assert!(
        matches!(commands.as_slice(), [Command::Leave(id)] if id == "b")
    );
    assert!(state.leave_pending("b"));
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    assert!(state.add_action_view("missing".into()).is_none());
}

fn personal_action(request: u64) -> Action {
    Action::CreatePersonalInvitation {
        request,
        server: im_core::client::ServerKey([0; 32]),
        new: im_core::client::NewDirect {
            name: "Friend".into(),
            note: Some("Hello".into()),
        },
        with_access: false,
    }
}

#[test]
fn personal_invitation_result_stays_with_its_view_and_token() {
    let mut state = open(vec![chat("a", "Alpha")]);
    state.snapshot.gateways.push(gateway("server", true, Some((2, 0))));
    let second = state.add_view(false);
    let commands = state.dispatch_in(second, personal_action(41));
    assert!(matches!(&commands[..],
        [Command::CreatePersonalInvitation { view, request: 41, .. }]
        if *view == second));
    assert!(state.personal_invitation_pending());
    assert!(!state.action_pending());
    let mut result = state.snapshot.clone();
    result.chats.push(chat("new", "Friend"));
    state.apply(Event::PersonalInvitationReady(
        second,
        41,
        "synthetic code".to_owned().into(),
        result,
    ));
    let output =
        state.view_in(second).personal_invitation.as_ref().unwrap();
    assert_eq!(
        output.code.as_deref().map(|s| s.as_str()),
        Some("synthetic code")
    );
    assert!(!output.pending);
    assert!(state.view().personal_invitation.is_none());
    assert_eq!(active(&state, ViewId::MAIN).as_deref(), Some("a"));
    assert!(active(&state, second).is_none());
    assert!(!state.personal_invitation_pending());
}

#[test]
fn dismissed_personal_invitation_cannot_open_a_new_form() {
    let mut state = open(vec![]);
    state.snapshot.gateways.push(gateway("server", true, Some((2, 0))));
    assert_eq!(state.dispatch(personal_action(11)).len(), 1);
    state.dispatch(Action::DismissPersonalInvitation(11));
    assert!(state.personal_invitation_pending());
    let mut result = state.snapshot.clone();
    result.chats.push(chat("new", "Friend"));
    state.apply(Event::PersonalInvitationReady(
        ViewId::MAIN,
        11,
        "old code".to_owned().into(),
        result,
    ));
    assert!(state.view().personal_invitation.is_none());
    assert!(state.view().active.is_none());
    assert_eq!(state.snapshot.chats.len(), 1);
    assert_eq!(state.dispatch(personal_action(12)).len(), 1);
    state.apply(Event::PersonalInvitationFailed(
        ViewId::MAIN,
        11,
        "old failure",
    ));
    assert!(state.personal_invitation_pending());
    assert_eq!(
        state.view().personal_invitation.as_ref().unwrap().request,
        12
    );
    state.apply(Event::PersonalInvitationReady(
        ViewId::MAIN,
        11,
        "late code".to_owned().into(),
        state.snapshot.clone(),
    ));
    assert!(state.personal_invitation_pending());
    assert!(state
        .view()
        .personal_invitation
        .as_ref()
        .unwrap()
        .code
        .is_none());
}

#[test]
fn personal_invitation_retry_preserves_request_ownership() {
    let mut state = open(vec![chat("a", "Alpha")]);
    state.snapshot.gateways.push(gateway("server", true, Some((2, 0))));
    state.dispatch(personal_action(7));
    assert!(state.dispatch(personal_action(7)).is_empty());
    state.apply(Event::PersonalInvitationFailed(
        ViewId::MAIN,
        7,
        "Could not connect",
    ));
    assert_eq!(
        state.view().personal_invitation.as_ref().unwrap().error,
        Some("Could not connect")
    );
    assert_eq!(state.dispatch(personal_action(7)).len(), 1);
    assert!(state
        .view()
        .personal_invitation
        .as_ref()
        .unwrap()
        .error
        .is_none());
    state.dispatch(Action::SetServerAlias(
        im_core::client::ServerKey([0; 32]),
        Some("Alias".into()),
    ));
    assert!(state.action_pending());
    state.apply(Event::PersonalInvitationFailed(
        ViewId::MAIN,
        7,
        "Could not connect",
    ));
    assert!(state.action_pending());
    assert!(!state.personal_invitation_pending());
}

#[test]
fn locking_discards_personal_invitation_output_and_ownership() {
    let mut state = open(Vec::new());
    state.snapshot.gateways.push(gateway("server", true, Some((2, 0))));
    state.dispatch(personal_action(11));
    let snapshot = state.snapshot.clone();
    state.apply(Event::Locked);
    assert!(!state.personal_invitation_pending());
    assert!(state.view().personal_invitation.is_none());
    state.apply(Event::PersonalInvitationReady(
        ViewId::MAIN,
        11,
        "late synthetic code".to_owned().into(),
        snapshot,
    ));
    assert!(state.view().personal_invitation.is_none());
    assert!(!state.personal_invitation_pending());
}
