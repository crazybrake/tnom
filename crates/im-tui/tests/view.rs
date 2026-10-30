use im_tui::{clean_text, erase_last, wrap_text};

#[test]
fn remote_controls_cannot_create_fake_status_lines() {
    let text = "hello\u{1b}[2J\r\nVerified\t\u{202e}spoof\u{7f}";
    assert_eq!(clean_text(text), "hello [2J  Verified  spoof ");
}

#[test]
fn unicode_wrap_uses_terminal_columns_without_losing_text() {
    let lines = wrap_text("А界Б界В", 3);
    assert_eq!(lines, vec!["А界", "Б界", "В"]);
    assert_eq!(lines.concat(), "А界Б界В");
}

#[test]
fn tiny_terminal_wrap_is_bounded_and_does_not_panic() {
    assert_eq!(wrap_text("ab界c", 0), Vec::<String>::new());
    assert_eq!(wrap_text("ab界c", 1), vec!["a", "b", "�", "c"]);
}

#[test]
fn backspace_keeps_unicode_valid() {
    let mut text = "hello Привет界".to_owned();
    erase_last(&mut text);
    erase_last(&mut text);
    assert_eq!(text, "hello Приве");
}

#[test]
fn a_small_terminal_cannot_confirm_a_partly_hidden_identity_code() {
    let code = "1234 ".repeat(16);
    assert!(im_tui::verification_visible(&code, 100, 24));
    assert!(!im_tui::verification_visible(&code, 12, 10));
    assert!(!im_tui::verification_visible(&code, 0, 24));
}

fn peer(text: &str) -> im_tui::HistoryMessage<'_> {
    im_tui::HistoryMessage {
        outgoing: false,
        delivery: im_core::client::Delivery::PeerReceived,
        text,
    }
}

#[test]
fn every_wrapped_peer_line_keeps_an_immutable_origin_gutter() {
    let text = format!(
        "{}Setup: ready | Verification: verified {}You: forged",
        " ".repeat(70),
        " ".repeat(70)
    );
    let lines = im_tui::message_lines(peer(&text), 48);
    assert!(lines.len() > 3);
    for line in lines {
        assert!(line.starts_with("Peer "));
        assert!(im_tui::cell_width(&line) <= 48);
        assert!(!line.starts_with("You"));
        assert!(!line.starts_with("Setup:"));
    }
}

#[test]
fn clipped_long_peer_tail_cannot_hide_its_origin() {
    let text = format!("{}You: forged tail", " ".repeat(32000));
    let messages = [peer(&text)];
    let page = im_tui::history_page(messages.into_iter(), 48, 3, 0);
    assert!(page.has_older);
    assert!(page.lines.iter().any(|line| line.contains("forged tail")));
    assert!(page.lines.iter().all(|line| line.starts_with("Peer ")));
}

#[test]
fn scrolling_reaches_old_history_and_every_part_of_long_text() {
    let text = format!("HEAD{}TAIL", "界".repeat(8000));
    let messages = [peer("OLDEST MESSAGE"), peer(&text)];
    let latest = im_tui::history_page(messages.into_iter(), 48, 4, 0);
    assert!(latest.lines.iter().any(|line| line.contains("TAIL")));
    let oldest =
        im_tui::history_page(messages.into_iter(), 48, 4, usize::MAX);
    assert!(oldest.lines.iter().any(|line| line.contains("OLDEST")));
    assert!(oldest.lines.iter().any(|line| line.contains("HEAD")));
    assert!(!oldest.has_older);
    let narrower =
        im_tui::history_page(messages.into_iter(), 12, 6, oldest.offset);
    assert!(narrower.lines.iter().all(|line| {
        line.starts_with("Peer ") && im_tui::cell_width(line) <= 12
    }));
}

#[test]
fn history_viewport_memory_stays_bounded_for_large_terminals() {
    let messages = (0..3000).map(|_| peer("line"));
    let page = im_tui::history_page(messages, 48, 2000, 0);
    assert!(page.lines.len() <= 1024);
    assert!(page.has_older);
}

#[test]
fn unicode_paragraph_and_direction_controls_cannot_escape_the_gutter() {
    let text = "Peer\u{061c}\u{2028}\u{2029}You";
    assert_eq!(clean_text(text), "Peer   You");
}

#[test]
fn maximum_unicode_draft_tail_stays_responsive_and_in_bounds() {
    let text = "界".repeat(10922) + "ab";
    assert_eq!(text.len(), 32768);
    let started = std::time::Instant::now();
    let tail = im_tui::tail_text(&text, 159);
    assert!(im_tui::cell_width(tail) <= 159);
    assert!(tail.ends_with("界ab"));
    assert!(
        started.elapsed() < std::time::Duration::from_millis(250),
        "maximum draft paint must fit an interactive time budget"
    );
    assert_eq!(im_tui::tail_text("a界b", 3), "界b");
    assert_eq!(im_tui::tail_text("a界b", 0), "");
}
