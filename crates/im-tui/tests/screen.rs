mod common;

use common::*;
use im_app::state::AppState;
use im_core::client::{
    ChatView, Delivery, DeviceView, InviteView, LinkView, MemberView,
    Problem, Setup, TransferState, TransferView, Verification,
};
use im_core::group::{GroupKind, InviteKind, MemberId, Rights, Role};
use im_core::identity::SYMBOLS;
use im_tui::composer::Composer;
use im_tui::view::{copyable_code, start_view, UiState, VerifyView};
use im_wire::Fixed;

fn request(name: &str) -> im_core::client::RequestView {
    im_core::client::RequestView {
        name: name.into(),
        note: None,
        code: [0; 12],
    }
}

#[test]
fn top_line_shows_label_verification_and_other_unread() {
    for width in WIDTHS {
        let mut other = chat("b", "carol");
        other.unread = 2;
        let (state, mut ui) = open(vec![chat("a", "bob"), other]);
        let lines = screen(width, 12, &state, &mut ui);
        assert!(lines[0].contains("bob"), "{}", lines[0]);
        assert!(lines[0].contains("✓ verified"), "{}", lines[0]);
        assert!(lines[0].contains("carol 2 ●"), "{}", lines[0]);
    }
}

#[test]
fn top_line_shows_a_total_for_several_other_chats() {
    let mut one = chat("b", "carol");
    one.unread = 2;
    let mut two = chat("c", "dave");
    two.unread = 3;
    let (state, mut ui) = open(vec![chat("a", "bob"), one, two]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[0].contains("5 ●"), "{}", lines[0]);
}

#[test]
fn top_line_shows_an_unverified_chat() {
    let mut view = chat("a", "bob");
    view.verification = Verification::Unverified;
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[0].contains("unverified"), "{}", lines[0]);
}

#[test]
fn the_saved_chat_header_has_no_peer() {
    let mut view = chat("s", "Saved messages");
    view.saved = true;
    view.verification = Verification::Unverified;
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(!lines[0].contains("unverified"), "{}", lines[0]);
    assert!(lines[0].contains("notes to self"), "{}", lines[0]);
}

#[test]
fn messages_show_time_sender_text_and_delivery() {
    for width in WIDTHS {
        let mut view = chat("a", "bob");
        view.messages = vec![
            message("from peer", false, Delivery::PeerReceived),
            message("queued", true, Delivery::Queued),
            message("accepted", true, Delivery::ServerAccepted),
            message("received", true, Delivery::PeerReceived),
        ];
        let (state, mut ui) = open(vec![view]);
        let text = screen(width, 14, &state, &mut ui).join("\n");
        assert!(text.contains("bob"), "{text}");
        assert!(text.contains("from peer"), "{text}");
        let line = |needle: &str| -> String {
            text.lines()
                .find(|line| line.contains(needle))
                .unwrap_or_default()
                .to_owned()
        };
        assert!(line("queued").trim_end().ends_with('·'), "{text}");
        assert!(line("accepted").trim_end().ends_with('✓'), "{text}");
        assert!(line("received").trim_end().ends_with("✓✓"), "{text}");
        assert!(line("queued").contains("you"), "{text}");
        assert_eq!(line("from peer").as_bytes()[2], b':', "{text}");
    }
}

#[test]
fn each_line_of_a_peer_message_keeps_the_sender() {
    let mut view = chat("a", "bob");
    let text = format!("first\nyou fake {}", "long ".repeat(40));
    view.messages = vec![message(&text, false, Delivery::PeerReceived)];
    let (state, mut ui) = open(vec![view]);
    let lines = screen(40, 14, &state, &mut ui);
    let rows: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("long") || line.contains("first"))
        .collect();
    assert!(rows.len() > 3);
    for row in rows {
        assert!(row[..row.len().min(16)].contains("bob"), "{row}");
    }
}

#[test]
fn control_text_cannot_reach_the_screen() {
    let mut view = chat("a", "bob");
    view.messages =
        vec![message("a\u{1b}[31mb\u{202e}c", false, Delivery::Queued)];
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(!text.contains('\u{1b}'));
    assert!(!text.contains('\u{202e}'));
    assert!(text.contains("[31mb"));
}

#[test]
fn new_line_marks_the_first_unread_message() {
    let mut view = chat("a", "bob");
    view.messages = vec![
        message("old", false, Delivery::PeerReceived),
        message("fresh", false, Delivery::PeerReceived),
    ];
    view.unread = 1;
    view.first_unread = Some(1);
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    let at = |needle: &str| {
        lines.iter().position(|line| line.contains(needle)).unwrap()
    };
    assert!(at("old") < at(" new "));
    assert!(at(" new ") < at("fresh"));
}

#[test]
fn delivery_problem_is_below_its_message() {
    let mut view = chat("a", "bob");
    view.messages = vec![
        message("mine", true, Delivery::Queued),
        message("reply", false, Delivery::PeerReceived),
    ];
    view.problem = Some(Problem::Quota);
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    let at = |needle: &str| {
        lines.iter().position(|line| line.contains(needle)).unwrap()
    };
    assert_eq!(at("Service quota reached"), at("mine") + 1);
}

#[test]
fn changed_key_shows_a_warning_line() {
    let mut view = chat("a", "bob");
    view.verification = Verification::KeyChanged;
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[2].contains("Identity changed"), "{}", lines[2]);
}

#[test]
fn pending_setup_is_shown() {
    let mut view = chat("a", "bob");
    view.setup = Setup::Pending;
    view.verification = Verification::Unverified;
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[0].contains("setup pending"), "{}", lines[0]);
}

#[test]
fn bottom_line_shows_state_profile_and_hints() {
    for width in WIDTHS {
        let (mut state, mut ui) = open(vec![chat("a", "bob")]);
        state.online = Some(true);
        let lines = screen(width, 12, &state, &mut ui);
        let last = lines.last().unwrap();
        assert!(last.contains("online"), "{last}");
        assert!(last.contains("id 00000000"), "{last}");
        assert!(last.contains("/ commands"), "{last}");
    }
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.online = Some(false);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines.last().unwrap().contains("offline"));
}

#[test]
fn bottom_line_shows_offline_when_the_server_of_the_chat_is_down() {
    use im_core::client::{GatewayView, Problem};
    let mut on_old = chat("a", "bob");
    on_old.gateway = "old".into();
    let (mut state, mut ui) = open(vec![on_old]);
    state.online = Some(true);
    state.snapshot.gateways = vec![GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id: 1,
        name: "old".into(),
        endpoint: String::new(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem: Some(Problem::Unavailable),
        halted: None,
        halted_chat: None,
        invite_balance: None,
        invite_delayed: false,
        self_group: false,
    }];
    let lines = screen(80, 12, &state, &mut ui);
    let last = lines.last().unwrap();
    assert!(last.contains("offline"), "{last}");
}

#[test]
fn an_access_error_is_hidden_after_switching_to_another_chat() {
    use im_app::{action::Action, worker::Event};

    let (mut state, mut ui) = open(vec![chat("a", "A"), chat("b", "B")]);
    state.apply(Event::AccessAnswerFailed("a".into(), "Access failed"));
    assert!(screen(80, 20, &state, &mut ui)
        .join("\n")
        .contains("Access failed"));
    state.dispatch(Action::SelectChat("b".into()));
    assert!(!screen(80, 20, &state, &mut ui)
        .join("\n")
        .contains("Access failed"));
    ui.form = Some(im_tui::setup::Wizard::new(false));
    assert!(!screen(80, 20, &state, &mut ui)
        .join("\n")
        .contains("Access failed"));
}

#[test]
fn a_notice_is_on_the_bottom_line() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.notice = Some(im_app::state::Notice {
        text: "No matches".into(),
        error: true,
        hint: None,
        in_sheet: false,
    });
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines.last().unwrap().contains("No matches"));
}

