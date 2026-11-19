use im_app::action::Action;
use im_app::commands::{
    help_lines, help_lines_for, parse, suggestions, Parsed, Place,
    REGISTRY,
};
use im_app::commands::{is_secret_text, secret_kind, SecretKind};
use im_core::client::ConnectionInfo;
use im_core::group::{Rights, Role};
use im_core::server_code::ServerCode;
use im_wire::Fixed;

fn names(input: &str, chat: bool, debug: bool) -> Vec<&'static str> {
    let place = Place {
        chat,
        group: false,
        rights: Rights(0),
        approver: false,
        debug,
    };
    suggestions(input, place).iter().map(|c| c.name).collect()
}

fn in_group(input: &str, rights: u8) -> Vec<&'static str> {
    let place = Place {
        chat: true,
        group: true,
        rights: Rights(rights),
        approver: rights == Rights::ALL,
        debug: false,
    };
    suggestions(input, place).iter().map(|c| c.name).collect()
}

fn run(input: &str) -> Action {
    match parse(input) {
        Parsed::Run(action) => action,
        _ => panic!("{input} did not parse to an action"),
    }
}

fn usage(input: &str) -> bool {
    matches!(parse(input), Parsed::Usage(_))
}

#[test]
fn text_is_sent_as_text() {
    let Parsed::Text(text) = parse("hello /there") else {
        panic!("expected text");
    };
    assert_eq!(text.as_str(), "hello /there");
}

#[test]
fn empty_and_space_only_text_is_empty() {
    assert!(matches!(parse(""), Parsed::Empty));
    assert!(matches!(parse(" \n\t "), Parsed::Empty));
}

#[test]
fn double_slash_sends_one_slash() {
    let Parsed::Text(text) = parse("//x y") else {
        panic!("expected text");
    };
    assert_eq!(text.as_str(), "/x y");
}

#[test]
fn unknown_command_is_not_text() {
    let Parsed::Unknown(name) = parse("/foo bar") else {
        panic!("expected an unknown command");
    };
    assert_eq!(name, "foo");
}

#[test]
fn a_lone_slash_is_an_unknown_command() {
    assert!(matches!(parse("/"), Parsed::Unknown(_)));
}

#[test]
fn multi_line_slash_text_is_text() {
    let Parsed::Text(text) = parse("/quit\nnow") else {
        panic!("expected text");
    };
    assert_eq!(text.as_str(), "/quit\nnow");
    assert!(matches!(parse("/quit\n"), Parsed::Text(_)));
}

#[test]
fn join_keeps_the_code_in_a_secret_buffer() {
    let Parsed::Run(Action::Join(code)) = parse("/join im1:abc ") else {
        panic!("expected join");
    };
    assert_eq!(code.as_str(), "im1:abc");
}

#[test]
fn missing_argument_gives_usage() {
    for name in ["open", "join", "search"] {
        let Parsed::Usage(spec) = parse(&format!("/{name}")) else {
            panic!("expected usage for {name}");
        };
        assert_eq!(spec.name, name);
    }
}

#[test]
fn help_takes_an_optional_argument() {
    assert!(matches!(parse("/help"), Parsed::Run(Action::Help(None))));
    let Parsed::Run(Action::Help(Some(name))) = parse("/help verify")
    else {
        panic!("expected help");
    };
    assert_eq!(name, "verify");
}

#[test]
fn extra_arguments_are_a_usage_error() {
    assert!(matches!(parse("/quit now"), Parsed::Usage(_)));
}

#[test]
fn contact_access_makes_a_command() {
    assert!(matches!(run("/contact"), Action::Contact));
    assert!(matches!(run("/contact access"), Action::ContactAccess));
    assert!(usage("/contact more"));
    assert!(usage("/contact access now"));
}

#[test]
fn every_registry_entry_parses_to_an_action() {
    assert_eq!(REGISTRY.len(), 31);
    for spec in REGISTRY {
        let sample = match spec.name {
            "revoke" | "approve" | "reject" => "1",
            "role" => "x admin",
            "rights" => "+send",
            "device" => "link",
            "access" => "accept",
            _ if spec.args.starts_with('[') || spec.args.is_empty() => "",
            _ => "x",
        };
        let input = format!("/{} {sample}", spec.name);
        assert!(matches!(parse(&input), Parsed::Run(_)), "{input}");
    }
}

#[test]
fn every_registry_entry_is_in_help_output() {
    let lines = help_lines().join("\n");
    for spec in REGISTRY {
        assert!(lines.contains(&format!("/{}", spec.name)));
        assert!(lines.contains(spec.summary));
    }
}

