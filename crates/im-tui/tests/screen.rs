mod common;

use common::*;
use im_core::client::{Delivery, Problem, Setup, Verification};
use im_tui::composer::Composer;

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
fn a_notice_is_on_the_bottom_line() {
    let (mut state, mut ui) = open(vec![chat("a", "bob")]);
    state.notice = Some(im_app::state::Notice {
        text: "No matches".into(),
        error: true,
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
fn no_chats_names_invite_and_join() {
    let (state, mut ui) = open(Vec::new());
    let text = screen(80, 14, &state, &mut ui).join("\n");
    assert!(text.contains("/invite"), "{text}");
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