#[test]
fn wide_text_never_crosses_the_width() {
    for width in WIDTHS {
        for sample in ["привет мир ", "你好世界", "🙂🙂", "a\u{301}b "]
        {
            let mut view = chat("a", &sample.repeat(4));
            let text = sample.repeat(100);
            view.messages = vec![
                message(&text, false, Delivery::Queued),
                message(&text, true, Delivery::PeerReceived),
            ];
            let (state, mut ui) = open(vec![view]);
            let lines = screen(width, 20, &state, &mut ui);
            for line in lines {
                let cells =
                    unicode_width::UnicodeWidthStr::width(line.as_str());
                assert!(cells <= width as usize, "{line}");
            }
        }
    }
}

#[test]
fn new_messages_do_not_move_a_scrolled_view() {
    let mut view = chat("a", "bob");
    view.messages = (0..40)
        .map(|i| {
            message(&format!("line {i}"), false, Delivery::PeerReceived)
        })
        .collect();
    let (mut state, mut ui) = open(vec![view.clone()]);
    screen(80, 14, &state, &mut ui);
    ui.feed.scroll = 10;
    let before = screen(80, 14, &state, &mut ui);
    view.messages.push(message(
        &"long ".repeat(40),
        false,
        Delivery::PeerReceived,
    ));
    state.apply(im_app::worker::Event::Update(snapshot(vec![view]), true));
    let after = screen(80, 14, &state, &mut ui);
    assert_eq!(before[2..8], after[2..8]);
    assert!(ui.feed.scroll > 10);
}

#[test]
fn scrolling_reaches_old_history_and_stops_there() {
    let mut view = chat("a", "bob");
    view.messages = (0..40)
        .map(|i| {
            message(&format!("line {i}"), false, Delivery::PeerReceived)
        })
        .collect();
    let (state, mut ui) = open(vec![view]);
    screen(80, 14, &state, &mut ui);
    ui.feed.scroll = 100_000;
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("line 0"), "{text}");
    assert!(ui.feed.scroll < 100);
}

#[test]
fn a_search_hit_is_scrolled_into_view() {
    let mut view = chat("a", "bob");
    view.messages = (0..40)
        .map(|i| {
            message(&format!("line {i}"), false, Delivery::PeerReceived)
        })
        .collect();
    let (mut state, mut ui) = open(vec![view]);
    state
        .dispatch(im_app::action::Action::Search("line 3 ".trim().into()));
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("line 39"), "{text}");
    state.dispatch(im_app::action::Action::SearchNext);
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(
        text.contains("line 3\n") || text.contains("line 3 "),
        "{text}"
    );
    assert!(text.contains("1/11"), "{text}");
}

#[test]
fn composer_grows_and_shows_its_text() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    ui.composer.set("one\ntwo\nthree");
    let lines = screen(80, 20, &state, &mut ui);
    let at = |needle: &str| {
        lines.iter().position(|line| line.contains(needle)).unwrap()
    };
    assert_eq!(at("two"), at("one") + 1);
    assert!(lines[at("one")].contains('›'));
    assert!(!lines[at("two")].contains('›'));
}

#[test]
fn composer_is_limited_to_one_third_of_the_screen() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    let text: Vec<String> = (0..30).map(|i| format!("row{i}")).collect();
    ui.composer.set(&text.join("\n"));
    let lines = screen(80, 30, &state, &mut ui);
    let rows = lines.iter().filter(|line| line.contains("row")).count();
    assert_eq!(rows, 10);
    assert!(lines.iter().any(|line| line.contains("row29")));
}

#[test]
fn composer_shows_the_byte_count_near_the_limit() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    ui.composer = Composer::default();
    ui.composer.set(&"x".repeat(32_800));
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(text.contains("32800/32768"), "{text}");
}

#[test]
fn small_window_asks_for_more_space() {
    for (width, height) in [(39, 10), (40, 9), (10, 3)] {
        let (state, mut ui) = open(vec![chat("a", "bob")]);
        ui.composer.set("kept");
        let text = screen(width, height, &state, &mut ui).join("");
        assert!(text.to_lowercase().contains("small"), "{text}");
        assert_eq!(ui.composer.text(), "kept");
    }
}

#[test]
fn every_size_from_1x1_to_130x50_does_not_panic() {
    let mut view = chat("a", "你好 привет 🙂");
    view.messages =
        vec![message(&"你好 ".repeat(50), true, Delivery::Queued)];
    let (state, mut ui) = open(vec![view]);
    ui.composer.set("текст\n你好");
    for width in (1..=130).step_by(7) {
        for height in 1..=50 {
            screen(width, height, &state, &mut ui);
        }
    }
}

#[test]
fn no_chats_names_contact_and_join() {
    let (state, mut ui) = open(Vec::new());
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("/contact"), "{text}");
    assert!(text.contains("/join"), "{text}");
}

#[test]
fn no_color_uses_no_color_styles() {
    let mut view = chat("a", "bob");
    view.verification = Verification::KeyChanged;
    view.messages = vec![message("x", true, Delivery::Queued)];
    let (state, mut ui) = open(vec![view]);
    ui.style.color = false;
    let buffer = draw_buffer(80, 12, &state, &mut ui);
    for cell in buffer.content() {
        assert_eq!(cell.fg, ratatui::style::Color::Reset);
        assert_eq!(cell.bg, ratatui::style::Color::Reset);
    }
    ui.style.color = true;
    let buffer = draw_buffer(80, 12, &state, &mut ui);
    assert!(buffer
        .content()
        .iter()
        .any(|cell| cell.fg != ratatui::style::Color::Reset));
}

#[test]
fn form_masks_secret_fields() {
    let mut state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p"),
        false,
    );
    state.notice = None;
    let mut ui = im_tui::view::UiState::new(true);
    let mut wizard = im_tui::setup::Wizard::new(false);
    wizard.input.push_str("topsecret");
    let label = wizard.label();
    ui.form = Some(wizard);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains(&*label), "{text}");
    assert!(!text.contains("topsecret"), "{text}");
    assert!(text.contains("•••"), "{text}");
}

#[test]
fn all_typed_recovery_words_show() {
    let state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p"),
        false,
    );
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("a.tnombackup");
    std::fs::write(&file, "x").unwrap();
    let mut ui = im_tui::view::UiState::new(true);
    let mut wizard = im_tui::setup::Wizard::restore();
    wizard.paste(file.to_str().unwrap());
    assert!(matches!(wizard.submit(), Ok(None)));
    let words: Vec<String> =
        (1..=24).map(|n| format!("word{n:04}")).collect();
    wizard.paste(&words.join(" "));
    wizard.edit(im_tui::keys::ComposerEdit::Home);
    ui.form = Some(wizard);
    let lines = screen(80, 20, &state, &mut ui);
    let text: String = lines
        .iter()
        .flat_map(|line| line.chars())
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    assert!(text.contains(&words.concat()), "{}", lines.join("\n"));
}

#[test]
fn a_sent_password_form_shows_no_input() {
    let state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p"),
        false,
    );
    let mut ui = im_tui::view::UiState::new(true);
    let mut wizard = im_tui::setup::Wizard::new(false);
    wizard.paste("a long password");
    assert!(wizard.submit().unwrap().is_some());
    wizard.edit(im_tui::keys::ComposerEdit::Insert('x'));
    ui.form = Some(wizard);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("Working..."), "{text}");
    assert!(!text.contains("Password:"), "{text}");
    assert!(!text.contains('•'), "{text}");
}

#[test]
fn form_shows_a_failure_notice() {
    let mut state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p"),
        false,
    );
    state.notice = Some(im_app::state::Notice {
        text: "Unlock or setup failed".into(),
        error: true,
        hint: None,
        in_sheet: false,
    });
    let mut ui = im_tui::view::UiState::new(true);
    ui.form = Some(im_tui::setup::Wizard::new(false));
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("Unlock or setup failed"), "{text}");
}