#[test]
fn suggestions_match_prefix_and_availability() {
    assert_eq!(names("/re", true, false), ["rename"]);
    assert!(!names("/", false, false).contains(&"verify"));
    assert!(names("/", true, false).contains(&"verify"));
    assert!(!names("/de", true, false).contains(&"debug"));
    assert_eq!(names("/de", true, true), ["devices", "device", "debug"]);
    assert!(names("hello", true, true).is_empty());
    assert!(names("/rename bob", true, true).is_empty());
    assert!(names("/help\nx", true, true).is_empty());
}

#[test]
fn rename_with_no_name_resets_the_name() {
    let Parsed::Run(Action::Rename(name)) = parse("/rename") else {
        panic!("expected rename");
    };
    assert_eq!(name, "");
}

#[test]
fn rename_keeps_inner_spaces() {
    let Parsed::Run(Action::Rename(name)) = parse("/rename  Bob Smith ")
    else {
        panic!("expected rename");
    };
    assert_eq!(name, "Bob Smith");
}

#[test]
fn join_accepts_a_code_with_line_breaks_and_box_characters() {
    for input in [
        "/join im1:abc\ndef\n",
        "/join im1:abc def",
        "/join │ im1:abc │\n│ def │",
        "/join\nim1:abcdef",
    ] {
        let Parsed::Run(Action::Join(code)) = parse(input) else {
            panic!("expected join for {input:?}");
        };
        assert_eq!(code.as_str(), "im1:abcdef");
    }
}

#[test]
fn a_join_with_only_box_characters_gives_usage() {
    assert!(matches!(parse("/join │ │\n"), Parsed::Usage(_)));
}

#[test]
fn other_words_that_start_with_join_are_not_join() {
    assert!(matches!(parse("/joined x"), Parsed::Unknown(_)));
    assert!(matches!(parse("/joined\nx"), Parsed::Text(_)));
}

#[test]
fn join_is_found_after_space_and_in_any_case() {
    for input in [
        " /join im1:abc",
        "\n/join im1:abc",
        "│ /join im1:abc │",
        "/JOIN im1:abc",
        "/Join\nim1:abc",
    ] {
        let Parsed::Run(Action::Join(code)) = parse(input) else {
            panic!("expected join for {input:?}");
        };
        assert_eq!(code.as_str(), "im1:abc");
    }
}

#[test]
fn a_bare_invitation_code_is_never_a_message() {
    for input in ["im1:abc", "  im1:abc\n", "│ im1:abc │"] {
        let Parsed::Usage(spec) = parse(input) else {
            panic!("expected usage for {input:?}");
        };
        assert_eq!(spec.name, "join");
    }
    assert!(matches!(parse("see im1:abc"), Parsed::Text(_)));
}

#[test]
fn contact_creates_a_code_for_a_direct_chat() {
    assert!(matches!(parse("/contact"), Parsed::Run(Action::Contact)));
    assert!(matches!(parse("/invite"), Parsed::Run(Action::Invite)));
    let lines = help_lines().join("\n");
    assert!(lines.contains("create a code for a new direct chat"));
}

#[test]
fn group_commands_parse_to_their_actions() {
    assert!(
        matches!(run("/group Team A"), Action::CreateGroup(n) if n == "Team A")
    );
    assert!(matches!(run("/invite"), Action::Invite));
    assert!(matches!(run("/link"), Action::Link { uses: 50, days: 7 }));
    // "approve" is an old word for the same: each link needs approval.
    assert!(matches!(
        run("/link uses=3 days=2 approve"),
        Action::Link { uses: 3, days: 2 }
    ));
    assert!(matches!(run("/invites"), Action::ShowInvites));
    assert!(matches!(run("/revoke 2"), Action::Revoke(2)));
    assert!(matches!(run("/requests"), Action::ShowRequests));
    assert!(matches!(run("/approve 1"), Action::Approve(1)));
    assert!(matches!(run("/reject 3"), Action::Reject(3)));
    assert!(matches!(run("/members"), Action::ShowMembers));
    assert!(matches!(
        run("/role fox-owl admin"),
        Action::SetRole(name, Role::Admin) if name == "fox-owl"
    ));
    let Action::Rights(changes) = run("/rights +invite -remove") else {
        panic!("expected rights");
    };
    assert_eq!(changes, [(true, Rights::INVITE), (false, Rights::REMOVE)]);
    assert!(matches!(run("/remove fox"), Action::Remove(n) if n == "fox"));
    assert!(matches!(run("/leave"), Action::Leave { confirmed: false }));
    assert!(matches!(run("/verify"), Action::ShowVerify(None)));
    assert!(matches!(
        run("/verify fox"),
        Action::ShowVerify(Some(n)) if n == "fox"
    ));
}

#[test]
fn bad_group_arguments_give_usage() {
    for bad in [
        "/group",
        "/link uses=0",
        "/link uses=1001",
        "/link days=31",
        "/link days=0",
        "/link fast",
        "/revoke",
        "/revoke x",
        "/approve 0",
        "/role fox",
        "/role fox king",
        "/rights +fly",
        "/rights invite",
        "/rights",
        "/remove",
    ] {
        assert!(usage(bad), "{bad}");
    }
}

