//! Text fields with a limit: a text above it never gets into the field.
use gpui::{App, ClipboardItem, Context, Entity, Window};
use gpui_component::input::{Input, InputState};

/// The limit of a field with no smaller one, in UTF-8 bytes. A code, a
/// bridge line, and a password are far below it. It keeps a paste of
/// megabytes from stopping the window.
pub(crate) const MAX_FIELD: usize = 64 * 1024;

/// The state of a field that takes at most `max` UTF-8 bytes.
pub(crate) fn limited(
    max: usize,
    window: &mut Window,
    cx: &mut Context<InputState>,
) -> InputState {
    InputState::new(window, cx).validate(move |text, _| text.len() <= max)
}

/// The start of `text` that fits into `room` bytes, with no part of a
/// character.
fn fitting(text: &str, room: usize) -> &str {
    let mut end = room.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    // no emoji without its last part
    let joined = |c: char| {
        matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}')
            || ('\u{300}'..='\u{36f}').contains(&c)
    };
    while end > 0 && end < text.len() {
        let next = text[end..].chars().next().is_some_and(joined);
        let last = text[..end].chars().next_back();
        if !next && last != Some('\u{200d}') {
            break;
        }
        end -= last.map_or(0, char::len_utf8);
    }
    &text[..end]
}

/// A paste above the limit puts in the part that fits.
pub(crate) fn cut_paste(
    input: Input,
    state: &Entity<InputState>,
    max: usize,
) -> Input {
    let state = state.downgrade();
    input.on_paste(
        move |item: &ClipboardItem, window: &mut Window, cx: &mut App| {
            let Some(text) = item.text() else { return false };
            state
                .update(cx, |field, cx| {
                    let chosen = field.selected_range().len();
                    let used = field.value().len() - chosen;
                    if used + text.len() <= max {
                        return false;
                    }
                    let part =
                        fitting(text.trim(), max.saturating_sub(used));
                    if !part.is_empty() {
                        field.replace(part.to_owned(), window, cx);
                    }
                    true
                })
                .unwrap_or(false)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn a_cut_keeps_whole_characters() {
        assert_eq!(fitting("abcdef", 4), "abcd");
        assert_eq!(fitting("abc", 9), "abc");
        assert_eq!(fitting("яяя", 5), "яя");
        assert_eq!(fitting("я", 1), "");
        // a family is one emoji of three with joiners
        let family = "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}b";
        assert_eq!(fitting(family, family.len() - 1), &family[..19]);
        for room in 1..19 {
            assert_eq!(fitting(family, room), "a");
        }
    }
}
