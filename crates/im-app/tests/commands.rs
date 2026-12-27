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
    let Parsed::Run(Action::Join(code, note)) = parse("/join tnom:abc ")
    else {
        panic!("expected join");
    };
    assert_eq!(code.as_str(), "tnom:abc");
    assert_eq!(note, None);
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
    assert!(matches!(run("/contact Ann"), Action::Contact(_)));
    assert!(matches!(
        run("/contact access Ann"),
        Action::ContactAccess(_)
    ));
    // no name is a usage error
    assert!(usage("/contact"));
    assert!(usage("/contact access"));
    assert!(usage("/contact | note only"));
}

#[test]
fn contact_takes_a_name_and_a_note() {
    let Action::Contact(new) = run("/contact Ann Lee | from work") else {
        panic!("a contact is expected");
    };
    assert_eq!(new.name, "Ann Lee");
    assert_eq!(new.note.as_deref(), Some("from work"));
    let Action::ContactAccess(new) = run("/contact access Bob |  x  ")
    else {
        panic!("an access contact is expected");
    };
    assert_eq!(
        (new.name.as_str(), new.note.as_deref()),
        ("Bob", Some("x"))
    );
    // no note, and a bar with no spaces is part of the name
    let Action::Contact(new) = run("/contact a|b") else {
        panic!("a contact is expected");
    };
    assert_eq!((new.name.as_str(), new.note), ("a|b", None));
    let Action::Contact(new) = run("/contact Ann | ") else {
        panic!("a contact is expected");
    };
    assert_eq!(new.note, None);
}

#[test]
fn every_registry_entry_parses_to_an_action() {
    assert_eq!(REGISTRY.len(), 37);
    for spec in REGISTRY {
        let sample = match spec.name {
            "revoke" | "approve" | "reject" => "1",
            "role" => "x admin",
            "rights" => "+send",
            "device" => "link",
            "access" => "accept",
            "contact" => "Ann",
            "group" => "Team",
            _ if spec.args.starts_with('[') || spec.args.is_empty() => "",
            _ => "x",
        };
        let input = format!("/{} {sample}", spec.name);
        assert!(matches!(parse(&input), Parsed::Run(_)), "{input}");
    }
}

#[test]
fn set_shows_or_changes_the_code_warning() {
    assert!(matches!(run("/set"), Action::ShowSettings));
    assert!(matches!(
        run("/set code-warning off"),
        Action::SetCodeWarning(false)
    ));
    assert!(matches!(
        run("/set  code-warning  on "),
        Action::SetCodeWarning(true)
    ));
    assert!(usage("/set code-warning"));
    assert!(usage("/set code-warning maybe"));
    assert!(usage("/set colour on"));
    assert_eq!(
        im_app::commands::setting_lines(false),
        ["code-warning: off"]
    );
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
    assert_eq!(names("/re", true, false), ["rename", "restore"]);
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
        "/join tnom:abc\ndef\n",
        "/join tnom:abc def",
        "/join │ tnom:abc │\n│ def │",
        "/join\ntnom:abcdef",
    ] {
        let Parsed::Run(Action::Join(code, _)) = parse(input) else {
            panic!("expected join for {input:?}");
        };
        assert_eq!(code.as_str(), "tnom:abcdef");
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
        " /join tnom:abc",
        "\n/join tnom:abc",
        "│ /join tnom:abc │",
        "/JOIN tnom:abc",
        "/Join\ntnom:abc",
    ] {
        let Parsed::Run(Action::Join(code, _)) = parse(input) else {
            panic!("expected join for {input:?}");
        };
        assert_eq!(code.as_str(), "tnom:abc");
    }
}

// The kind of each code of `all_codes`: direct, group, personal,
// voucher, old voucher.
const KINDS: [SecretKind; 5] = [
    SecretKind::ChatCode,
    SecretKind::ChatCode,
    SecretKind::RightCode,
    SecretKind::RightCode,
    SecretKind::RightCode,
];

