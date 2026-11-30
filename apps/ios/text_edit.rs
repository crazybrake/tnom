//! Minimal native edits, with GPUI ranges measured in UTF-16 units.
use std::ops::Range;

pub fn replacement<'a>(
    before: &str,
    after: &'a str,
) -> (Range<usize>, &'a str) {
    let prefix = before
        .chars()
        .zip(after.chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    let suffix = before[prefix..]
        .chars()
        .rev()
        .zip(after[prefix..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    let start = before[..prefix].encode_utf16().count();
    let end = before[..before.len() - suffix].encode_utf16().count();
    (start..end, &after[prefix..after.len() - suffix])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_replacements_replace_the_original_once() {
        for (before, after, range, text) in [
            ("--", "—", 0..2, "—"),
            ("hello --", "hello —", 6..8, "—"),
            ("😀 --", "😀 —", 3..5, "—"),
            ("привет --!", "привет —!", 7..9, "—"),
            ("omw ", "On my way! ", 0..3, "On my way!"),
            ("abc", "ab", 2..3, ""),
            ("abc", "abcd", 3..3, "d"),
            ("ab😀cd", "ab🌍cd", 2..4, "🌍"),
            ("abc", "abc", 3..3, ""),
        ] {
            assert_eq!(replacement(before, after), (range, text));
        }
    }
}
