use im_app::completion::{completion, Completion};
use im_app::state::AppState;
use im_app::worker::Event;
use im_core::client::*;
use im_core::group::{GroupKind, InviteKind, MemberId, Rights, Role};
use im_wire::Fixed;

fn member(byte: u8, name: &str, alias: Option<&str>) -> MemberView {
    MemberView {
        id: MemberId(Fixed([byte; 32])),
        name: name.into(),
        own_name: None,
        alias: alias.map(Into::into),
        name_clash: false,
        role: Role::Member,
        verified: false,
        own: byte == 0,
        code: String::new(),
        devices: 1,
        access: true,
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
        verification_code: String::new(),
        messages: Vec::new(),
        draft: String::new(),
        problem: None,
        unread: 0,
        first_unread: None,
        kind: GroupKind::Direct,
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

fn group(rights: u8) -> ChatView {
    let mut view = chat("g", "Team");
    view.kind = GroupKind::Group;
    view.role = Some(Role::Owner);
    view.rights = Rights(rights);
    view.admin_rights = Rights(Rights::SEND);
    view.members = vec![
        member(0, "me", None),
        member(1, "fox-owl", None),
        member(2, "fox-cat", Some("Boss")),
        member(3, "Ann Lee", None),
        member(4, "bob one", None),
        member(5, "bob two", None),
    ];
    view.invites = vec![InviteView {
        kind: InviteKind::Link,
        uses_left: 4,
        expires_at: 0,
        approval: true,
    }];
    view.requests = vec![RequestView {
        name: "owl".into(),
        note: None,
        code: [0; 12],
    }];
    view
}

fn device(byte: u8, name: &str) -> DeviceView {
    DeviceView {
        name: name.into(),
        this: byte == 0,
        primary: byte == 0,
        leaf: MemberId(Fixed([byte; 32])),
        added_at: 0,
    }
}

fn gateway(id: u32, name: &str) -> GatewayView {
    GatewayView {
        confirmed: true,
        key: ServerKey([id as u8; 32]),
        alias: None,
        remove_problem: None,
        id,
        name: name.into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: None,
        halted: None,
        halted_chat: None,
        invite_balance: Some((2, 0)),
        invite_delayed: false,
        self_group: id == 1,
    }
}

fn open(chats: Vec<ChatView>, gateways: Vec<GatewayView>) -> AppState {
    let mut state = AppState::new(false, "/p/default".into(), false);
    state.apply(Event::Ready(Snapshot {
        has_self: true,
        has_access: true,
        chats,
        own_label: String::new(),
        server: String::new(),
        gateways,
        last_chat: None,
        code_warning: true,
        devices: vec![
            device(0, "mac"),
            device(1, "my phone"),
            device(2, "old"),
            device(3, "old"),
        ],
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
    state
}

fn in_group() -> AppState {
    open(vec![group(Rights::ALL), chat("b", "Bob and Eve")], Vec::new())
}

fn found(input: &str, state: &AppState) -> Vec<String> {
    let choices = completion(input, state).map(|c: Completion| c.choices);
    choices.unwrap_or_default().into_iter().map(|c| c.text).collect()
}

#[test]
fn fixed_words_complete_at_their_place() {
    let state = in_group();
    for (input, expected) in [
        ("/access a", &["ask", "accept"][..]),
        ("/device re", &["reject", "remove"]),
        ("/tor sn", &["snowflake"]),
        ("/set ", &["code-warning"]),
        ("/set code-warning o", &["on", "off"]),
        ("/leave ", &["here"]),
        ("/help memb", &["members"]),
        ("/link uses=3 ", &["days="]),
        ("/link uses=3 days=2 ", &[]),
        ("/set code-warning on ", &[]),
        ("/search a", &[]),
        ("/title a", &[]),
        ("hello a", &[]),
        ("//access a", &[]),
        ("/access a\nb", &[]),
    ] {
        assert_eq!(found(input, &state), expected, "{input}");
    }
}

#[test]
fn members_complete_by_the_names_that_a_command_finds() {
    let state = in_group();
    // A space starts the next argument, so a name has none.
    let names = ["fox-owl", "Boss", "Ann-Lee", "bob-one", "bob-two"];
    assert_eq!(found("/role ", &state), names);
    assert_eq!(found("/verify b", &state), ["Boss", "bob-one", "bob-two"]);
    assert_eq!(found("/remove FOX", &state), ["fox-owl"]);
    assert_eq!(
        found("/role Ann-Lee ", &state),
        ["owner", "admin", "member", "reader"]
    );
    // This name is the rest of the line, so it stays whole.
    assert_eq!(
        found("/access ask b", &state),
        ["Boss", "bob one", "bob two"]
    );
    assert_eq!(found("/access ask bob t", &state), ["bob two"]);
}

#[test]
fn numbers_rights_chats_and_devices_come_from_the_state() {
    let state = in_group();
    let notes = |input: &str| -> Vec<(String, String)> {
        let found = completion(input, &state).unwrap();
        found.choices.into_iter().map(|c| (c.text, c.note)).collect()
    };
    assert_eq!(notes("/revoke "), [("1".into(), "link".into())]);
    assert_eq!(notes("/approve "), [("1".into(), "owl".into())]);
    assert_eq!(found("/rights -", &state), ["-send"]);
    assert_eq!(found("/rights +i", &state), ["+invite"]);
    assert_eq!(found("/rights +invite +i", &state), [""; 0]);
    assert_eq!(found("/open bob a", &state), ["Bob and Eve"]);
    // Two devices have the name "old": it names neither.
    assert_eq!(found("/device remove ", &state), ["my phone"]);
}

#[test]
fn servers_complete_only_when_there_is_a_choice() {
    let one = open(vec![group(0)], vec![gateway(1, "box")]);
    assert_eq!(found("/group -", &one), [""; 0]);
    let gateways = vec![gateway(1, "box"), gateway(7, "far")];
    let two = open(vec![group(0)], gateways);
    assert_eq!(found("/group -", &two), ["--server"]);
    assert_eq!(found("/group --server ", &two), ["1", "7"]);
    assert_eq!(found("/contact access --server 7", &two), ["7"]);
    assert_eq!(found("/contact --server 7 a", &two), [""; 0]);
}

#[test]
fn a_command_without_its_right_or_place_offers_nothing() {
    let reader = open(vec![group(0)], Vec::new());
    assert_eq!(found("/remove ", &reader), [""; 0]);
    let direct = open(vec![chat("a", "ann")], Vec::new());
    assert_eq!(found("/role ", &direct), [""; 0]);
    assert_eq!(found("/verify ", &direct), [""; 0]);
}

#[test]
fn a_line_for_a_secret_offers_nothing() {
    let state = in_group();
    for input in [
        "/join ",
        "/join a",
        "/device join ",
        "/device join a",
        "/tor bridge ",
        "/tor bridge o",
        "/enroll ",
    ] {
        assert!(completion(input, &state).is_none(), "{input}");
    }
}

#[test]
fn a_name_with_a_control_character_is_not_offered() {
    let mut view = group(Rights::ALL);
    view.members[1].name = "fox\u{202e}owl".into();
    let state = open(vec![view], Vec::new());
    assert_eq!(found("/remove fox", &state), [""; 0]);
}

#[test]
fn a_command_finds_a_member_by_the_offered_word() {
    use im_app::action::Action;
    use im_app::worker::Command;
    let mut state = in_group();
    let commands = state.dispatch(Action::Remove("bob-two".into()));
    assert!(matches!(
        commands.as_slice(),
        [Command::Remove(_, id)] if *id == MemberId(Fixed([5; 32]))
    ));
    // "bob-one" and "bob one" at one time: the word names neither.
    let mut view = group(Rights::ALL);
    view.members[1].name = "bob-one".into();
    let state = open(vec![view], Vec::new());
    assert_eq!(found("/remove bob-", &state), ["bob-two"]);
}