// The text goes to the state as a message; the state warns first.
fn is_text(input: &str) -> bool {
    matches!(parse(input), Parsed::Text(text) if text.as_str() == input)
}

#[test]
fn a_bare_code_of_any_form_is_a_secret_text() {
    for (code, kind) in all_codes().into_iter().zip(KINDS) {
        for input in [
            code.clone(),
            format!("  {code}\n"),
            format!("│ {code} │"),
            format!("╭ Code ────╮\n│ {code} │\n╰───╯"),
        ] {
            assert!(is_text(&input), "{input:?}");
            assert_eq!(secret_kind(&input), Some(kind));
            assert!(is_secret_text(&input));
        }
    }
    assert!(matches!(parse("see tnom:abc"), Parsed::Text(_)));
}

#[test]
fn a_command_line_with_a_code_is_refused() {
    let codes = all_codes();
    for code in [&codes[1], &codes[2]] {
        for input in [format!("/rename {code}"), format!("/help x {code}")]
        {
            let Parsed::Refused(reason) = parse(&input) else {
                panic!("{input} was not refused");
            };
            assert_eq!(reason, im_app::commands::COMMAND_CODE_REFUSED);
        }
        // `//` sends a text that starts with `/`, after the warning.
        let Parsed::Text(text) = parse(&format!("//x {code}")) else {
            panic!("expected text");
        };
        assert_eq!(text.as_str(), format!("/x {code}"));
        // A text with line breaks is a message, never a command.
        assert!(is_text(&format!("/x\n{code}")));
        // `/join` stays a join.
        assert!(matches!(
            parse(&format!("/join {code}")),
            Parsed::Run(Action::Join(..))
        ));
    }
}

#[test]
fn a_code_after_a_quote_a_bracket_or_a_colon_is_seen() {
    let codes = all_codes();
    let link = link_code();
    for (code, kind) in [
        (&codes[1], SecretKind::ChatCode),
        (&codes[2], SecretKind::RightCode),
        (&link, SecretKind::LinkCode),
    ] {
        for input in [
            format!("see \"{code}\""),
            format!("see ({code})"),
            format!("see `{code}`"),
            format!("code:{code}"),
            format!("«{code}»"),
        ] {
            assert_eq!(secret_kind(&input), Some(kind), "{input}");
            let refused = matches!(parse(&input), Parsed::Refused(_));
            assert_eq!(refused, kind == SecretKind::LinkCode, "{input}");
        }
    }
    // A code inside a base64url word is no code start.
    let inner = format!("x{}", codes[1]);
    assert_eq!(secret_kind(&inner), None);
}

#[test]
fn a_group_code_is_a_chat_code() {
    let codes = all_codes();
    assert_eq!(secret_kind(&codes[1]), Some(SecretKind::ChatCode));
    assert_eq!(secret_kind(&codes[0]), Some(SecretKind::ChatCode));
    assert!(is_text(&codes[1]));
}

#[test]
fn a_personal_code_is_a_right_code() {
    let codes = all_codes();
    assert_eq!(secret_kind(&codes[2]), Some(SecretKind::RightCode));
    // A group code and a personal code in one text: the right decides.
    let both = format!("{}\n{}", codes[1], codes[2]);
    assert_eq!(secret_kind(&both), Some(SecretKind::RightCode));
}

#[test]
fn a_voucher_is_a_right_code() {
    let codes = all_codes();
    for code in [&codes[3], &codes[4]] {
        assert_eq!(secret_kind(code), Some(SecretKind::RightCode));
        assert!(is_text(code));
    }
}

#[test]
fn a_real_code_inside_a_sentence_is_a_secret() {
    for (code, kind) in all_codes().into_iter().zip(KINDS) {
        for input in [
            format!("see {code}"),
            format!("see {code} and join"),
            format!("first line\nhere: {code}."),
        ] {
            assert_eq!(secret_kind(&input), Some(kind), "{input}");
            assert!(is_secret_text(&input));
            assert!(is_text(&input));
        }
    }
    let codes = all_codes();
    let wrapped = codes[2].split_at(40);
    let input = format!("my code {}\n{} ok", wrapped.0, wrapped.1);
    assert_eq!(secret_kind(&input), Some(SecretKind::RightCode));
}

