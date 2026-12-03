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
    // a note gets its sentences one on a line, above the input
    let note: Vec<&str> = form
        .note()
        .map(|text| text.split_inclusive(". ").map(str::trim).collect())
        .unwrap_or_default();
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
    for sentence in &note {
        lines.push(Line::styled(
            format!(" {}", fit(sentence, room)),
            style.dim(),
        ));
    }
    lines.extend([
        Line::raw(format!(" {}", fit(label, room))),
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