#[test]
fn group_commands_are_hidden_in_a_direct_chat() {
    let direct = names("/", true, false);
    for name in ["invite", "link", "members", "role", "remove"] {
        assert!(!direct.contains(&name), "{name}");
    }
    assert!(direct.contains(&"group"));
    let owner = in_group("/", Rights::ALL);
    for name in ["invite", "link", "members", "role", "rights", "leave"] {
        assert!(owner.contains(&name), "{name}");
    }
}

#[test]
fn suggestions_hide_commands_without_the_right() {
    let reader = in_group("/", 0);
    for name in ["invite", "link", "approve", "role", "rights", "remove"] {
        assert!(!reader.contains(&name), "{name}");
    }
    for name in ["members", "leave", "verify"] {
        assert!(reader.contains(&name), "{name}");
    }
    let member = in_group("/", Rights::SEND | Rights::INVITE);
    assert!(member.contains(&"invite"));
    assert!(!member.contains(&"role"));
}

#[test]
fn help_for_a_place_lists_only_its_commands() {
    let direct = Place {
        chat: true,
        group: false,
        rights: Rights(0),
        approver: false,
        debug: false,
    };
    let lines = help_lines_for(direct).join("\n");
    assert!(lines.contains("/verify [MEMBER] compare"));
    assert!(lines.contains("/group NAME"));
    assert!(!lines.contains("/invite"));
    let owner =
        Place { group: true, rights: Rights(Rights::ALL), ..direct };
    assert!(help_lines_for(owner).join("\n").contains("/invite"));
}

#[test]
fn enroll_opens_the_enrollment_form() {
    assert!(matches!(run("/enroll"), Action::ShowEnroll));
    assert!(usage("/enroll secret-in-plain-text"));
    assert!(names("/en", false, false).contains(&"enroll"));
}

#[test]
fn name_alias_and_title_parse() {
    assert!(matches!(run("/name"), Action::SetName(None)));
    assert!(matches!(
        run("/name Anna K"),
        Action::SetName(Some(name)) if name == "Anna K"
    ));
    assert!(matches!(
        run("/alias fox-owl"),
        Action::Alias(member, None) if member == "fox-owl"
    ));
    assert!(matches!(
        run("/alias fox-owl Big Boss"),
        Action::Alias(member, Some(name))
            if member == "fox-owl" && name == "Big Boss"
    ));
    assert!(usage("/alias"));
    assert!(matches!(
        run("/title New team"),
        Action::Title(title) if title == "New team"
    ));
    assert!(usage("/title"));
}

#[test]
fn title_is_hidden_without_edit() {
    assert!(!in_group("/ti", Rights::SEND).contains(&"title"));
    assert!(in_group("/ti", Rights::EDIT).contains(&"title"));
    assert!(in_group("/na", 0).contains(&"name"));
    assert!(in_group("/al", 0).contains(&"alias"));
}

#[test]
fn a_server_code_is_never_a_message() {
    let code = ServerCode {
        connection: ConnectionInfo {
            endpoint: "chat.example:7443".into(),
            pin: Fixed([1; 32]),
        },
        enrollment: Fixed([3; 32]),
    };
    let text = code.encode();
    let text = text.as_str();
    let (a, b) = text.split_at(20);
    let forms = [
        text.to_owned(),
        format!(" {text}\n"),
        format!("│ {a} │\n│ {b} │"),
    ];
    for input in &forms {
        let Parsed::Refused(reason) = parse(input) else {
            panic!("{input} was not refused");
        };
        assert_eq!(
            reason,
            "This is a server code; use it in the setup form or in /enroll"
        );
        assert!(is_secret_text(input));
        assert_eq!(secret_kind(input), Some(SecretKind::ServerCode));
    }
    assert_eq!(secret_kind("see im1:abc"), None);
    assert_eq!(secret_kind("/join x"), Some(SecretKind::Invitation));
    assert_eq!(secret_kind("im1:abc"), Some(SecretKind::Invitation));
}

const PANEL: &str = "╭ Invitation ──────╮\n\
                     │ im1:abc          │\n\
                     │ def              │\n\
                     ╰──────────────────╯\n";

#[test]
fn a_panel_copy_with_borders_and_a_title_is_an_invitation() {
    assert_eq!(secret_kind(PANEL), Some(SecretKind::Invitation));
    assert!(is_secret_text(PANEL));
    let Parsed::Usage(spec) = parse(PANEL) else {
        panic!("expected usage");
    };
    assert_eq!(spec.name, "join");
    let Parsed::Run(Action::Join(code)) = parse(&format!("/join {PANEL}"))
    else {
        panic!("expected join");
    };
    assert_eq!(code.as_str(), "im1:abcdef");
    let code = im_app::commands::invitation_code(PANEL);
    assert_eq!(code.as_str(), "im1:abcdef");
}

