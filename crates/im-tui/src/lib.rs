pub mod app;
pub mod clipboard;
pub mod composer;
pub mod history;
pub mod keys;
pub mod setup;
pub mod terminal;
pub mod view;
pub use im_app::text::clean_text;
use unicode_width::UnicodeWidthChar;

pub fn wrap_text(input: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut columns = 0;
    for character in input.chars() {
        let mut character = character;
        let mut size = character.width().unwrap_or(0);
        if size > width {
            character = '�';
            size = 1;
        }
        if columns + size > width {
            lines.push(std::mem::take(&mut line));
            columns = 0;
        }
        line.push(character);
        columns += size;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn cell_width(input: &str) -> usize {
    input.chars().filter_map(UnicodeWidthChar::width).sum()
}

pub fn verification_visible(
    code: &str,
    width: usize,
    rows: usize,
) -> bool {
    width >= 12
        && rows >= 13
        && wrap_text(code, width).len() <= rows.saturating_sub(12)
}