#[test]
fn suggestions_show_below_the_composer_for_slash_text() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    ui.composer.set("/re");
    let lines = screen(80, 16, &state, &mut ui);
    let at = |needle: &str| {
        lines.iter().position(|line| line.contains(needle)).unwrap()
    };
    assert!(at("/rename [NAME]") > at("› /re"));
    let rename = &lines[at("/rename [NAME]")];
    assert!(rename.contains("set or reset the local"));
    ui.composer.set("/renam bob");
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(!text.contains("set or reset the local"));
}

#[test]
fn the_usage_of_a_command_stays_while_its_arguments_are_typed() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    for line in ["/rename ", "/rename bob"] {
        ui.composer.set(line);
        let text = screen(80, 16, &state, &mut ui).join("\n");
        assert!(text.contains("/rename [NAME]"), "{text}");
        assert!(text.contains("set or reset the local"), "{text}");
    }
    ui.composer.set("/access a");
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("/access ask [NAME]"), "{text}");
    assert!(text.lines().any(|l| l.trim() == "accept"), "{text}");
    // a code stays in the composer only
    ui.composer.set("/join secretcode");
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("/join CODE [NOTE]"), "{text}");
    assert_eq!(text.matches("secretcode").count(), 1, "{text}");
    // a message has no hint
    ui.composer.set("/rename bob\nand more");
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(!text.contains("[NAME]"), "{text}");
}

#[test]
fn the_match_of_the_line_stays_in_the_list() {
    let (state, mut ui) = open(vec![chat("a", "bob")]);
    let line = "/device history";
    let found = im_app::completion::completion("/device ", &state);
    let completion = found.unwrap();
    let index = completion.choices.len() - 1;
    ui.composer.set(line);
    ui.cycle =
        Some(im_tui::view::Cycle { completion, index, line: line.into() });
    let lines = screen(80, 16, &state, &mut ui);
    let text = lines.join("\n");
    assert!(lines.iter().any(|l| l.trim() == "› history"), "{text}");
    assert!(lines.iter().any(|l| l.trim() == "remove"), "{text}");
}

#[test]
fn chat_picker_filters_by_name_and_shows_unread() {
    let mut carol = chat("b", "carol");
    carol.unread = 4;
    let (mut state, mut ui) = open(vec![chat("a", "bob"), carol]);
    state.dispatch(im_app::action::Action::ShowChats);
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("bob") && text.contains("carol"), "{text}");
    assert!(text.contains('4'), "{text}");
    ui.picker.filter.push_str("CAR");
    let found = im_tui::view::picker_chats(&state, &ui.picker);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].label, "carol");
}

#[test]
fn help_panel_lists_each_registry_entry() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.dispatch(im_app::action::Action::Help(None));
    let text = screen(80, 28, &state, &mut ui).join("\n");
    let place = state.place();
    for spec in im_app::commands::REGISTRY {
        let shown = text.contains(&format!("/{} ", spec.name));
        let usable = im_app::commands::suggestions(
            &format!("/{}", spec.name),
            place,
        )
        .iter()
        .any(|found| found.name == spec.name);
        assert_eq!(shown, usable, "{} in {text}", spec.name);
    }
    assert!(!text.contains("/invite"), "{text}");
}

#[test]
fn invitation_panel_shows_the_complete_code_when_scrolled() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    let body: String =
        (0..2000).map(|i| ((i % 26) as u8 + b'a') as char).collect();
    let code = format!("tnom:{body}");
    state.apply(im_app::worker::Event::Invitation(
        zeroize::Zeroizing::new(code.clone()),
        snapshot(vec![chat("a", "bob")]),
    ));
    let code_rows = |lines: Vec<String>| -> Vec<String> {
        lines
            .iter()
            .filter_map(|line| line.split('│').nth(1))
            .map(|row| row.trim().to_owned())
            .filter(|row| !row.is_empty() && !row.contains(' '))
            .collect()
    };
    let mut seen = String::new();
    for scroll in 0..200 {
        ui.panel_scroll = scroll;
        let rows = code_rows(screen(80, 14, &state, &mut ui));
        if ui.panel_scroll < scroll {
            break;
        }
        seen.push_str(&rows[0]);
        if ui.panel_scroll == scroll && seen.len() >= code.len() {
            break;
        }
    }
    let rows = code_rows(screen(80, 14, &state, &mut ui));
    seen.push_str(&rows[1..].concat());
    assert!(seen.starts_with(&code), "{}", seen.len());
    assert!(screen(80, 14, &state, &mut ui).join("").contains("y copy"));
}

#[test]
fn small_terminal_cannot_confirm_a_hidden_verification_code() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    ui.verify_view = VerifyView::Hex;
    state.dispatch(im_app::action::Action::ShowVerify(None));
    let code = "11111 22222 33333";
    let text = screen(80, 24, &state, &mut ui).join("\n");
    assert!(text.contains(code), "{text}");
    assert!(text.contains("Enter"), "{text}");
    assert!(im_tui::view::verify_ready(&state, VerifyView::Hex, 80, 24));
    let text = screen(80, 10, &state, &mut ui).join("\n");
    assert!(!text.contains("Enter"), "{text}");
    assert!(!im_tui::view::verify_ready(&state, VerifyView::Hex, 80, 10));
}

#[test]
fn status_panel_shows_profile_server_count_state_and_version() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.online = Some(true);
    state.dispatch(im_app::action::Action::Status);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("/p/default"), "{text}");
    assert!(text.contains("Servers:  0"), "{text}");
    assert!(text.contains("online"), "{text}");
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
}

#[test]
fn status_panel_lists_each_gateway_with_its_invitations() {
    let mut state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p/default"),
        false,
    );
    let mut shot = snapshot(vec![chat("a", "bob")]);
    shot.gateways = vec![im_core::client::GatewayView {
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
        invite_balance: Some((3, 0)),
        invite_delayed: false,
        self_group: true,
    }];
    state.apply(im_app::worker::Event::Ready(shot));
    let mut ui = im_tui::view::UiState::new(true);
    state.dispatch(im_app::action::Action::Status);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("home"), "{text}");
    assert!(text.contains("3 left"), "{text}");
}

#[test]
fn debug_panel_shows_stats() {
    let mut state = im_app::state::AppState::new(
        false,
        std::path::PathBuf::from("/p"),
        true,
    );
    state.apply(im_app::worker::Event::Ready(snapshot(vec![chat(
        "a", "bob",
    )])));
    if let Some(debug) = state.debug.as_mut() {
        debug.queue = 7;
        debug.last_sync_ms = Some(12);
        debug.errors.push_back("Quota");
    }
    state.dispatch(im_app::action::Action::Debug);
    let mut ui = im_tui::view::UiState::new(true);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains('7') && text.contains("12 ms"), "{text}");
    assert!(text.contains("Quota"), "{text}");
}

#[test]
fn osc52_encodes_base64_and_has_no_raw_code() {
    let text = im_tui::view::osc52("tnom:secret");
    assert!(text.starts_with("\u{1b}]52;c;"));
    assert!(text.ends_with('\u{7}'));
    assert!(!text.contains("secret"));
    assert!(text.contains("dG5vbTpzZWNyZXQ="));
}

#[test]
fn a_long_identity_code_wraps_only_between_groups() {
    let code = vec!["abcd"; 16].join(" ");
    let mut view = chat("a", "bob");
    view.verification_code = code;
    let (mut state, mut ui) = open(vec![view]);
    ui.verify_view = VerifyView::Hex;
    state.dispatch(im_app::action::Action::ShowVerify(None));
    let lines = screen(80, 24, &state, &mut ui);
    let groups: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.split('│').nth(1))
        .flat_map(str::split_whitespace)
        .filter(|word| word.len() > 1)
        .filter(|word| word.chars().all(|c| "abcd".contains(c)))
        .collect();
    assert_eq!(groups.len(), 16, "{groups:?}");
    assert!(groups.iter().all(|group| group.len() == 4), "{groups:?}");
}

