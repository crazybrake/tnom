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

pub trait Document {
    fn text(&mut self) -> Option<String>;
    fn selection(&mut self) -> Option<Range<usize>>;
    fn marked(&mut self) -> Option<Range<usize>>;
    fn replace(&mut self, range: Range<usize>, text: &str);
    fn mark(
        &mut self,
        range: Range<usize>,
        text: &str,
        selection: Range<usize>,
    );
    fn unmark(&mut self);
}

pub fn commit(
    document: &mut impl Document,
    after: &str,
    selection: Range<usize>,
    marked: Option<Range<usize>>,
) {
    let Some(before) = document.text() else { return };
    let (range, text) = replacement(&before, after);
    let units: Vec<u16> = after.encode_utf16().collect();
    if selection.end > units.len() || selection.start > selection.end {
        return;
    }
    if let Some(marked) = marked {
        let Some(native) = units.get(marked.clone()) else { return };
        let Ok(native) = String::from_utf16(native) else { return };
        let old: Vec<u16> = before.encode_utf16().collect();
        let old_end = old
            .len()
            .checked_add(marked.end)
            .and_then(|end| end.checked_sub(units.len()));
        let original = old_end.filter(|end| {
            marked.start <= *end
                && *end <= old.len()
                && old.get(..marked.start) == units.get(..marked.start)
                && old.get(*end..) == units.get(marked.end..)
        });
        let original = if let Some(end) = original {
            marked.start..end
        } else {
            document.replace(range, text);
            marked.clone()
        };
        let selected = selection.start.saturating_sub(marked.start)
            ..selection.end.saturating_sub(marked.start);
        document.mark(original, &native, selected);
    } else {
        if before != after {
            document.replace(range, text);
        } else if let Some(marked) = document.marked() {
            let Some(text) = units.get(marked.clone()) else { return };
            let Ok(text) = String::from_utf16(text) else { return };
            document.replace(marked, &text);
        }
        document.unmark();
        if document.text().as_deref() != Some(after)
            || document.selection() == Some(selection.clone())
        {
            return;
        }
        if selection.is_empty() {
            document.replace(selection, "");
        } else {
            let Ok(selected) =
                String::from_utf16(&units[selection.clone()])
            else {
                return;
            };
            let length = selection.len();
            document.mark(selection, &selected, 0..length);
            document.unmark();
        }
    }
}

/// The caller keeps the NSString storage alive for this read.
pub unsafe fn native_utf8(pointer: *const u8, length: usize) -> String {
    if length == 0 {
        return String::new();
    }
    unsafe {
        String::from_utf8_lossy(std::slice::from_raw_parts(
            pointer, length,
        ))
        .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Buffer {
        value: String,
        selected: Range<usize>,
        marked: Option<Range<usize>>,
        commits: usize,
    }

    impl Document for Buffer {
        fn text(&mut self) -> Option<String> {
            Some(self.value.clone())
        }
        fn selection(&mut self) -> Option<Range<usize>> {
            Some(self.selected.clone())
        }
        fn marked(&mut self) -> Option<Range<usize>> {
            self.marked.clone()
        }
        fn replace(&mut self, range: Range<usize>, text: &str) {
            self.commits += 1;
            let mut units: Vec<u16> = self.value.encode_utf16().collect();
            let caret = range.start + text.encode_utf16().count();
            units.splice(range, text.encode_utf16());
            self.value = String::from_utf16(&units).unwrap();
            self.selected = caret..caret;
            self.marked = None;
        }
        fn mark(
            &mut self,
            range: Range<usize>,
            text: &str,
            selection: Range<usize>,
        ) {
            let start = range.start;
            self.replace(range, text);
            self.commits -= 1;
            self.marked = Some(start..self.selected.end);
            self.selected = start + selection.start..start + selection.end;
        }
        fn unmark(&mut self) {
            self.marked = None;
        }
    }

    #[test]
    fn native_selection_survives_repeated_or_unchanged_text() {
        for (before, selected, after, native) in [
            ("aaa", 0..0, "aaaa", 1..1),
            ("same", 0..4, "same", 4..4),
            ("abc", 0..3, "abc", 1..2),
            ("😀😀", 0..0, "😀😀😀", 2..2),
        ] {
            let mut buffer = Buffer {
                value: before.into(),
                selected,
                marked: None,
                commits: 0,
            };
            commit(&mut buffer, after, native.clone(), None);
            assert_eq!(buffer.value, after);
            assert_eq!(buffer.selected, native);
        }
    }

    #[test]
    fn the_first_marked_edit_replaces_the_full_native_span() {
        for (before, selected, after, marked) in [
            ("a", 0..1, "ab", 0..2),
            ("a", 0..1, "a", 0..1),
            ("😀a!", 2..3, "😀ab!", 2..4),
        ] {
            let mut buffer = Buffer {
                value: before.into(),
                selected,
                marked: None,
                commits: 0,
            };
            let native = marked.end..marked.end;
            commit(
                &mut buffer,
                after,
                native.clone(),
                Some(marked.clone()),
            );
            assert_eq!(buffer.value, after);
            assert_eq!(buffer.marked, Some(marked));
            assert_eq!(buffer.selected, native);
        }
    }

    #[test]
    fn finishing_composition_emits_the_committed_change_once() {
        let mut buffer = Buffer {
            value: "a".into(),
            selected: 0..1,
            marked: None,
            commits: 0,
        };
        commit(&mut buffer, "ab", 2..2, Some(0..2));
        assert_eq!(buffer.commits, 0);
        commit(&mut buffer, "ab", 2..2, None);
        assert_eq!(buffer.value, "ab");
        assert_eq!(buffer.commits, 1);
    }

    #[test]
    fn native_utf8_keeps_embedded_nul_and_its_suffix() {
        let bytes = b"one\0two\0";
        assert_eq!(unsafe { native_utf8(bytes.as_ptr(), 7) }, "one\0two");
    }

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
