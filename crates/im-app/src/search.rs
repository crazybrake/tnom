use im_core::client::MessageView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub message: usize,
    pub start: usize,
    pub end: usize,
}

// Returns the byte length of the match at the start of text.
fn match_length(text: &str, query: &[char]) -> Option<usize> {
    let mut wanted = query.iter();
    let mut next = wanted.next();
    for (offset, character) in text.char_indices() {
        for lower in character.to_lowercase() {
            match next {
                Some(expected) if *expected == lower => {
                    next = wanted.next();
                }
                _ => return None,
            }
        }
        if next.is_none() {
            return Some(offset + character.len_utf8());
        }
    }
    None
}

fn matching_ranges<'a>(
    text: &'a str,
    query: &'a [char],
) -> impl Iterator<Item = std::ops::Range<usize>> + 'a {
    let mut start = 0;
    std::iter::from_fn(move || {
        while !query.is_empty() && start < text.len() {
            if let Some(length) = match_length(&text[start..], query) {
                let hit = start..start + length;
                start = hit.end;
                return Some(hit);
            }
            start += text[start..].chars().next()?.len_utf8();
        }
        None
    })
}

/// Case-insensitive match ranges for a single display string.
pub fn text_matches(
    text: &str,
    query: &str,
) -> Vec<std::ops::Range<usize>> {
    let query: Vec<_> =
        query.chars().flat_map(char::to_lowercase).collect();
    matching_ranges(text, &query).collect()
}

/// Finds each case-insensitive hit. The result holds only offsets.
pub fn find(messages: &[MessageView], query: &str) -> Vec<Hit> {
    let query: Vec<_> =
        query.chars().flat_map(char::to_lowercase).collect();
    messages
        .iter()
        .enumerate()
        .filter(|(_, view)| view.event.is_none())
        .flat_map(|(message, view)| {
            matching_ranges(&view.text, &query).map(move |range| Hit {
                message,
                start: range.start,
                end: range.end,
            })
        })
        .collect()
}