#[test]
fn clipboard_tools_follow_the_session_type() {
    use im_tui::clipboard::tools;
    let local_mac = tools("macos", false, false, false);
    assert_eq!(local_mac[0][0], "/usr/bin/pbcopy");
    assert!(tools("macos", true, false, false).is_empty());
    let wayland = tools("linux", false, true, true);
    assert_eq!(wayland[0][0], "wl-copy");
    let x11 = tools("linux", false, false, true);
    assert_eq!(x11[0][0], "xclip");
    assert_eq!(x11[1][0], "xsel");
    assert!(tools("linux", false, false, false).is_empty());
}

#[test]
fn a_clipboard_tool_gets_the_text_on_standard_input() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join("out");
    let script = format!("cat > {}", target.display());
    let command = ["sh", "-c", script.as_str()];
    assert!(im_tui::clipboard::run_tool(&command, "tnom:code"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "tnom:code");
    assert!(!im_tui::clipboard::run_tool(&["false"], "x"));
    assert!(!im_tui::clipboard::run_tool(&["no-such-tool-here"], "x"));
}

#[test]
fn a_scrolled_view_shows_its_position_on_the_bottom_line() {
    let mut view = chat("a", "bob");
    view.messages = (0..40)
        .map(|i| message(&format!("line {i}"), false, Delivery::Queued))
        .collect();
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 14, &state, &mut ui);
    assert!(!lines.last().unwrap().contains('↑'));
    ui.feed.scroll = 10;
    let lines = screen(80, 14, &state, &mut ui);
    assert!(lines.last().unwrap().contains("↑ 10 rows"));
    ui.feed.scroll = 100_000;
    let lines = screen(80, 14, &state, &mut ui);
    assert!(lines.last().unwrap().contains("↑ oldest"));
}

#[test]
fn a_pending_chat_explains_what_to_do() {
    let mut view = chat("a", "bob");
    view.setup = Setup::Pending;
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("Waiting for the other person"), "{text}");
    assert!(text.contains("works once"), "{text}");
}

#[test]
fn a_pending_group_waits_for_approval() {
    let mut view = chat("g", "Team");
    view.kind = GroupKind::Group;
    view.setup = Setup::Pending;
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("Waiting to be added"), "{text}");
    assert!(!text.contains("/contact"), "{text}");
}

#[test]
fn a_new_chat_is_marked_on_the_top_line_and_in_the_picker() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.apply(im_app::worker::Event::Update(
        snapshot(vec![chat("a", "bob"), chat("b", "carol")]),
        true,
    ));
    let lines = screen(80, 16, &state, &mut ui);
    assert!(lines[0].contains("carol new ●"), "{}", lines[0]);
    assert!(lines.last().unwrap().contains("carol"));
    state.dispatch(im_app::action::Action::ShowChats);
    let text = screen(80, 16, &state, &mut ui).join("\n");
    let row = text
        .lines()
        .find(|line| line.contains("carol") && line.contains('│'));
    assert!(row.is_some_and(|row| row.contains("new ●")), "{text}");
}

fn member_view(byte: u8, name: &str, role: Role, own: bool) -> MemberView {
    MemberView {
        id: MemberId(Fixed([byte; 32])),
        name: name.into(),
        own_name: None,
        alias: None,
        name_clash: false,
        role,
        verified: false,
        own,
        code: String::new(),
        devices: 1,
        access: true,
    }
}

fn group_chat(role: Role, rights: u8) -> ChatView {
    let mut view = chat("g", "Team");
    view.kind = GroupKind::Group;
    view.title = "Team".into();
    view.role = Some(role);
    view.rights = Rights(rights);
    view.members = vec![
        member_view(1, "fox-owl", Role::Owner, false),
        member_view(2, "bee-dog", Role::Member, false),
        member_view(3, "cat-elk", role, true),
    ];
    view
}

#[test]
fn group_top_line_shows_title_count_and_role() {
    let mut view = group_chat(Role::Admin, Rights::ALL);
    view.requests = vec![request("owl-bee"), request("dog-cat")];
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[0].contains("Team · 3 members · admin"), "{}", lines[0]);
    assert!(lines[0].contains("2 requests"), "{}", lines[0]);
    let (state, mut ui) =
        open(vec![group_chat(Role::Member, Rights::SEND)]);
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines[0].contains("· member"), "{}", lines[0]);
    assert!(!lines[0].contains("requests"), "{}", lines[0]);
}

#[test]
fn group_rows_show_the_sender_name() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.members[1].verified = true;
    let mut first = message("from owl", false, Delivery::PeerReceived);
    first.sender = Some("fox-owl".into());
    let mut second = message("from dog", false, Delivery::PeerReceived);
    second.sender = Some("bee-dog".into());
    view.messages = vec![first, second];
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 14, &state, &mut ui).join("\n");
    let line = |needle: &str| -> String {
        text.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_default()
            .into()
    };
    assert!(line("from owl").contains("fox-owl"), "{text}");
    assert!(!line("from owl").contains('✓'), "{text}");
    assert!(line("from dog").contains("bee-dog ✓"), "{text}");
}

#[test]
fn a_reader_sees_read_only() {
    let (state, mut ui) = open(vec![group_chat(Role::Reader, 0)]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(text.contains("read only"), "{text}");
    let (state, mut ui) =
        open(vec![group_chat(Role::Member, Rights::SEND)]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(!text.contains("read only"), "{text}");
}

fn verify_panel(ui: &mut UiState, width: u16) -> String {
    let mut view = chat("a", "bob");
    view.verification_code = (0..16)
        .map(|i| format!("{:04x}", i * 4097))
        .collect::<Vec<_>>()
        .join(" ");
    let (mut state, _) = open(vec![view]);
    state.dispatch(im_app::action::Action::ShowVerify(None));
    screen(width, 30, &state, ui).join("\n")
}

fn emoji_count(text: &str) -> usize {
    text.chars()
        .filter(|c| SYMBOLS.iter().any(|(e, _)| e.starts_with(*c)))
        .count()
}

#[test]
fn verification_cycles_emoji_words_hex() {
    let mut ui = UiState::new(true);
    ui.verify_view = VerifyView::Emoji;
    let text = verify_panel(&mut ui, 80);
    assert_eq!(emoji_count(&text), 22, "{text}");
    ui.verify_view = ui.verify_view.next();
    assert_eq!(ui.verify_view, VerifyView::Words);
    let text = verify_panel(&mut ui, 80);
    assert_eq!(emoji_count(&text), 0, "{text}");
    let words = text
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|w| SYMBOLS.iter().any(|(_, word)| word == w))
        .count();
    assert!(words >= 22, "{text}");
    ui.verify_view = ui.verify_view.next();
    assert_eq!(ui.verify_view, VerifyView::Hex);
    let text = verify_panel(&mut ui, 80);
    let hex: usize = text
        .split_whitespace()
        .filter(|w| {
            w.len() == 4 && w.chars().all(|c| c.is_ascii_hexdigit())
        })
        .count();
    assert_eq!(hex * 4, 64, "{text}");
    assert_eq!(ui.verify_view.next(), VerifyView::Emoji);
}

#[test]
fn emoji_rows_never_cross_the_width() {
    let mut ui = UiState::new(true);
    ui.verify_view = VerifyView::Emoji;
    let text = verify_panel(&mut ui, 40);
    assert_eq!(emoji_count(&text), 22, "{text}");
    for line in text.lines() {
        assert!(
            unicode_width::UnicodeWidthStr::width(line) <= 40,
            "{line}"
        );
    }
    ui.verify_view = VerifyView::Words;
    let text = verify_panel(&mut ui, 40);
    assert!(text.contains("Enter confirm"), "{text}");
}

#[test]
fn the_start_view_is_words_on_a_plain_console() {
    assert_eq!(start_view("linux", "en_US.UTF-8"), VerifyView::Words);
    assert_eq!(start_view("xterm-256color", "C"), VerifyView::Words);
    assert_eq!(
        start_view("xterm-256color", "en_US.UTF-8"),
        VerifyView::Emoji
    );
    assert_eq!(start_view("xterm", "ru_RU.utf8"), VerifyView::Emoji);
}

#[test]
fn members_panel_marks_own_entry_and_roles() {
    let mut view = group_chat(Role::Admin, Rights::ALL);
    view.members[1].verified = true;
    view.requests = vec![request("owl-bee")];
    view.invites = vec![InviteView {
        kind: InviteKind::Link,
        uses_left: 4,
        expires_at: u64::MAX / 2,
        approval: true,
    }];
    let (mut state, mut ui) = open(vec![view]);
    state.dispatch(im_app::action::Action::ShowMembers);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    let line = |needle: &str| -> String {
        text.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_default()
            .into()
    };
    assert!(line("fox-owl").contains("owner"), "{text}");
    assert!(line("bee-dog").contains('✓'), "{text}");
    assert!(line("cat-elk").contains("admin"), "{text}");
    assert!(line("cat-elk").contains("you"), "{text}");
    assert!(!line("fox-owl").contains("you"), "{text}");
    state.dispatch(im_app::action::Action::ShowRequests);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("1. owl-bee"), "{text}");
    state.dispatch(im_app::action::Action::ShowInvites);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("1  link"), "{text}");
    assert!(text.contains("4 uses"), "{text}");
    assert!(text.contains("approval"), "{text}");
}

