use super::frame::fit;
use super::UiState;
use im_app::state::AppState;
use ratatui::{
    layout::{Position, Rect},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
    Frame,
};

const FORM_WIDTH: u16 = 60;
const FORM_HEIGHT: u16 = 8;

pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &UiState,
) {
    let Some(form) = &ui.form else {
        return;
    };
    let style = ui.style;
    let width = area.width.saturating_sub(4).min(FORM_WIDTH);
    // a note above the input, wrapped by words to the room of the form
    let mut note: Vec<String> = form
        .note()
        .map(|text| wrap(text, width.saturating_sub(4) as usize))
        .unwrap_or_default();
    if !form.grid().is_empty() {
        note.push(String::new());
        note.extend(form.grid().iter().map(|line| line.to_string()));
    }
    let height = FORM_HEIGHT + note.len() as u16;
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height: height.min(area.height),
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(style.accent())
        .title(format!(" {} ", form.title()));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let room = inner.width.saturating_sub(2) as usize;
    let label = form.label();
    let shown = if form.masked() {
        "•".repeat(form.input.chars().count())
    } else {
        im_app::text::clean_text(&form.input)
    };
    let tail: String = {
        let keep = room.saturating_sub(1);
        let count = shown.chars().count();
        shown.chars().skip(count.saturating_sub(keep)).collect()
    };
    let column = crate::cell_width(&tail) as u16;
    // a sent form shows no input line and no cursor.
    let input = if form.is_working() { String::new() } else { tail };
    let mut lines = vec![Line::raw("")];
    for line in &note {
        lines.push(Line::styled(format!(" {line}"), style.dim()));
    }
    lines.extend([
        Line::raw(format!(" {}", fit(&label, room))),
        Line::raw(format!(" {input}")),
        Line::raw(""),
    ]);
    if let Some(notice) = state.notice_of(im_app::view::ViewId::MAIN) {
        let tone =
            if notice.error { style.error() } else { style.accent() };
        lines.push(Line::from(Span::styled(
            format!(" {}", fit(&notice.text, room)),
            tone,
        )));
    } else {
        lines.push(Line::styled(form.hint(), style.dim()));
    }
    frame.render_widget(Paragraph::new(lines), inner);
    if !form.is_working() {
        frame.set_cursor_position(Position::new(
            inner.x + 1 + column,
            inner.y + 2 + note.len() as u16,
        ));
    }
}

/// The words of `text` in lines of at most `width` cells.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line)
                if crate::cell_width(line)
                    + 1
                    + crate::cell_width(word)
                    <= width =>
            {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    #[test]
    fn a_note_wraps_within_the_form() {
        let room = (FORM_WIDTH - 4) as usize;
        let lines = wrap(im_app::onboard::NO_BACKUP, room);
        assert!(lines.iter().all(|line| crate::cell_width(line) <= room));
        assert_eq!(lines.join(" "), im_app::onboard::NO_BACKUP);
    }
}