#[test]
fn a_wrapped_code_is_joined_without_its_frame() {
    for code in all_codes() {
        let (head, tail) = code.split_at(40);
        let panel = format!("╭ Code ──╮\n│ {head} │\n│ {tail} │\n╰──╯\n");
        assert!(secret_kind(&panel).is_some());
        let joined = im_app::commands::invitation_code(&panel);
        assert_eq!(joined.as_str(), code);
        let Parsed::Run(Action::Join(got, _)) =
            parse(&format!("/join {panel}"))
        else {
            panic!("expected join");
        };
        assert_eq!(got.as_str(), code);
    }
}

#[test]
fn contact_creates_a_code_for_a_direct_chat() {
    assert!(matches!(
        parse("/contact Ann"),
        Parsed::Run(Action::Contact(_))
    ));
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
    assert!(lines.contains("/group [--server ID] NAME"));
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
fn a_server_code_is_a_right_code() {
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
        assert!(is_text(input), "{input}");
        assert!(is_secret_text(input));
        assert_eq!(secret_kind(input), Some(SecretKind::RightCode));
    }
    assert_eq!(secret_kind("see tnom:abc"), None);
    assert_eq!(secret_kind("/join x"), None);
    assert!(is_secret_text("/join x"));
}

#[test]
fn a_panel_copy_of_a_server_code_is_a_right_code() {
    let panel = "╭ Server code ──╮\n│ ims1:AQAQ   │\n╰──────────────╯";
    assert_eq!(secret_kind(panel), Some(SecretKind::RightCode));
    assert!(is_text(panel));
}