#[test]
fn a_panel_copy_of_a_server_code_is_refused() {
    let panel = "╭ Server code ──╮\n│ ims1:AQAQ   │\n╰──────────────╯";
    assert_eq!(secret_kind(panel), Some(SecretKind::ServerCode));
    assert!(matches!(parse(panel), Parsed::Refused(_)));
}

#[test]
fn a_code_inside_a_line_is_still_text() {
    assert_eq!(secret_kind("╭ see im1:abc ╮"), None);
    assert!(matches!(parse("see ims1:abc"), Parsed::Text(_)));
}

#[test]
fn leave_is_there_in_a_direct_chat() {
    assert!(names("/le", true, false).contains(&"leave"));
}

#[test]
fn only_an_approver_sees_approve_and_reject() {
    let member = in_group("/", Rights::SEND | Rights::INVITE);
    assert!(member.contains(&"link"));
    assert!(!member.contains(&"approve"));
    assert!(!member.contains(&"reject"));
    let owner = in_group("/", Rights::ALL);
    assert!(owner.contains(&"approve"));
}

#[test]
fn device_join_parses_the_code_and_the_name() {
    let Action::JoinDevice { code, name } =
        run("/device join im2:abc my phone")
    else {
        panic!("expected a device join");
    };
    assert_eq!(code.as_str(), "im2:abc");
    assert_eq!(name, "my phone");
    assert!(matches!(run("/devices"), Action::ShowDevices));
    assert!(matches!(run("/device link"), Action::StartLink));
    assert!(matches!(run("/device confirm"), Action::ConfirmLink(true)));
    assert!(matches!(run("/device reject"), Action::ConfirmLink(false)));
    assert!(usage("/device join im2:abc"));
    assert!(usage("/device"));
    assert!(usage("/device link secret-in-plain-text"));
}

#[test]
fn device_join_line_is_secret() {
    assert!(is_secret_text("/device join im2:abc phone"));
    assert!(is_secret_text("  /DEVICE join"));
    assert!(!is_secret_text("/device link"));
    assert!(!is_secret_text("/devices"));
}

const LINK: &str = "im:SU1MTkswMDQAAAAA";

#[test]
fn multi_line_device_join_is_never_text() {
    let parsed = parse("/device join im:x phone\n");
    assert!(!matches!(parsed, Parsed::Text(_)));
    let Parsed::Run(Action::JoinDevice { code, name }) =
        parse("/device join im:abcd  phone\n")
    else {
        panic!("expected a join");
    };
    assert_eq!(code.as_str(), "im:abcd");
    assert_eq!(name, "phone");
}

#[test]
fn a_bare_link_code_is_a_secret_and_never_text() {
    for input in [LINK, "│ im:SU1MTkswMDQAAA │"] {
        assert!(is_secret_text(input), "{input}");
        assert_eq!(secret_kind(input), Some(SecretKind::LinkCode));
        assert!(matches!(parse(input), Parsed::Refused(_)));
    }
    assert!(matches!(
        parse(&format!("title\n{LINK}\n")),
        Parsed::Refused(_)
    ));
    assert_eq!(secret_kind("im:abc"), None);
    assert!(matches!(parse("im:abc"), Parsed::Text(_)));
}

#[test]
fn access_ask_parses_a_member_name() {
    match run("/access ask fox owl") {
        Action::AskAccess(name) => assert_eq!(name, "fox owl"),
        _ => panic!("expected an ask"),
    }
    assert!(matches!(
        run("/access offer fox"),
        Action::OfferAccess(name) if name == "fox"
    ));
    assert!(matches!(
        run("/access accept"),
        Action::AnswerAsk(None, true)
    ));
    assert!(matches!(
        run("/access refuse fox"),
        Action::AnswerAsk(Some(name), false) if name == "fox"
    ));
    assert!(matches!(run("/access cancel"), Action::CancelAsk));
    // an ask and an offer need a name; a cancel takes none
    assert!(usage("/access"));
    // no name: the other person of a direct chat
    assert!(matches!(
        run("/access ask"),
        Action::AskAccess(name) if name.is_empty()
    ));
    assert!(matches!(
        run("/access offer"),
        Action::OfferAccess(name) if name.is_empty()
    ));
    assert!(usage("/access cancel fox"));
    assert!(usage("/access give fox"));
}

#[test]
fn access_shows_in_a_chat_with_its_help_line() {
    assert!(!names("/acc", false, false).contains(&"access"));
    assert!(names("/acc", true, false).contains(&"access"));
    assert!(help_lines().join("\n").contains("ask for access or give it"));
}
