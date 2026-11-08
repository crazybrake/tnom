use im_core::client::MessageView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub message: usize,
    pub start: usize,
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

/// Finds each case-insensitive hit. The result holds only offsets.
pub fn find(messages: &[MessageView], query: &str) -> Vec<Hit> {
    let query: Vec<char> =
        query.chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (message, view) in messages.iter().enumerate() {
        // A system line is not a message.
        if view.event.is_some() {
            continue;
        }
        let mut start = 0;
        while start < view.text.len() {
            if let Some(length) = match_length(&view.text[start..], &query)
            {
                hits.push(Hit { message, start });
                start += length;
            } else {
                start += view.text[start..]
                    .chars()
                    .next()
                    .map_or(1, char::len_utf8);
            }
        }
    }
    hits
}
