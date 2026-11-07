//! The rows of the verification sheet.
use im_core::identity::{symbols_of_code, SYMBOLS};

const ROW: usize = 6;
const HEX_GROUPS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerifyForm {
    #[default]
    Emoji,
    Words,
    Hex,
}

/// Rows of up to six symbols, as `im-tui` shows them, or rows of four
/// groups of the hexadecimal code.
pub fn verify_rows(code: &str, form: VerifyForm) -> Vec<String> {
    let words = match form {
        VerifyForm::Emoji => false,
        VerifyForm::Words => true,
        VerifyForm::Hex => return hex_rows(code),
    };
    let Some(symbols) = symbols_of_code(code) else {
        return Vec::new();
    };
    symbols
        .chunks(ROW)
        .map(|chunk| {
            let names: Vec<&str> = chunk
                .iter()
                .map(|index| {
                    let (emoji, word) = SYMBOLS[*index];
                    if words {
                        word
                    } else {
                        emoji
                    }
                })
                .collect();
            names.join(" ")
        })
        .collect()
}

// Breaks only between groups, so that a person can compare whole groups.
fn hex_rows(code: &str) -> Vec<String> {
    let groups: Vec<&str> = code.split_whitespace().collect();
    groups.chunks(HEX_GROUPS).map(|row| row.join(" ")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "0123 4567 89ab cdef 0123 4567 89ab cdef \
                        0123 4567 89ab cdef 0123 4567 89ab cdef";

    #[test]
    fn emoji_rows_have_six_symbols_each() {
        let rows = verify_rows(CODE, VerifyForm::Emoji);
        let counts: Vec<usize> =
            rows.iter().map(|r| r.split(' ').count()).collect();
        assert_eq!(counts, [6, 6, 6, 4]);
    }

    #[test]
    fn words_and_emoji_come_from_one_code() {
        let emoji = verify_rows(CODE, VerifyForm::Emoji).join(" ");
        let words = verify_rows(CODE, VerifyForm::Words).join(" ");
        let pairs: Vec<(&str, &str)> =
            emoji.split(' ').zip(words.split(' ')).collect();
        assert_eq!(pairs.len(), 22);
        for pair in pairs {
            assert!(SYMBOLS.contains(&pair), "{pair:?}");
        }
        // 0x012345... : the first six bits are 0, the next are 0x12>>2.
        assert_eq!(pairs_first(&words), SYMBOLS[0].1);
    }

    fn pairs_first(words: &str) -> &str {
        words.split(' ').next().unwrap_or_default()
    }

    #[test]
    fn hex_rows_keep_whole_groups() {
        let rows = verify_rows(CODE, VerifyForm::Hex);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], "0123 4567 89ab cdef");
    }

    #[test]
    fn a_bad_code_gives_no_symbol_rows() {
        assert!(verify_rows("xyz", VerifyForm::Emoji).is_empty());
    }
}
