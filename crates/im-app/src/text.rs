use im_core::client::unsafe_display_char;

/// Replaces characters that could change how a terminal shows nearby text.
pub fn clean_text(input: &str) -> String {
    input
        .chars()
        .map(|c| if unsafe_display_char(c) { ' ' } else { c })
        .collect()
}

/// The grey hint after a sender or member name: the own name that the
/// member set, and a mark "!" when another member uses the same one.
pub fn member_hint(own_name: Option<&str>, clash: bool) -> Option<String> {
    own_name.map(|own| {
        let mark = if clash { "!" } else { "" };
        format!("({}{mark})", clean_text(own))
    })
}
