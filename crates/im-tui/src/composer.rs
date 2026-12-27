use im_core::client::unsafe_display_char;
use im_wire::MAX_TEXT;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use zeroize::Zeroizing;

const NOTE_FROM: usize = 30_000;
const TAB: &str = "    ";

/// The editable message text. All pasted content enters through
/// `insert_paste`, so that a later paste type has one entry point.
pub struct Composer {
    text: Zeroizing<String>,
    cursor: usize,
    goal: Option<u16>,
}

impl Default for Composer {
    fn default() -> Self {
        Self {
            text: Zeroizing::new(String::with_capacity(MAX_TEXT)),
            cursor: 0,
            goal: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Row {
    start: usize,
    end: usize,
}

fn char_width(character: char) -> u16 {
    character.width().unwrap_or(0) as u16
}

// Removes terminal sequences and display controls from pasted text.
fn clean_paste(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => {
                chars.next_if_eq(&'\n');
                output.push('\n');
            }
            '\n' => output.push('\n'),
            '\t' => output.push_str(TAB),
            other if unsafe_display_char(other) => {}
            other => output.push(other),
        }
    }
    output
}

impl Composer {
    /// A line of a form with the cursor at the byte `cursor`.
    pub fn of(text: Zeroizing<String>, cursor: usize) -> Self {
        Self { text, cursor, goal: None }
    }

    /// The text and the count of bytes after the cursor.
    pub fn into_line(self) -> (Zeroizing<String>, usize) {
        let after = self.text.len() - self.cursor;
        (self.text, after)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        self.cursor = self.text.len();
        self.goal = None;
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    pub fn insert(&mut self, text: &str) {
        self.text.insert_str(self.cursor, text);
        self.cursor += text.len();
        self.goal = None;
    }

    pub fn insert_char(&mut self, character: char) {
        let mut buffer = [0; 4];
        self.insert(character.encode_utf8(&mut buffer));
    }

    pub fn insert_paste(&mut self, text: &str) {
        let clean = Zeroizing::new(clean_paste(text));
        self.insert(&clean);
    }

    pub fn newline(&mut self) {
        self.insert("\n");
    }

    fn previous(&self) -> Option<usize> {
        self.text[..self.cursor].char_indices().next_back().map(|p| p.0)
    }

    fn remove_to_cursor(&mut self, start: usize) {
        self.text.replace_range(start..self.cursor, "");
        self.cursor = start;
        self.goal = None;
    }

    pub fn backspace(&mut self) {
        if let Some(start) = self.previous() {
            self.remove_to_cursor(start);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.text.len() {
            self.right();
            self.backspace();
        }
    }

    pub fn delete_word(&mut self) {
        let before = &self.text[..self.cursor];
        let trimmed = before.trim_end();
        let start = trimmed
            .char_indices()
            .rfind(|(_, character)| character.is_whitespace())
            .map_or(0, |(index, c)| index + c.len_utf8());
        self.remove_to_cursor(start);
    }

    fn line_start(&self) -> usize {
        self.text[..self.cursor].rfind('\n').map_or(0, |index| index + 1)
    }

    pub fn delete_to_start(&mut self) {
        self.remove_to_cursor(self.line_start());
    }

    pub fn delete_to_end(&mut self) {
        let end = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |index| self.cursor + index);
        self.text.replace_range(self.cursor..end, "");
        self.goal = None;
    }

    pub fn home(&mut self) {
        self.cursor = self.line_start();
        self.goal = None;
    }

    pub fn end(&mut self) {
        self.cursor = self.text[self.cursor..]
            .find('\n')
            .map_or(self.text.len(), |index| self.cursor + index);
        self.goal = None;
    }

    pub fn left(&mut self) {
        if let Some(start) = self.previous() {
            self.cursor = start;
            self.goal = None;
        }
    }

    pub fn right(&mut self) {
        if let Some(next) = self.text[self.cursor..].chars().next() {
            self.cursor += next.len_utf8();
            self.goal = None;
        }
    }

    fn rows(&self, width: u16) -> Vec<Row> {
        let width = width.max(1);
        let mut rows = Vec::new();
        let mut start = 0;
        let mut used = 0u16;
        for (index, character) in self.text.char_indices() {
            if character == '\n' {
                rows.push(Row { start, end: index });
                if used >= width {
                    rows.push(Row { start: index, end: index });
                }
                start = index + 1;
                used = 0;
                continue;
            }
            let cells = char_width(character);
            if used + cells > width && used > 0 {
                rows.push(Row { start, end: index });
                start = index;
                used = 0;
            }
            used += cells;
        }
        rows.push(Row { start, end: self.text.len() });
        if used >= width {
            let end = self.text.len();
            rows.push(Row { start: end, end });
        }
        rows
    }

    fn row_of(rows: &[Row], cursor: usize) -> usize {
        rows.partition_point(|row| row.start <= cursor).saturating_sub(1)
    }

    fn column(&self, row: Row, cursor: usize) -> u16 {
        self.text[row.start..cursor.clamp(row.start, row.end)].width()
            as u16
    }

    // False when the cursor is already on the first or the last row.
    fn move_row(&mut self, width: u16, up: bool) -> bool {
        let rows = self.rows(width);
        let current = Self::row_of(&rows, self.cursor);
        let target = if up {
            current.checked_sub(1)
        } else {
            Some(current + 1).filter(|row| *row < rows.len())
        };
        let Some(target) = target else {
            return false;
        };
        let goal = self
            .goal
            .unwrap_or_else(|| self.column(rows[current], self.cursor));
        let row = rows[target];
        let mut position = row.start;
        let mut used = 0;
        for (index, character) in
            self.text[row.start..row.end].char_indices()
        {
            let cells = char_width(character);
            if used + cells > goal {
                break;
            }
            used += cells;
            position = row.start + index + character.len_utf8();
        }
        self.cursor = position;
        self.goal = Some(goal);
        true
    }

    /// Moves one row up; false on the first row.
    pub fn up(&mut self, width: u16) -> bool {
        self.move_row(width, true)
    }

    /// Moves one row down; false on the last row.
    pub fn down(&mut self, width: u16) -> bool {
        self.move_row(width, false)
    }

    pub fn is_command_text(&self) -> bool {
        self.text.starts_with('/') && !self.text.contains('\n')
    }

    pub fn lines(&self, width: u16) -> Vec<String> {
        self.rows(width)
            .iter()
            .map(|row| self.text[row.start..row.end].to_owned())
            .collect()
    }

    pub fn cursor(&self, width: u16) -> (u16, u16) {
        let rows = self.rows(width);
        let row = Self::row_of(&rows, self.cursor);
        let column = self.column(rows[row], self.cursor);
        (column.min(width.max(1) - 1), row.min(u16::MAX as usize) as u16)
    }

    pub fn height(&self, width: u16, max: u16) -> u16 {
        self.rows(width).len().clamp(1, max.max(1) as usize) as u16
    }

    pub fn over_limit(&self) -> bool {
        self.text.len() > MAX_TEXT
    }

    pub fn byte_note(&self) -> Option<String> {
        (self.text.len() > NOTE_FROM)
            .then(|| format!("{}/{MAX_TEXT}", self.text.len()))
    }
}
