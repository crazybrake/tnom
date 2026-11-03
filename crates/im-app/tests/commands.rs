use im_app::action::Action;
use im_app::commands::{help_lines, parse, suggestions, Parsed, REGISTRY};

fn names(input: &str, chat: bool, debug: bool) -> Vec<&'static str> {
    suggestions(input, chat, debug).iter().map(|c| c.name).collect()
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
    for name in ["rename", "open", "join", "search"] {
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
fn every_registry_entry_parses_to_an_action() {
    assert_eq!(REGISTRY.len(), 11);
    for spec in REGISTRY {
        let input = if spec.args.is_empty() {
            format!("/{}", spec.name)
        } else {
            format!("/{} x", spec.name)
        };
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
    assert_eq!(names("/de", true, true), ["debug"]);
    assert!(names("hello", true, true).is_empty());
    assert!(names("/rename bob", true, true).is_empty());
    assert!(names("/help\nx", true, true).is_empty());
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
    assert!(matches!(parse("/invite"), Parsed::Unknown(_)));
    let lines = help_lines().join("\n");
    assert!(lines.contains("create a code for a new direct chat"));
}
