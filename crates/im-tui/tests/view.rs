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