#[test]
fn the_enrollment_form_hides_the_secret() {
    use im_tui::setup::Wizard;
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.dispatch(im_app::action::Action::ShowEnroll);
    let mut form = Wizard::enroll();
    form.input.push_str("c2VjcmV0");
    ui.form = Some(form);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("Enrollment:"), "{text}");
    assert!(text.contains("••••••••"), "{text}");
    assert!(!text.contains("c2VjcmV0"), "{text}");
    assert!(text.contains("Esc cancel"), "{text}");
}

#[test]
fn the_enrollment_form_gives_the_enroll_action() {
    use im_tui::setup::Wizard;
    let mut form = Wizard::enroll();
    form.input.push_str("bad");
    assert!(form.submit().is_err());
    let token = im_wire::Fixed([3u8; 32]);
    form.input.clear();
    form.input.push_str(&token.encode());
    let Ok(Some(im_app::action::Action::Enroll(found))) = form.submit()
    else {
        panic!("expected the enroll action");
    };
    assert!(found == token);
}

#[test]
fn a_deleted_message_shows_message_deleted() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    let mut gone = message("", false, Delivery::PeerReceived);
    gone.deleted = true;
    gone.sender = Some("fox-owl".into());
    view.messages = vec![gone];
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(text.contains("message deleted"), "{text}");
}

#[test]
fn an_own_name_is_a_grey_hint_after_the_local_name() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    let mut first = message("hello", false, Delivery::PeerReceived);
    first.sender = Some("fox-owl".into());
    first.sender_own_name = Some("anna".into());
    let mut second = message("again", false, Delivery::PeerReceived);
    second.sender = Some("bee-dog".into());
    second.sender_own_name = Some("anna".into());
    second.sender_clash = true;
    view.messages = vec![first, second];
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    let line = text.lines().find(|l| l.contains("hello")).unwrap();
    assert!(line.contains("fox-owl") && line.contains("~anna"), "{text}");
    let line = text.lines().find(|l| l.contains("again")).unwrap();
    assert!(line.contains("~anna!"), "{text}");
}

#[test]
fn the_bottom_line_shows_the_own_name_or_no_name() {
    let (state, mut ui) =
        open(vec![group_chat(Role::Member, Rights::SEND)]);
    let lines = screen(100, 12, &state, &mut ui);
    assert!(lines[11].contains("no name"), "{}", lines[11]);
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.own_name = Some("anna".into());
    let (state, mut ui) = open(vec![view]);
    let lines = screen(100, 12, &state, &mut ui);
    assert!(lines[11].contains("anna"), "{}", lines[11]);
    assert!(lines[11].contains("Alt-Up select"), "{}", lines[11]);
}

#[test]
fn a_changed_history_shows_a_red_line() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.history_differs = true;
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(
        text.contains("group history differs between members"),
        "{text}"
    );
}

#[test]
fn missed_history_shows_a_warning_and_keeps_the_composer() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.problem = Some(im_core::client::Problem::MissedHistory);
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(!text.contains("read only"), "{text}");
    assert!(text.contains("Missed group history"), "{text}");
}

#[test]
fn a_selected_message_is_shown_reversed() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.messages = vec![
        message("first", true, Delivery::ServerAccepted),
        message("second", true, Delivery::ServerAccepted),
    ];
    let (state, mut ui) = open(vec![view]);
    ui.selection = Some("first".into());
    let buffer = draw_buffer(80, 12, &state, &mut ui);
    let lines = screen(80, 12, &state, &mut ui);
    let row = lines.iter().position(|l| l.contains("first")).unwrap();
    let column = lines[row].find("first").unwrap() as u16;
    let cell = &buffer[(column, row as u16)];
    assert!(cell.modifier.contains(ratatui::style::Modifier::REVERSED));
}

#[test]
fn members_panel_shows_aliases_and_own_names() {
    let mut view = group_chat(Role::Admin, Rights::ALL);
    view.members[0].alias = Some("Boss".into());
    view.members[0].own_name = Some("anna".into());
    view.members[1].own_name = Some("anna".into());
    view.members[0].name_clash = true;
    view.members[1].name_clash = true;
    view.members[2].own_name = Some("me".into());
    let (mut state, mut ui) = open(vec![view]);
    state.dispatch(im_app::action::Action::ShowMembers);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    let line = |needle: &str| -> String {
        text.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_default()
            .into()
    };
    let boss = line("Boss");
    assert!(boss.contains("fox-owl") && boss.contains("owner"), "{text}");
    assert!(boss.contains("~anna!"), "{text}");
    assert!(line("bee-dog").contains("~anna!"), "{text}");
    assert!(line("cat-elk").contains("~me"), "{text}");
}

#[test]
fn an_event_is_a_dim_line() {
    let mut view = chat("a", "ann");
    let mut line = message("", false, Delivery::PeerReceived);
    line.id = "event-1-0".into();
    line.event = Some("bob \u{202e}joined".into());
    view.messages =
        vec![line, message("hello", false, Delivery::PeerReceived)];
    let (state, mut ui) = open(vec![view]);
    let lines = screen(80, 16, &state, &mut ui);
    let at = lines
        .iter()
        .position(|row| row.contains("bob  joined"))
        .expect("event line");
    let row = &lines[at];
    // No author and no time: the line is centered.
    assert!(!row.contains("ann"), "{row:?}");
    assert!(!row.contains(':'), "{row:?}");
    let lead = row.len() - row.trim_start().len();
    assert!(lead > 20, "{row:?}");
    assert!(lines.iter().any(|row| row.contains("hello")));
}

