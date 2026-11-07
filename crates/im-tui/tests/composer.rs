use im_tui::composer::Composer;

fn with(text: &str) -> Composer {
    let mut composer = Composer::default();
    composer.set(text);
    composer
}

#[test]
fn typed_text_goes_in_at_the_cursor() {
    let mut composer = with("ac");
    composer.left();
    composer.insert_char('b');
    assert_eq!(composer.text(), "abc");
}

#[test]
fn paste_keeps_line_breaks_and_normalizes_crlf() {
    let mut composer = Composer::default();
    composer.insert_paste("a\r\nb\rc\nd");
    assert_eq!(composer.text(), "a\nb\nc\nd");
}

#[test]
fn paste_removes_escape_and_control_characters() {
    let mut composer = Composer::default();
    composer
        .insert_paste("a\u{1b}[31mb\u{7}c\u{1b}]0;title\u{7}d\u{202e}e");
    assert_eq!(composer.text(), "abcde");
    composer.clear();
    composer.insert_paste("a\tb");
    assert_eq!(composer.text(), "a    b");
}

#[test]
fn backspace_and_word_delete_keep_utf8_valid() {
    for text in ["привет мир", "你好 世界", "🙂🙂 🙂"] {
        let mut composer = with(text);
        composer.backspace();
        assert!(composer.text().len() < text.len());
        composer.delete_word();
        assert!(!composer.text().contains(char::REPLACEMENT_CHARACTER));
        composer.delete_word();
        assert_eq!(composer.text(), "");
        composer.backspace();
        assert_eq!(composer.text(), "");
    }
}

#[test]
fn delete_to_start_removes_only_the_current_line() {
    let mut composer = with("one\ntwo");
    composer.delete_to_start();
    assert_eq!(composer.text(), "one\n");
}

#[test]
fn delete_to_end_removes_only_the_rest_of_the_line() {
    let mut composer = with("one\ntwo");
    composer.home();
    composer.delete_to_end();
    assert_eq!(composer.text(), "one\n");
    let mut composer = with("one");
    composer.home();
    composer.right();
    composer.delete_to_end();
    assert_eq!(composer.text(), "o");
}

#[test]
fn home_and_end_stay_on_the_current_line() {
    let mut composer = with("one\ntwo");
    composer.home();
    composer.insert_char('x');
    assert_eq!(composer.text(), "one\nxtwo");
    composer.end();
    composer.insert_char('y');
    assert_eq!(composer.text(), "one\nxtwoy");
}

#[test]
fn up_and_down_keep_the_column_on_wrapped_lines() {
    let mut composer = with("abcdefghij");
    assert_eq!(composer.cursor(4), (2, 2));
    composer.up(4);
    assert_eq!(composer.cursor(4), (2, 1));
    composer.up(4);
    assert_eq!(composer.cursor(4), (2, 0));
    composer.up(4);
    assert_eq!(composer.cursor(4), (2, 0));
    composer.down(4);
    assert_eq!(composer.cursor(4), (2, 1));
}

#[test]
fn up_and_down_keep_the_column_past_a_short_line() {
    let mut composer = with("abcd\na\nabcd");
    composer.up(10);
    assert_eq!(composer.cursor(10), (1, 1));
    composer.up(10);
    assert_eq!(composer.cursor(10), (4, 0));
}

#[test]
fn cursor_is_inside_the_field_for_each_position() {
    let text = "ab你好🙂\nпривет";
    for width in 2..12u16 {
        let mut composer = with(text);
        let rows = composer.lines(width).len() as u16;
        for _ in 0..text.chars().count() + 1 {
            let (column, row) = composer.cursor(width);
            assert!(column < width, "{column} {width}");
            assert!(row < rows, "{row} {rows}");
            composer.left();
        }
    }
}

#[test]
fn a_full_last_row_moves_the_cursor_to_a_new_row() {
    let composer = with("abcd");
    assert_eq!(composer.cursor(4), (0, 1));
    assert_eq!(composer.lines(4).len(), 2);
}

#[test]
fn wide_characters_wrap_before_the_edge() {
    let composer = with("你好世");
    assert_eq!(composer.lines(4), ["你好", "世"]);
}

#[test]
fn height_grows_to_the_limit() {
    let composer = with("a\nb\nc\nd\ne");
    assert_eq!(with("").height(10, 3), 1);
    assert_eq!(with("a\nb").height(10, 3), 2);
    assert_eq!(composer.height(10, 3), 3);
}

#[test]
fn is_command_text_needs_one_line_and_a_slash() {
    assert!(with("/join x").is_command_text());
    assert!(!with("/join\nx").is_command_text());
    assert!(!with("join").is_command_text());
}

#[test]
fn one_mebibyte_paste_stays_responsive() {
    let mut composer = Composer::default();
    let text = "слово ".repeat(100_000);
    let start = std::time::Instant::now();
    composer.insert_paste(&text);
    composer.insert_char('x');
    let lines = composer.lines(80);
    assert_eq!(composer.text().len(), text.len() + 1);
    assert!(lines.len() > 1000);
    if !cfg!(debug_assertions) {
        assert!(start.elapsed().as_millis() < 100);
    }
}

#[test]
fn over_limit_text_is_kept_for_editing() {
    let mut composer = with(&"x".repeat(40_000));
    composer.backspace();
    assert_eq!(composer.text().len(), 39_999);
    assert_eq!(composer.byte_note(), Some("39999/32768".to_owned()));
    assert!(composer.over_limit());
    assert_eq!(with("short").byte_note(), None);
    assert_eq!(
        with(&"x".repeat(30_001)).byte_note(),
        Some("30001/32768".to_owned())
    );
    assert!(!with(&"x".repeat(32_768)).over_limit());
}

#[test]
fn set_moves_the_cursor_to_the_end() {
    let mut composer = with("ab");
    composer.insert_char('c');
    assert_eq!(composer.text(), "abc");
}

#[test]
fn zero_width_only_text_cannot_stall_wrapping() {
    let mut composer = with("a\u{301}\u{301}\u{301}");
    assert_eq!(composer.lines(1).len(), 2);
    composer.left();
    composer.up(1);
    composer.down(1);
    assert!(composer.text().starts_with('a'));
}

#[test]
fn up_and_down_report_the_first_and_the_last_row() {
    let mut composer = with("one\ntwo");
    assert!(!composer.down(10));
    assert!(composer.up(10));
    assert!(!composer.up(10));
    assert!(composer.down(10));
}
