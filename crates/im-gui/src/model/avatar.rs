//! The letters and the color of an avatar circle.
use im_core::client::unsafe_display_char;
use sha2::{Digest, Sha256};

/// The number of avatar colors in the theme.
pub const COLORS: usize = im_core::client::CHAT_CIRCLE_COUNT;

/// One or two capital letters: the first letters of the first two
/// words. A title with no safe letter gives "?".
pub fn initials(title: &str) -> String {
    let letters: String = title
        .split_whitespace()
        .filter_map(|word| {
            word.chars()
                .find(|c| !unsafe_display_char(*c) && c.is_alphanumeric())
        })
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".to_owned()
    } else {
        letters
    }
}

/// A color from a stable key, such as a chat ID or a member key, and
/// not from a name, so a new name does not give a new color.
pub fn color_index(key: &[u8]) -> usize {
    usize::from(Sha256::digest(key)[0]) % COLORS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_take_two_words() {
        assert_eq!(initials("Team Alpha"), "TA");
        assert_eq!(initials("bob"), "B");
        assert_eq!(initials("  "), "?");
        assert_eq!(initials("one two three"), "OT");
    }

    #[test]
    fn initials_skip_unsafe_characters() {
        assert_eq!(initials("\u{202e}eve"), "E");
    }

    #[test]
    fn the_color_comes_from_the_key() {
        let first = color_index(b"key one");
        assert_eq!(first, color_index(b"key one"));
        assert!(first < COLORS);
        let all: std::collections::BTreeSet<usize> =
            (0..64u8).map(|n| color_index(&[n])).collect();
        assert!(all.len() > 1);
    }
}