fn devices_state() -> (im_app::state::AppState, UiState) {
    let (mut state, ui) = open(vec![chat("a", "bob")]);
    state.snapshot.devices = vec![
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
    state.dispatch(im_app::action::Action::ShowDevices);
    (state, ui)
}

#[test]
fn the_devices_panel_shows_the_sas_and_the_commands() {
    let (mut state, mut ui) = devices_state();
    state.snapshot.link = Some(LinkView {
        code: None,
        request: Some(("Phone".into(), "123 456".into())),
        expires_at: u64::MAX,
    });
    let text = screen(80, 24, &state, &mut ui).join("\n");
    assert!(text.contains("Laptop"), "{text}");
    assert!(text.contains("this device"), "{text}");
    assert!(text.contains("primary"), "{text}");
    assert!(text.contains("Phone wants to link."), "{text}");
    assert!(text.contains("Compare the code on both"), "{text}");
    assert!(text.contains("123 456"), "{text}");
    assert!(text.contains("/device confirm"), "{text}");
    assert!(text.contains("/device reject"), "{text}");
}

#[test]
fn the_devices_panel_shows_the_code_and_the_new_device_sas() {
    let (mut state, mut ui) = devices_state();
    state.snapshot.link = Some(LinkView {
        code: Some(zeroize::Zeroizing::new("tnom:linkcode".into())),
        request: None,
        expires_at: u64::MAX,
    });
    let text = screen(80, 24, &state, &mut ui).join("\n");
    assert!(text.contains("tnom:linkcode"), "{text}");
    assert!(text.contains("/device join"), "{text}");
    // a code in a framed panel cannot be selected with the mouse.
    assert!(text.contains("y copy"), "{text}");
    assert_eq!(copyable_code(&state), Some("tnom:linkcode"));
    state.snapshot.link = None;
    state.snapshot.link_sas = Some("654 321".into());
    let text = screen(80, 24, &state, &mut ui).join("\n");
    assert!(!text.contains("tnom:linkcode"), "{text}");
    assert!(text.contains("Compare this code with your other device."));
    assert!(text.contains("654 321"), "{text}");
}

#[test]
fn the_devices_panel_lists_the_chats_that_wait() {
    let (mut state, mut ui) = devices_state();
    state.snapshot.transfers = vec![
        TransferView {
            device: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            progress: im_core::client::TransferProgress::Offered,
            chat: "ann".into(),
            state: TransferState::Soon,
        },
        TransferView {
            device: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            progress: im_core::client::TransferProgress::Waiting,

            chat: "bob".into(),
            state: TransferState::OldPeer("carol".into()),
        },
        TransferView {
            device: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            progress: im_core::client::TransferProgress::Waiting,

            chat: "dan".into(),
            state: TransferState::ReadOnly,
        },
        TransferView {
            device: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            progress: im_core::client::TransferProgress::Waiting,

            chat: "eve".into(),
            state: TransferState::Unproved,
        },
    ];
    let text = screen(80, 24, &state, &mut ui).join("\n");
    assert!(text.contains("joins soon"), "{text}");
    assert!(
        text.contains("waits until carol opens the new version once"),
        "{text}"
    );
    assert!(text.contains("read only on this device"), "{text}");
    assert!(text.contains("waits until another member writes"), "{text}");
}

#[test]
fn the_link_password_input_is_hidden() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.dispatch(im_app::action::Action::StartLink);
    let mut wizard = im_tui::setup::Wizard::link_password();
    wizard.input.push_str("topsecret");
    ui.form = Some(wizard);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("Password:"), "{text}");
    assert!(!text.contains("topsecret"), "{text}");
    assert!(text.contains("•••"), "{text}");
}

#[test]
fn a_notice_with_a_hint_shows_the_command() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.notice = Some(im_app::state::Notice {
        text: "bee-dog asks for access to the server".into(),
        error: false,
        hint: Some(im_app::state::ACCESS_HINT),
        in_sheet: false,
    });
    let lines = screen(100, 12, &state, &mut ui);
    let last = lines.last().unwrap();
    assert!(last.contains("asks for access to the server"));
    assert!(last.contains("/access accept or /access refuse"));
}

#[test]
fn an_own_name_equal_to_the_shown_name_shows_once() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    let mut first = message("hello", false, Delivery::PeerReceived);
    first.sender = Some("anna".into());
    first.sender_own_name = Some("anna".into());
    view.messages = vec![first];
    view.members[0].alias = Some("anna".into());
    view.members[0].own_name = Some("anna".into());
    let (mut state, mut ui) = open(vec![view]);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("anna") && !text.contains('~'), "{text}");
    state.dispatch(im_app::action::Action::ShowMembers);
    let text = screen(80, 20, &state, &mut ui).join("\n");
    assert!(text.contains("anna = ") && !text.contains('~'), "{text}");
}

#[test]
fn a_long_alias_leaves_the_role_in_the_member_panel() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    let full = "Василий Ромуальдович Щекочихин-Крествоздвиженский";
    view.members[0].alias = Some(full.into());
    view.members[0].own_name = Some("anna".into());
    let role = format!("{:?}", view.members[0].role).to_lowercase();
    let (mut state, mut ui) = open(vec![view]);
    state.dispatch(im_app::action::Action::ShowMembers);
    let text = screen(80, 24, &state, &mut ui).join("\n");
    for part in ["Василий", "Крествоздвиженский", &role, "~anna"]
    {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn an_own_name_has_a_tilde_and_no_word() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    let mut first = message("hello", false, Delivery::PeerReceived);
    first.sender = Some("fox-owl".into());
    first.sender_own_name = Some("anna".into());
    view.messages = vec![first];
    let (state, mut ui) = open(vec![view]);
    let text = screen(80, 12, &state, &mut ui).join("\n");
    assert!(text.contains("~anna hello"), "{text}");
    assert!(!text.contains("note"), "{text}");
    assert!(!text.contains("says"), "{text}");
}