#[test]
fn a_server_code_inside_a_line_is_a_right_code() {
    assert_eq!(secret_kind("see ims1:abc"), Some(SecretKind::RightCode));
    assert!(is_text("see ims1:abc"));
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
    assert!(matches!(run("/device history"), Action::AskHistory));
    assert!(matches!(
        run("/device remove My Laptop"),
        Action::StartRemove(name) if name == "My Laptop"
    ));
    assert!(matches!(run("/saved"), Action::OpenSaved));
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

// An old plain link code (IMLNK004, the form before the envelope).
const OLD_LINK: &str = "tnom:SU1MTkswMDQAAAAA";

#[test]
fn multi_line_device_join_is_never_text() {
    let parsed = parse("/device join tnom:x phone\n");
    assert!(!matches!(parsed, Parsed::Text(_)));
    let Parsed::Run(Action::JoinDevice { code, name }) =
        parse("/device join tnom:abcd  phone\n")
    else {
        panic!("expected a join");
    };
    assert_eq!(code.as_str(), "tnom:abcd");
    assert_eq!(name, "phone");
}

#[test]
fn a_bare_link_code_is_a_secret_and_never_text() {
    let link = link_code();
    for input in [
        link.clone(),
        format!("│ {link} │"),
        OLD_LINK.to_owned(),
        "│ tnom:SU1MTkswMDQAAA │".to_owned(),
    ] {
        assert!(is_secret_text(&input), "{input}");
        assert_eq!(secret_kind(&input), Some(SecretKind::LinkCode));
        assert!(matches!(parse(&input), Parsed::Refused(_)));
    }
    for code in [link.as_str(), OLD_LINK] {
        assert!(matches!(
            parse(&format!("title\n{code}\n")),
            Parsed::Refused(_)
        ));
    }
    assert_eq!(secret_kind("tnom:abc"), None);
    assert!(matches!(parse("tnom:abc"), Parsed::Text(_)));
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

// The codes that a user can paste: real ones, from the encoders.
fn all_codes() -> Vec<String> {
    use im_core::group::contact::{ContactCode, GroupAdmission, LIFETIME};
    use im_core::group::{GroupKind, InviteKind};
    use zeroize::Zeroizing;
    let now = 1_800_000_000;
    let direct = ContactCode {
        endpoint: "127.0.0.1:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: Zeroizing::new([4; 32]),
        expires_at: now + LIFETIME,
        kind: GroupKind::Direct,
        title: None,
        admission: None,
        right: None,
        note: None,
    };
    let group = ContactCode {
        kind: GroupKind::Group,
        title: Some("Plans".into()),
        admission: Some(GroupAdmission {
            group_id: Fixed([9; 32]),
            kind: InviteKind::Link,
        }),
        ..ContactCode { right: None, ..clone_of(&direct) }
    };
    let mut personal = clone_of(&direct);
    personal.right = Some(im_wire::AccessRight {
        endpoint: personal.endpoint.clone(),
        pin: personal.pin.clone(),
        right: Fixed([5; 32]),
        expires_at: personal.expires_at,
        chat_key: im_wire::KeyId([6; 32]),
        invite_key: im_wire::KeyId([7; 32]),
        chat_start: 11,
        invite_start: 12,
    });
    let voucher = im_wire::voucher::VoucherCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        right: Fixed([2; 32]),
    };
    let mut codes: Vec<String> = [&direct, &group, &personal]
        .iter()
        .map(|c| c.encode().unwrap().to_string())
        .collect();
    codes.push(voucher.encode().to_string());
    assert!(codes[3].starts_with("tnom:"));
    // The old voucher form.
    codes.push("imv1:AQAMZ3cudGVzdDo3NDQzAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into());
    codes
}

fn clone_of(
    code: &im_core::group::contact::ContactCode,
) -> im_core::group::contact::ContactCode {
    use zeroize::Zeroizing;
    im_core::group::contact::ContactCode {
        endpoint: code.endpoint.clone(),
        pin: code.pin.clone(),
        join_box: code.join_box.clone(),
        write: code.write.clone(),
        secret: Zeroizing::new(*code.secret),
        expires_at: code.expires_at,
        kind: code.kind,
        title: code.title.clone(),
        admission: code.admission.clone(),
        right: code.right.clone(),
        note: code.note.clone(),
    }
}

#[test]
fn join_takes_a_note_after_the_code() {
    for code in all_codes().into_iter().take(3) {
        let Parsed::Run(Action::Join(got, note)) =
            parse(&format!("/join {code} I know Ann  from work"))
        else {
            panic!("expected join");
        };
        assert_eq!(got.as_str(), code);
        assert_eq!(note.as_deref(), Some("I know Ann from work"));
        // A note on the line of a wrapped code; no note when empty.
        let (head, tail) = code.split_at(40);
        let Parsed::Run(Action::Join(got, note)) =
            parse(&format!("/join {head}\n{tail} \n"))
        else {
            panic!("expected join");
        };
        assert_eq!((got.as_str(), note), (code.as_str(), None));
    }
    let Parsed::Run(Action::Join(got, note)) = parse("/join tnom:abc def")
    else {
        panic!("expected join");
    };
    assert_eq!((got.as_str(), note), ("tnom:abcdef", None));
}

#[test]
fn a_note_stays_apart_from_an_expired_or_newer_code() {
    use im_core::group::contact::ContactCode;
    let mut expired = ContactCode::read(&all_codes()[1]).unwrap();
    expired.expires_at = 1;
    // An expired group code still reads: the join shows "expired".
    let group = expired.encode().unwrap().to_string();
    // A code of a newer number.
    let newer = with_magic(&all_codes()[0], b"IMINV099");
    for code in [group, newer] {
        let Parsed::Run(Action::Join(got, note)) =
            parse(&format!("/join {code} from work"))
        else {
            panic!("expected join");
        };
        assert_eq!(got.as_str(), code);
        assert_eq!(note.as_deref(), Some("from work"));
    }
}

// The body of a real code with another magic, in the envelope.
fn with_magic(code: &str, magic: &[u8; 8]) -> String {
    let mut body = im_wire::envelope::open(code).unwrap().to_vec();
    body[..8].copy_from_slice(magic);
    im_wire::envelope::seal(&body).unwrap().to_string()
}

// The body of a real code with another magic, in the plain form before
// the envelope.
fn plain_with_magic(code: &str, magic: &[u8; 8]) -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let mut body = im_wire::envelope::open(code).unwrap().to_vec();
    body[..8].copy_from_slice(magic);
    format!("tnom:{}", URL_SAFE_NO_PAD.encode(body))
}

fn link_code() -> String {
    im_core::group::link_code::LinkCode {
        endpoint: "127.0.0.1:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: zeroize::Zeroizing::new([4; 32]),
        expires_at: 1_800_000_600,
        primary: im_core::group::MemberId(Fixed([5; 32])),
    }
    .encode()
    .unwrap()
    .to_string()
}

#[test]
fn an_old_plain_code_has_the_kind_of_its_magic() {
    let codes = all_codes();
    // The old plain form of each family: an IMINV007 code still holds a
    // live right on the gateway.
    let old = [
        (plain_with_magic(&codes[2], b"IMINV007"), SecretKind::RightCode),
        (plain_with_magic(&codes[0], b"IMINV005"), SecretKind::ChatCode),
        (plain_with_magic(&codes[1], b"IMINV006"), SecretKind::ChatCode),
        (plain_with_magic(&codes[3], b"IMVCH001"), SecretKind::RightCode),
        (
            plain_with_magic(&link_code(), b"IMLNK004"),
            SecretKind::LinkCode,
        ),
    ];
    for (code, kind) in old {
        let (head, tail) = code.split_at(40);
        for input in [
            code.clone(),
            format!("│ {code} │"),
            format!("╭ Code ──╮\n│ {head} │\n│ {tail} │\n╰──╯\n"),
        ] {
            assert_eq!(secret_kind(&input), Some(kind), "{input}");
            assert!(is_secret_text(&input));
            let refused = matches!(parse(&input), Parsed::Refused(_));
            assert_eq!(refused, kind == SecretKind::LinkCode);
        }
    }
}

#[test]
fn an_enveloped_code_has_the_kind_of_its_magic() {
    let codes = all_codes();
    let link = link_code();
    let mut each = vec![
        (codes[0].clone(), SecretKind::ChatCode),
        (codes[1].clone(), SecretKind::ChatCode),
        (codes[2].clone(), SecretKind::RightCode),
        (codes[3].clone(), SecretKind::RightCode),
        (link.clone(), SecretKind::LinkCode),
        // A newer number of each family is a secret too; a newer chat
        // code can hold a right.
        (with_magic(&codes[0], b"IMINV099"), SecretKind::RightCode),
        (with_magic(&codes[3], b"IMVCH099"), SecretKind::RightCode),
        (with_magic(&link, b"IMLNK099"), SecretKind::LinkCode),
    ];
    each.push((format!("{} from work", codes[2]), SecretKind::RightCode));
    for (code, kind) in each {
        let (head, tail) = code.split_at(40);
        for input in [
            code.clone(),
            format!("  {code}\n"),
            format!("{head}\n{tail}"),
            format!("╭ Code ──╮\n│ {head} │\n│ {tail} │\n╰──╯\n"),
        ] {
            assert_eq!(secret_kind(&input), Some(kind), "{input}");
            assert!(is_secret_text(&input));
            let refused = matches!(parse(&input), Parsed::Refused(_));
            assert_eq!(refused, kind == SecretKind::LinkCode);
        }
    }
}

#[test]
fn a_code_with_one_changed_character_is_a_chat_code() {
    let mut each = all_codes();
    each.push(link_code());
    for code in each.into_iter().filter(|c| c.starts_with("tnom:")) {
        // Change one character in the middle: the tag fails, but a
        // receiver can repair it.
        let mut chars: Vec<char> = code.chars().collect();
        let at = chars.len() / 2;
        chars[at] = if chars[at] == 'A' { 'B' } else { 'A' };
        let changed: String = chars.into_iter().collect();
        assert!(im_wire::envelope::open(&changed).is_none());
        let (head, tail) = changed.split_at(40);
        for input in [
            changed.clone(),
            format!("{head}\n{tail}"),
            format!("╭ Code ──╮\n│ {head} │\n│ {tail} │\n╰──╯\n"),
        ] {
            assert_eq!(
                secret_kind(&input),
                Some(SecretKind::ChatCode),
                "{input}"
            );
            assert!(is_secret_text(&input));
            assert!(is_text(&input));
        }
    }
}

#[test]
fn a_cut_code_is_a_secret() {
    let mut each = all_codes();
    each.push(link_code());
    for code in each.into_iter().filter(|c| c.starts_with("tnom:")) {
        let cut = &code[..200];
        let (head, tail) = cut.split_at(70);
        for input in [cut.to_owned(), format!("│ {head} │\n│ {tail} │")]
        {
            assert!(secret_kind(&input).is_some(), "{input}");
            assert!(is_secret_text(&input));
        }
    }
}

#[test]
fn a_short_im_word_goes_as_a_message() {
    let short = format!("tnom:{}", "a".repeat(63));
    for input in
        ["see tnom:abc", "tnom:abc", "tnom:abc and more words", &short]
    {
        assert_eq!(secret_kind(input), None, "{input}");
        assert!(!is_secret_text(input));
        assert!(matches!(parse(input), Parsed::Text(_)));
    }
    // A long `tnom:` word is a secret.
    let long = format!("tnom:{}", "a".repeat(64));
    assert_eq!(secret_kind(&long), Some(SecretKind::ChatCode));
    assert_eq!(
        secret_kind(&format!("see {long}")),
        Some(SecretKind::ChatCode)
    );
}

#[test]
fn leave_here_is_the_delete_here_action() {
    assert!(matches!(run("/leave here"), Action::DeleteHere));
}

#[test]
fn an_im_word_is_no_code() {
    let input = format!("see im:{}", "a".repeat(70));
    assert_eq!(secret_kind(&input), None);
}

#[test]
fn tor_commands_parse() {
    use im_core::client::Bridges;
    assert!(matches!(run("/tor"), Action::ShowTor));
    assert!(matches!(run("/tor no-snowflake"), Action::DropSnowflake));
    assert!(matches!(
        run("/tor no-bridges"),
        Action::SetBridges(Bridges::Off)
    ));
    // Tor cannot be turned off: an onion server needs it.
    assert!(matches!(run("/tor off"), Action::TorStaysOn));
    assert!(matches!(
        run("/tor  snowflake "),
        Action::SetBridges(Bridges::Snowflake)
    ));
    let line = "obfs4 192.0.2.1:443 ABC cert=x iat-mode=0";
    assert!(matches!(
        run(&format!("/tor bridge {line}")),
        Action::AddBridge(added) if added == line
    ));
    assert!(usage("/tor bridge"));
    assert!(usage("/tor bridge   "));
    assert!(usage("/tor maybe"));
    assert!(usage("/tor off now"));
    assert!(usage("/tor no-snowflake now"));
    assert!(usage("/tor no-bridges now"));
}

#[test]
fn tor_lines_show_the_state_and_the_bridges() {
    use im_app::commands::tor_lines;
    use im_core::client::Bridges;
    use im_net::TorStatus;
    assert_eq!(
        tor_lines(&TorStatus::Connecting(40), &Bridges::Snowflake),
        ["Tor: connecting 40%", "bridges: snowflake"]
    );
    assert_eq!(
        tor_lines(&TorStatus::Off, &Bridges::Off),
        [
            "Tor: not in use (no onion server)",
            "bridges: none (Snowflake if Tor is blocked)"
        ]
    );
    let two = Bridges::Lines(vec!["obfs4 a".into(), "webtunnel b".into()]);
    assert_eq!(
        tor_lines(&TorStatus::Failed("no bridge".into()), &two),
        ["Tor: failed: no bridge", "bridges: 2 own lines"]
    );
    assert_eq!(
        tor_lines(&TorStatus::Ready, &Bridges::Off)[0],
        "Tor: ready"
    );
}

#[test]
fn a_bridges_file_skips_comments() {
    use im_app::commands::read_bridges;
    use im_core::client::{BridgeProblem, Bridges};
    let text = "# my bridges\n\nobfs4 192.0.2.1:443 ABC cert=x\n  \
                webtunnel [2001:db8::1]:443 DEF url=https://e/x  \n";
    assert_eq!(
        read_bridges(text),
        Ok(Bridges::Lines(vec![
            "obfs4 192.0.2.1:443 ABC cert=x".into(),
            "webtunnel [2001:db8::1]:443 DEF url=https://e/x".into(),
        ]))
    );
    assert_eq!(read_bridges("# none\n\n"), Err(BridgeProblem::Empty));
    assert_eq!(read_bridges("meek_lite x"), Err(BridgeProblem::Transport));
}

#[test]
fn creation_commands_accept_an_explicit_server() {
    assert!(matches!(run("/group --server 7 Team A"),
        Action::CreateGroupOn(7, name) if name == "Team A"));
    assert!(matches!(run("/contact --server 0 Ann | Work"),
        Action::ContactOn(0, new)
            if new.name == "Ann" && new.note.as_deref() == Some("Work")));
    assert!(matches!(run("/contact access --server 7 Bob"),
        Action::ContactAccessOn(7, new) if new.name == "Bob"));
}

#[test]
fn invalid_server_options_are_usage_errors() {
    for input in [
        "/group --server 7",
        "/group --server +7 Team",
        "/group --server -1 Team",
        "/group --server 4294967296 Team",
        "/contact --server x Ann",
        "/contact access --server 7",
    ] {
        assert!(usage(input), "{input}");
    }
}

#[test]
fn the_words_are_secret_text() {
    let words = im_core::backup::RecoveryKey::generate().unwrap().words();
    let loud = words.to_uppercase().replace(' ', "\n");
    for text in [words.as_str(), &loud] {
        assert!(is_secret_text(text));
        assert_eq!(secret_kind(text), Some(SecretKind::RecoveryWords));
        assert!(matches!(parse(text), Parsed::Refused(_)));
    }
    // a part of them is a text like another
    let (part, _) = words.rsplit_once(' ').unwrap();
    assert!(!is_secret_text(part));
}

#[test]
fn backup_takes_its_words() {
    let run = |text: &str| match parse(text) {
        Parsed::Run(action) => Some(action),
        _ => None,
    };
    assert!(matches!(run("/backup"), Some(Action::ShowBackup)));
    assert!(matches!(run("/backup key"), Some(Action::StartRecoveryKey)));
    assert!(matches!(run("/backup now"), Some(Action::BackupNow)));
    let words = run("/backup words");
    assert!(matches!(words, Some(Action::StartTakeRoots)));
    assert!(matches!(run("/restore"), Some(Action::ShowGuide)));
    // words on the command line would show
    assert!(matches!(parse("/backup words one"), Parsed::Usage(_)));
    assert!(matches!(parse("/restore file"), Parsed::Usage(_)));
    assert!(matches!(run("/backup later"), Some(Action::BackupLater)));
    assert!(matches!(run("/backup folder /my disk/tnom"),
        Some(Action::BackupFolder(path))
            if path == std::path::Path::new("/my disk/tnom")));
    let Some(Action::BackupFolder(path)) = run("/backup folder backups")
    else {
        panic!("no folder")
    };
    assert!(path.is_absolute());
    for text in ["/backup folder", "/backup key now", "/backup x"] {
        assert!(matches!(parse(text), Parsed::Usage(_)), "{text}");
    }
}
