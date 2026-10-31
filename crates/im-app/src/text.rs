use im_core::client::unsafe_display_char;

/// Replaces characters that could change how a terminal shows nearby text.
pub fn clean_text(input: &str) -> String {
    input
        .chars()
        .map(|c| if unsafe_display_char(c) { ' ' } else { c })
        .collect()
}
