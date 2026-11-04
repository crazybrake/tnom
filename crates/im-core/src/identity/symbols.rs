//! Verification symbols: the first 128 bits of the verification code as
//! 22 symbols of 6 bits. A symbol shows as an emoji, a word, or both.

use super::verification_hash;
use anyhow::Result;

/// Index order is part of the protocol: never reorder this table.
pub const SYMBOLS: [(&str, &str); 64] = [
    ("🐶", "dog"),
    ("🐱", "cat"),
    ("🐭", "mouse"),
    ("🐹", "hamster"),
    ("🐰", "rabbit"),
    ("🦊", "fox"),
    ("🐻", "bear"),
    ("🐼", "panda"),
    ("🐨", "koala"),
    ("🐯", "tiger"),
    ("🦁", "lion"),
    ("🐮", "cow"),
    ("🐷", "pig"),
    ("🐸", "frog"),
    ("🐵", "monkey"),
    ("🐔", "chicken"),
    ("🐧", "penguin"),
    ("🐦", "bird"),
    ("🦆", "duck"),
    ("🦉", "owl"),
    ("🐺", "wolf"),
    ("🐴", "horse"),
    ("🦄", "unicorn"),
    ("🐝", "bee"),
    ("🐌", "snail"),
    ("🐞", "ladybug"),
    ("🐢", "turtle"),
    ("🐍", "snake"),
    ("🐙", "octopus"),
    ("🦀", "crab"),
    ("🐬", "dolphin"),
    ("🐳", "whale"),
    ("🦈", "shark"),
    ("🐘", "elephant"),
    ("🦒", "giraffe"),
    ("🐪", "camel"),
    ("🌵", "cactus"),
    ("🌷", "tulip"),
    ("🍄", "mushroom"),
    ("🍎", "apple"),
    ("🍌", "banana"),
    ("🍇", "grapes"),
    ("🍓", "berry"),
    ("🍒", "cherry"),
    ("🍋", "lemon"),
    ("🍉", "melon"),
    ("🥕", "carrot"),
    ("🌽", "corn"),
    ("🍕", "pizza"),
    ("🍩", "donut"),
    ("🎂", "cake"),
    ("☕", "coffee"),
    ("🚗", "car"),
    ("🚲", "bike"),
    ("🚀", "rocket"),
    ("⛵", "boat"),
    ("🏠", "house"),
    ("🔑", "key"),
    ("🔔", "bell"),
    ("🎈", "balloon"),
    ("🎸", "guitar"),
    ("🎲", "dice"),
    ("⚽", "ball"),
    ("🌙", "moon"),
];

/// 22 indexes into [`SYMBOLS`]. The first 16 bytes of the verification
/// hash give 6-bit groups, most significant bit first; the last group
/// has the 2 remaining bits and 4 zero bits.
pub fn verification_symbols(
    local: &[u8; 32],
    peer: &[u8; 32],
) -> Result<[usize; 22]> {
    let hash = verification_hash(local, peer)?;
    let mut head = [0u8; 16];
    head.copy_from_slice(&hash[..16]);
    Ok(indexes(head))
}

/// The symbols of a shown hexadecimal code, so that a screen can show
/// the same value in another form.
pub fn symbols_of_code(code: &str) -> Option<[usize; 22]> {
    let digits: String =
        code.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = hex::decode(digits.get(..32)?).ok()?;
    Some(indexes(bytes.try_into().ok()?))
}

fn indexes(head: [u8; 16]) -> [usize; 22] {
    let value = u128::from_be_bytes(head);
    let mut found = [0usize; 22];
    for (index, slot) in found.iter_mut().enumerate() {
        let group = if index < 21 {
            value >> (122 - 6 * index)
        } else {
            value << 4
        };
        *slot = (group & 63) as usize;
    }
    found
}