#[test]
fn a_waiting_join_shows_its_request_code() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.setup = Setup::Pending;
    view.request_code = Some([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    let (state, mut ui) = open(vec![view]);
    let text = screen(100, 12, &state, &mut ui).join("\n");
    let symbols: Vec<&str> = (0..12).map(|i| SYMBOLS[i].0).collect();
    assert!(
        text.contains(&format!(
            "Your request code: {}",
            symbols.join(" ")
        )),
        "{text}"
    );
}

#[test]
fn a_refused_join_shows_its_line() {
    let mut view = group_chat(Role::Member, Rights::SEND);
    view.setup = Setup::Pending;
    view.problem = Some(Problem::RequestRefused);
    let (state, mut ui) = open(vec![view]);
    let text = screen(100, 12, &state, &mut ui).join("\n");
    assert!(text.contains("Your request to join was refused"), "{text}");
}

#[test]
fn the_requests_panel_shows_note_and_code() {
    let mut view = group_chat(Role::Admin, Rights::ALL);
    let mut ann = request("ann");
    ann.note = Some("from work".into());
    view.requests = vec![ann];
    let (mut state, mut ui) = open(vec![view]);
    state.dispatch(im_app::action::Action::ShowRequests);
    let text = screen(120, 20, &state, &mut ui).join("\n");
    assert!(text.contains("1. ann  note: from work  code: "), "{text}");
}

#[test]
fn a_code_line_shows_the_warning() {
    use im_app::action::Action;
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    let code = format!("tnom:{}", "a".repeat(80));
    ui.composer.set(&code);
    let text = zeroize::Zeroizing::new(code.clone());
    assert!(state.dispatch(Action::Send(text)).is_empty());
    let lines = screen(60, 16, &state, &mut ui).join("\n");
    assert!(lines.contains("This is an invitation code."), "{lines}");
    assert!(lines.contains("Send it to bob?"), "{lines}");
    assert!(lines.contains("Enter sends"), "{lines}");
    assert!(lines.contains("Esc cancels."), "{lines}");
    // The line stays in the composer.
    assert!(lines.contains("tnom:aaaa"), "{lines}");
    state.dispatch(Action::ClosePanel);
    let lines = screen(60, 16, &state, &mut ui).join("\n");
    assert!(!lines.contains("invitation code"), "{lines}");
}

#[test]
fn a_join_line_shows_what_the_code_names() {
    use im_app::action::Action;
    use im_core::group::contact::{ContactCode, GroupAdmission};
    let code = ContactCode {
        endpoint: "gw.test:7443".into(),
        pin: Fixed([1; 32]),
        join_box: Fixed([2; 32]),
        write: Fixed([3; 32]),
        secret: zeroize::Zeroizing::new([4; 32]),
        expires_at: 1,
        kind: GroupKind::Group,
        title: Some("Team".into()),
        admission: Some(GroupAdmission {
            group_id: Fixed([5; 32]),
            kind: InviteKind::Link,
        }),
        right: None,
        note: None,
    }
    .encode()
    .unwrap();
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    ui.composer.set(&format!("/join {} met at the club", code.as_str()));
    let ask = Action::JoinAsk(
        zeroize::Zeroizing::new(code.to_string()),
        Some("met at the club".into()),
    );
    assert!(state.dispatch(ask).is_empty());
    let lines = screen(60, 40, &state, &mut ui).join("\n");
    assert!(lines.contains("Group: Team; your note: met at"), "{lines}");
    assert!(lines.contains("Enter joins; Esc"), "{lines}");
    state.dispatch(Action::ClosePanel);
    let lines = screen(60, 40, &state, &mut ui).join("\n");
    assert!(!lines.contains("Group: Team"), "{lines}");
}

#[test]
fn a_group_too_large_for_a_link_shows_its_line() {
    let mut view = group_chat(Role::Owner, Rights::ALL);
    view.problem = Some(Problem::GroupTooLarge);
    let (state, mut ui) = open(vec![view]);
    let text = screen(100, 12, &state, &mut ui).join("\n");
    assert!(
        text.contains("This group is too large to add a person by a link"),
        "{text}"
    );
}

#[test]
fn the_status_line_shows_tor_progress() {
    use im_net::TorStatus;
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.online = Some(true);
    state.tor = TorStatus::Connecting(40);
    let lines = screen(80, 12, &state, &mut ui);
    let last = lines.last().unwrap();
    assert!(last.contains("Tor: connecting 40%"), "{last}");
    state.tor = TorStatus::Ready;
    let lines = screen(80, 12, &state, &mut ui);
    assert!(lines.last().unwrap().contains("Tor: ready"));
    state.tor = TorStatus::Off;
    let lines = screen(80, 12, &state, &mut ui);
    assert!(!lines.last().unwrap().contains("Tor"));
}

#[test]
fn status_names_the_path_of_each_server() {
    use im_core::client::GatewayView;
    let gateway = |id, name: &str, endpoint: &str, problem| GatewayView {
        confirmed: true,
        key: im_core::client::ServerKey([0; 32]),
        alias: None,
        remove_problem: None,
        id,
        name: name.into(),
        endpoint: endpoint.into(),
        registered: true,
        can_create: true,
        chat_tokens: 0,
        problem,
        halted: None,
        halted_chat: None,
        invite_balance: None,
        invite_delayed: false,
        self_group: false,
    };
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.snapshot.gateways = vec![
        gateway(
            1,
            "hidden",
            "abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuvwx.onion:443",
            Some(Problem::WaitingForTor),
        ),
        gateway(2, "plain", "203.0.113.5:7443", None),
    ];
    state.dispatch(im_app::action::Action::Status);
    let text = screen(120, 24, &state, &mut ui).join("\n");
    let hidden = text.lines().find(|l| l.contains("hidden")).unwrap();
    assert!(hidden.contains("via Tor"), "{hidden}");
    assert!(hidden.contains("waiting for Tor"), "{hidden}");
    let plain = text.lines().find(|l| l.contains("plain")).unwrap();
    assert!(!plain.contains("Tor"), "{plain}");
}

#[test]
fn history_progress_is_visible_without_opening_settings() {
    use im_core::client::{HistoryPhase, HistoryView};
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.snapshot.history = Some(HistoryView {
        from: "Laptop".into(),
        failed: false,
        gateway: 0,
        waiting_chats: Vec::new(),
        phase: HistoryPhase::WaitingSource,
    });
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("Waiting for history from Laptop"), "{text}");
    state.snapshot.history.as_mut().unwrap().phase =
        HistoryPhase::Complete;
    let text = screen(40, 16, &state, &mut ui).join("\n");
    assert!(text.contains("History received"), "{text}");
}

#[test]
fn long_sync_status_details_remain_reachable_by_scrolling() {
    use im_app::state::Panel;
    use im_core::client::{HistoryPhase, HistoryView};
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.snapshot.history = Some(HistoryView {
        from: "A source device with a long name".into(),
        failed: false,
        gateway: 0,
        waiting_chats: Vec::new(),
        phase: HistoryPhase::Receiving { parts: 123 },
    });
    state.dispatch(im_app::action::Action::Status);
    assert!(matches!(state.view().panel, Panel::Status));
    let first = screen(40, 12, &state, &mut ui).join("\n");
    assert!(first.contains("PgUp/PgDn"), "{first}");
    ui.panel_scroll = 1000;
    let last = screen(40, 12, &state, &mut ui).join("\n");
    assert!(last.contains("Waiting for history server"), "{last}");
    assert_ne!(first, last);
}

/// The first start at the server prompt, with the password typed.
fn at_the_server() -> im_tui::setup::Wizard {
    let mut form = im_tui::setup::Wizard::new(true);
    for _ in 0..2 {
        form.paste("a long password");
        assert!(matches!(form.submit(), Ok(None)));
    }
    form
}

#[test]
fn the_words_show_one_time_and_need_a_check() {
    use im_app::action::Action;
    use im_tui::setup::Wizard;
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.dispatch(Action::StartRecoveryKey);
    let key = state.key_form.as_ref().unwrap();
    let (words, asked) = (key.words(), key.asked());
    ui.form = Some(Wizard::recovery(key));
    let text = screen(80, 24, &state, &mut ui).join("\n");
    for (at, word) in words.split(' ').enumerate() {
        assert!(text.contains(&format!("{:>2} {word}", at + 1)), "{text}");
    }
    assert!(text.contains("I wrote them down"), "{text}");
    let form = ui.form.as_mut().unwrap();
    assert!(matches!(form.submit(), Ok(None)));
    let text = screen(80, 24, &state, &mut ui).join("\n");
    let [a, b, c] = asked;
    let label = format!("Type the words {a}, {b}, and {c}:");
    assert!(text.contains(&label), "{text}");
    let first = words.split(' ').next().unwrap();
    assert!(!text.contains(&format!(" 1 {first}")), "{text}");
    let form = ui.form.as_mut().unwrap();
    form.paste("one two three");
    let Ok(Some(Action::RecoveryWords(typed))) = form.submit() else {
        panic!("expected the words")
    };
    assert_eq!(typed.as_str(), "one two three");
}

#[test]
fn restore_asks_for_the_file_and_the_words() {
    use im_app::action::Action;
    use im_tui::setup::Wizard;
    // the profile is made first, with no server
    let mut form = at_the_server();
    form.paste("restore");
    let made = form.submit();
    assert!(matches!(made, Ok(Some(Action::Unlock { setup: None, .. }))));
    assert!(form.wants_restore());
    let mut form = Wizard::restore();
    form.paste("/no/such/file");
    assert!(form.submit().is_err());
    let file = tempfile::NamedTempFile::new().unwrap();
    form.input.clear();
    form.paste(&format!("'{}'", file.path().display()));
    assert!(matches!(form.submit(), Ok(None)));
    form.paste("abandon ability");
    let Ok(Some(Action::Restore { file: path, words })) = form.submit()
    else {
        panic!("expected a restore")
    };
    assert_eq!(path, file.path());
    assert_eq!(words.as_str(), "abandon ability");
}

#[test]
fn a_restored_chat_has_a_mark_and_no_composer() {
    let mut old = chat("a", "Old friend");
    old.restored = true;
    old.messages =
        vec![message("long ago", false, Delivery::PeerReceived)];
    let (state, mut ui) = open(vec![old]);
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("from a backup, only to read"), "{text}");
    assert!(text.contains("long ago"), "{text}");
    // the cursor stands before the hint, not on its first letter
    assert!(text.contains("›  Only to read · / for commands"), "{text}");
    assert!(!text.contains("unverified"), "{text}");
}

