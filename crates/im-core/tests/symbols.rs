use im_core::identity::{
    symbols_of_code, verification_code, verification_symbols, SYMBOLS,
};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use unicode_width::UnicodeWidthStr;

#[test]
fn symbols_are_64_distinct_wide_emoji_and_words() {
    assert_eq!(SYMBOLS.len(), 64);
    let emoji: HashSet<_> = SYMBOLS.iter().map(|(e, _)| *e).collect();
    let words: HashSet<_> = SYMBOLS.iter().map(|(_, w)| *w).collect();
    assert_eq!(emoji.len(), 64);
    assert_eq!(words.len(), 64);
    for (symbol, word) in SYMBOLS {
        assert_eq!(symbol.chars().count(), 1, "{word}");
        assert_eq!(symbol.width(), 2, "{word}");
        assert!((3..=8).contains(&word.len()), "{word}");
        assert!(word.bytes().all(|b| b.is_ascii_lowercase()), "{word}");
    }
}

#[test]
fn symbols_are_stable_for_a_known_pair() {
    let found = verification_symbols(&[1; 32], &[2; 32]).unwrap();
    assert_eq!(
        found,
        [
            16, 51, 35, 19, 60, 51, 55, 23, 47, 23, 48, 23, 28, 49, 2, 40,
            60, 44, 0, 34, 56, 0
        ]
    );
}

#[test]
fn symbols_are_the_same_on_both_sides() {
    let a = [7; 32];
    let b = [9; 32];
    assert_eq!(
        verification_symbols(&a, &b).unwrap(),
        verification_symbols(&b, &a).unwrap()
    );
    assert!(verification_symbols(&a, &a).is_err());
}

#[test]
fn the_first_index_is_the_top_six_bits() {
    let (a, b) = ([3; 32], [4; 32]);
    let mut hash = Sha256::new();
    hash.update(b"im-peer-verification-v1\0");
    hash.update(a);
    hash.update(b);
    let value = hash.finalize();
    let found = verification_symbols(&a, &b).unwrap();
    assert_eq!(found[0], usize::from(value[0] >> 2));
    assert_eq!(found[21], usize::from(value[15] & 3) << 4);
    assert!(found.iter().all(|index| *index < 64));
}

#[test]
fn a_shown_code_gives_the_same_symbols() {
    let (a, b) = ([5; 32], [6; 32]);
    let shown = verification_code(&a, &b).unwrap();
    assert_eq!(
        symbols_of_code(&shown),
        Some(verification_symbols(&a, &b).unwrap())
    );
    assert_eq!(symbols_of_code("abc"), None);
}

#[test]
fn request_symbols_are_stable() {
    use im_core::identity::request_symbols;
    let found = request_symbols(&[1; 32], &[2; 32]);
    assert_eq!(found, request_symbols(&[1; 32], &[2; 32]));
    assert_ne!(found, request_symbols(&[3; 32], &[2; 32]));
    assert_ne!(found, request_symbols(&[1; 32], &[3; 32]));
    assert_eq!(found, EXPECTED_REQUEST);
}

const EXPECTED_REQUEST: [usize; 12] =
    [9, 5, 63, 7, 2, 38, 37, 55, 21, 29, 26, 1];
