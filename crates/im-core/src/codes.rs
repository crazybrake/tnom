//! The magic check that all readers of codes share. A magic is a stem
//! of five letters and a number of three digits, for example
//! `IMINV005`. A reader that meets an unknown magic tells a person
//! whether the code is older or newer than the app.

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
}