#[test]
fn restored_chats_show_no_server_and_no_connection() {
    let mut old = chat("a", "Old friend");
    old.restored = true;
    let (mut state, mut ui) = open(vec![old]);
    state.phase = im_app::state::Phase::Reading;
    state.online = None;
    state.snapshot.own_label.clear();
    state.notice = None;
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("● no server · "), "{text}");
    assert!(!text.contains("connecting"), "{text}");
    assert!(!text.contains("·  ·"), "{text}");
}

fn restored_snapshot() -> im_core::client::Snapshot {
    let old = im_core::client::ChatView {
        restored: true,
        returning: Some(im_core::client::ReturnState::Waiting),
        messages: vec![message("long ago", false, Delivery::PeerReceived)],
        ..chat("a", "Old friend")
    };
    im_core::client::Snapshot {
        returning: 1,
        guide: Some(true),
        ..common::snapshot(vec![old])
    }
}

fn at_start(snapshot: im_core::client::Snapshot) -> AppState {
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(im_app::worker::Event::Ready(snapshot));
    state
}

/// The text of the innermost frame of each row, with one space between
/// the words.
fn words_of(lines: &[String]) -> String {
    let inner = |line: &String| {
        let parts = line.split('│').filter(|part| !part.is_empty());
        parts.max_by_key(|part| part.chars().count()).map(str::to_owned)
    };
    let text: Vec<String> = lines.iter().filter_map(inner).collect();
    let text = text.join(" ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_guide_fits_and_scrolls() {
    use im_app::recovery::RETURN_GUIDE;
    let state = at_start(restored_snapshot());
    let mut ui = im_tui::view::UiState::new(true);
    let (mut seen, mut last) = (String::new(), String::new());
    for _ in 0..40 {
        let lines = screen(80, 24, &state, &mut ui);
        let text = words_of(&lines);
        assert!(text.contains(RETURN_GUIDE.title), "{text}");
        assert!(text.contains("Esc close"), "{text}");
        if text == last {
            break;
        }
        seen.push_str(&text);
        last = text;
        ui.panel_scroll += 1;
    }
    for line in RETURN_GUIDE.lines {
        // a row at the edge shows one part of a long line at a time
        for part in line.split(". ") {
            assert!(seen.contains(part), "{part}");
        }
    }
    // a small window scrolls to the end too
    ui.panel_scroll = 1000;
    let text = words_of(&screen(40, 12, &state, &mut ui));
    assert!(text.contains("bring you back a second time."), "{text}");
}

#[test]
fn a_return_shows_its_state_and_its_chat() {
    use im_app::action::Action;
    let mut state = at_start(restored_snapshot());
    state.dispatch(Action::ClosePanel);
    let mut ui = im_tui::view::UiState::new(true);
    let text = screen(80, 16, &state, &mut ui).join("\n");
    assert!(text.contains("Coming back to 1 chat · /restore"), "{text}");
    assert!(
        text.contains("Waiting for a member to come online"),
        "{text}"
    );
    assert!(text.contains("long ago"), "{text}");
    // a member's side, in a normal chat
    let mut live = chat("a", "Team");
    live.return_waits = vec![im_core::client::ReturnWait {
        name: "Alice".into(),
        late: vec!["Carol".into()],
        never: false,
    }];
    let (state, mut ui) = open(vec![live]);
    let text = screen(80, 16, &state, &mut ui).join("\n");
    let line = "Alice can come back after Carol updates tnom";
    assert!(text.contains(line), "{text}");
    assert!(!text.contains("Coming back"), "{text}");
}

#[test]
fn a_replaced_profile_shows_no_composer() {
    let mut old = chat("a", "bob");
    old.problem = Some(im_core::client::Problem::Replaced);
    let mut snapshot = common::snapshot(vec![old, chat("n", "new")]);
    snapshot.replaced = true;
    let mut state = at_start(snapshot);
    let mut ui = im_tui::view::UiState::new(true);
    let text = words_of(&screen(80, 16, &state, &mut ui));
    let line = "› This profile was restored on another device";
    assert!(text.contains(line), "{text}");
    assert!(text.contains("/ for commands"), "{text}");
    // a chat that is newer than the backup
    state.dispatch(im_app::action::Action::SelectChat("n".into()));
    state.notice = None;
    let text = words_of(&screen(80, 16, &state, &mut ui));
    assert!(!text.contains("restored on another"), "{text}");
}

#[test]
fn the_line_of_the_chat_stays_under_long_notes() {
    let mut group = chat("a", "Team");
    group.return_waits = vec![im_core::client::ReturnWait {
        name: "Alice".into(),
        late: vec!["Carol".into()],
        never: false,
    }];
    let (mut state, mut ui) = open(vec![group]);
    state.backup.words_needed = true;
    let text = words_of(&screen(40, 24, &state, &mut ui));
    assert!(text.contains("Alice can come back"), "{text}");
    assert!(text.contains("Type your 24 recovery words"), "{text}");
}

#[test]
fn the_way_to_remove_is_never_cut() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    let hint = "/remove again removes the member anyway";
    for width in [40, 50, 60, 80] {
        state.notice = Some(im_app::state::Notice {
            text: im_app::recovery::unproved_text(&"Dave ".repeat(9)),
            error: true,
            hint: Some(hint),
            in_sheet: false,
        });
        let text = words_of(&screen(width, 12, &state, &mut ui));
        assert!(text.contains(hint), "{width}: {text}");
        assert!(text.contains("This group is not"), "{width}: {text}");
    }
}

#[test]
fn the_request_for_the_words_stays() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.backup.words_needed = true;
    for _ in 0..2 {
        let text = words_of(&screen(80, 24, &state, &mut ui));
        assert!(text.contains(im_app::recovery::WORDS_NEEDED), "{text}");
        assert!(text.contains("/backup words"), "{text}");
        // a key press takes a notice away
        state.notice = None;
    }
    state.backup.words_needed = false;
    let text = words_of(&screen(80, 24, &state, &mut ui));
    assert!(!text.contains("recovery words"), "{text}");
}

#[test]
fn a_long_notice_shows_in_full() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    let long = im_app::recovery::unproved_text("Dave");
    state.notice = Some(im_app::state::Notice {
        text: long.clone(),
        error: true,
        hint: Some("/remove again removes the member anyway"),
        in_sheet: false,
    });
    let text = words_of(&screen(80, 24, &state, &mut ui));
    assert!(text.contains(&long), "{text}");
    assert!(text.contains("removes the member anyway"), "{text}");
}

#[test]
fn the_backup_page_shows_the_limits_and_the_guide() {
    use im_app::action::Action;
    use im_app::recovery;
    let mut state = at_start(restored_snapshot());
    let mut ui = im_tui::view::UiState::new(true);
    state.dispatch(Action::ClosePanel);
    state.dispatch(Action::ShowBackup);
    let text = words_of(&screen(80, 24, &state, &mut ui));
    assert!(text.contains("Folder: none"), "{text}");
    assert!(text.contains(recovery::LIMITS), "{text}");
    assert!(text.contains("/restore"), "{text}");
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.dispatch(Action::ShowBackup);
    let text = words_of(&screen(80, 24, &state, &mut ui));
    assert!(!text.contains("/restore"), "{text}");
}

#[test]
fn the_restore_and_the_words_forms_fit() {
    use im_tui::setup::Wizard;
    let mut state = AppState::new(false, "/p".into(), false);
    state.apply(im_app::worker::Event::NeedsSetup);
    state.notice = None;
    let mut ui = UiState::new(true);
    let loss = im_app::recovery::Loss { chats: 3, copy: true };
    let forms = [
        (Wizard::restore_from("/b".into()), "minutes to days."),
        (Wizard::old_words(), "bring your chats back"),
        (Wizard::key_loss(loss), "only in the old backup"),
    ];
    for (form, end) in forms {
        let hint = form.hint().trim().to_owned();
        ui.form = Some(form);
        let text = words_of(&screen(80, 24, &state, &mut ui));
        assert!(text.contains(end) && text.contains(&hint), "{text}");
    }
}
