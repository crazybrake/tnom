//! The magic check that all readers of codes share. A magic is a stem
//! of five letters and a number of three digits, for example
//! `IMINV008`. Each code text is sealed in the envelope of
//! `im_wire::envelope`, with the magic first in the body. A reader
//! that meets an unknown magic tells a person whether the code is
//! older or newer than the app.

use im_wire::{envelope, voucher::VOUCHER_MAGIC};

/// The magics of the chat family that the readers take: a direct code,
/// a group code, and a direct code with a right to register on the
/// gateway. One table for `is_chat_code` and `ContactCode::read`.
pub const CHAT_MAGICS: [&[u8; 8]; 3] =
    [b"IMINV008", b"IMINV009", b"IMINV010"];
/// The magics of the device link family that the readers take.
pub const LINK_MAGICS: [&[u8; 8]; 1] = [b"IMLNK005"];

/// The family of a code text, by the stem of its magic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeFamily {
    /// A contact code, a group code, or a personal code.
    Chat,
    /// A device link code.
    Link,
    /// A voucher of a gateway.
    Voucher,
}

/// The family of a magic: a known stem and three digits.
pub fn family_of(magic: &[u8]) -> Option<CodeFamily> {
    let magic = magic.get(..8)?;
    if !magic[5..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let stem = &magic[..5];
    if stem == &CHAT_MAGICS[0][..5] {
        Some(CodeFamily::Chat)
    } else if stem == &LINK_MAGICS[0][..5] {
        Some(CodeFamily::Link)
    } else if stem == &VOUCHER_MAGIC[..5] {
        Some(CodeFamily::Voucher)
    } else {
        None
    }
}

/// The family of a code text: the magic inside the envelope (of any
/// number), else the magic of an old plain code. An old plain code
/// also gives its family, so that the message guard keeps it out of a
/// chat: an old personal code still holds a live right. The rest of
/// the code is not checked.
pub fn code_family(text: &str) -> Option<CodeFamily> {
    match envelope::open(text) {
        Some(body) => family_of(&body),
        None => plain_family(text),
    }
}

/// The magic of a code text: the first bytes inside the envelope,
/// else the magic of an old plain code. The rest is not checked.
pub fn code_magic(text: &str) -> Option<[u8; 8]> {
    match envelope::open(text) {
        Some(body) => body.get(..8)?.try_into().ok(),
        None => envelope::plain_magic(text),
    }
}

/// The family of an old plain code (the form before the envelope). A
/// reader never decodes such a text: it tells "older version".
pub fn plain_family(text: &str) -> Option<CodeFamily> {
    family_of(&envelope::plain_magic(text)?)
}

/// How a code with an unknown magic relates to this version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeAge {
    /// A known stem with a number below the highest known one.
    Older,
    /// A known stem with a number above the highest known one.
    Newer,
    /// Not a magic of any known stem.
    Unknown,
}

/// Checks the first bytes of a code against the magics that a reader
/// takes. `Ok` when the magic is in `known`; else the age of the code.
pub fn check_magic(
    bytes: &[u8],
    known: &[&[u8; 8]],
) -> Result<(), CodeAge> {
    let Some(magic) = bytes.get(..8) else {
        return Err(CodeAge::Unknown);
    };
    if known.iter().any(|name| name.as_slice() == magic) {
        return Ok(());
    }
    let number = |text: &[u8]| -> Option<u32> {
        let digits = text.get(5..8)?;
        digits.iter().all(u8::is_ascii_digit).then(|| {
            digits
                .iter()
                .fold(0, |sum, digit| sum * 10 + u32::from(digit - b'0'))
        })
    };
    let Some(given) = number(magic) else {
        return Err(CodeAge::Unknown);
    };
    let highest = known
        .iter()
        .filter(|name| name[..5] == magic[..5])
        .filter_map(|name| number(name.as_slice()))
        .max();
    match highest {
        None => Err(CodeAge::Unknown),
        Some(highest) if given > highest => Err(CodeAge::Newer),
        Some(_) => Err(CodeAge::Older),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_higher_magic_of_a_known_stem_is_newer() {
        let known = [b"IMINV005", b"IMINV006"];
        assert_eq!(check_magic(b"IMINV005", &known), Ok(()));
        assert_eq!(check_magic(b"IMINV009", &known), Err(CodeAge::Newer));
        assert_eq!(check_magic(b"IMINV003", &known), Err(CodeAge::Older));
        assert_eq!(
            check_magic(b"XXXXX001", &known),
            Err(CodeAge::Unknown)
        );
        assert_eq!(check_magic(b"IMINV", &known), Err(CodeAge::Unknown));
        assert_eq!(
            check_magic(b"IMINVabc", &known),
            Err(CodeAge::Unknown)
        );
    }

    #[test]
    fn a_code_family_is_read_inside_the_envelope_and_in_the_old_form() {
        use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
        let body = |magic: &[u8; 8]| {
            let mut bytes = magic.to_vec();
            bytes.extend_from_slice(&[0; 24]);
            bytes
        };
        let cases = [
            (b"IMINV008", Some(CodeFamily::Chat)),
            (b"IMINV099", Some(CodeFamily::Chat)),
            (b"IMLNK005", Some(CodeFamily::Link)),
            (b"IMVCH002", Some(CodeFamily::Voucher)),
            (b"IMKEY001", None),
            (b"IMINVabc", None),
        ];
        for (magic, family) in cases {
            let sealed = envelope::seal(&body(magic)).unwrap();
            assert_eq!(code_family(&sealed), family);
            let plain =
                format!("tnom:{}", URL_SAFE_NO_PAD.encode(body(magic)));
            assert_eq!(code_family(&plain), family);
            assert_eq!(plain_family(&plain), family);
            assert_eq!(plain_family(&sealed), None);
        }
        assert_eq!(code_family("hello"), None);
        assert_eq!(code_family("tnom:"), None);
    }
}
