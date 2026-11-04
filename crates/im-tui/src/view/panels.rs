use super::frame::fit;
use super::{Style, UiState};
use crate::{cell_width, verification_visible, wrap_text};
use base64::{engine::general_purpose::STANDARD, Engine};
use im_app::state::{AppState, Panel};
use im_app::text::clean_text;
use im_core::client::ChatView;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph},
    Frame,
};

const MAX_PANEL_WIDTH: u16 = 72;

#[derive(Default)]
pub struct ChatPicker {
    pub selected: usize,
    pub filter: String,
}

/// Chats that match the picker filter, in list order.
pub fn picker_chats<'a>(
    state: &'a AppState,
    picker: &ChatPicker,
) -> Vec<&'a ChatView> {
    let filter = picker.filter.to_lowercase();
    state
        .snapshot
        .chats
        .iter()
        .filter(|chat| chat.label.to_lowercase().contains(&filter))
        .collect()
}

/// True when the screen can show the complete code in the panel.
pub fn verify_ready(state: &AppState, width: u16, height: u16) -> bool {
    let Panel::Verify { code, .. } = &state.panel else {
        return false;
    };
    let inner = panel_width(width).saturating_sub(4) as usize;
    let height = height as usize;
    verification_visible(code, inner, height)
        && code_rows(code, inner).len() <= height.saturating_sub(12)
}

// Breaks only between groups, so that a person can compare whole groups.
fn code_rows(code: &str, width: usize) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for group in code.split_whitespace() {
        match rows.last_mut() {
            Some(row) if row.len() + 1 + group.len() <= width => {
                row.push(' ');
                row.push_str(group);
            }
            _ => rows.push(group.to_owned()),
        }
    }
    rows
}

/// The sequence that asks the terminal to copy text to the clipboard.
pub fn osc52(text: &str) -> String {
    format!("\u{1b}]52;c;{}\u{7}", STANDARD.encode(text))
}

fn panel_width(width: u16) -> u16 {
    width.saturating_sub(4).min(MAX_PANEL_WIDTH)
}

// Draws a centered box and returns the area inside it.
fn open_box(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    rows: usize,
    style: Style,
) -> Rect {
    let width = panel_width(area.width);
    let limit = area.height.saturating_sub(2);
    let height = (rows as u16).saturating_add(2).min(limit);
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(style.accent())
        .title(format!(" {title} "));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner }
}

fn text_panel(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    lines: Vec<Line<'static>>,
    footer: &str,
    style: Style,
) {
    let inner = open_box(frame, area, title, lines.len() + 2, style);
    let chunks =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)])
            .split(inner);
    frame.render_widget(Paragraph::new(lines), chunks[0]);
    frame.render_widget(
        Paragraph::new(footer.to_owned()).style(style.dim()),
        chunks[1],
    );
}

fn plain(text: impl Into<String>) -> Line<'static> {
    Line::raw(text.into())
}

fn draw_chats(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let style = ui.style;
    let chats = picker_chats(state, &ui.picker);
    ui.picker.selected =
        ui.picker.selected.min(chats.len().saturating_sub(1));
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let mut lines = vec![Line::from(vec![
        Span::styled("› ", style.accent()),
        Span::raw(fit(&ui.picker.filter, room.saturating_sub(2))),
    ])];
    let visible = area.height.saturating_sub(6) as usize;
    let first =
        ui.picker.selected.saturating_sub(visible.saturating_sub(1));
    for (index, chat) in chats.iter().enumerate().skip(first).take(visible)
    {
        let count = if chat.unread > 0 {
            format!(" {} ●", chat.unread)
        } else if state.is_new(&chat.id) {
            " new ●".to_owned()
        } else {
            String::new()
        };
        let name_room = room.saturating_sub(cell_width(&count) + 2);
        let name = fit(&clean_text(&chat.label), name_room);
        let gap = name_room.saturating_sub(cell_width(&name));
        let text = format!("  {name}{}{count}", " ".repeat(gap));
        let line_style = if index == ui.picker.selected {
            ratatui::style::Style::default()
                .add_modifier(Modifier::REVERSED)
        } else {
            ratatui::style::Style::default()
        };
        lines.push(Line::styled(text, line_style));
    }
    if chats.is_empty() {
        lines.push(Line::styled("  no match", style.dim()));
    }
    text_panel(
        frame,
        area,
        "Chats",
        lines,
        "Enter open · Esc close",
        style,
    );
}

fn draw_invitation(
    frame: &mut Frame,
    area: Rect,
    code: &str,
    ui: &mut UiState,
) {
    let style = ui.style;
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let rows = wrap_text(code, room);
    let inner = open_box(frame, area, "Invitation", rows.len() + 1, style);
    let body = inner.height.saturating_sub(1) as usize;
    ui.panel_scroll = ui.panel_scroll.min(rows.len().saturating_sub(body));
    let lines: Vec<Line> = rows
        .iter()
        .skip(ui.panel_scroll)
        .take(body)
        .map(|row| Line::raw(row.clone()))
        .collect();
    let chunks =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)])
            .split(inner);
    frame.render_widget(Paragraph::new(lines), chunks[0]);
    frame.render_widget(
        Paragraph::new("y copy · PgUp/PgDn scroll · Esc close")
            .style(style.dim()),
        chunks[1],
    );
}

fn draw_verify(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    code: &str,
    style: Style,
) {
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let (lines, footer) = if verify_ready(state, area.width, area.height) {
        let mut lines = vec![
            plain("Compare this code through a trusted channel:"),
            plain(""),
        ];
        lines.extend(
            code_rows(code, room)
                .into_iter()
                .map(|row| Line::styled(row, style.warning())),
        );
        (lines, "Enter confirm · Esc cancel")
    } else {
        let lines =
            vec![plain("Enlarge the window to see the full code.")];
        (lines, "Esc cancel")
    };
    text_panel(frame, area, "Verify identity", lines, footer, style);
}

fn draw_status(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    style: Style,
) {
    let online = match state.online {
        Some(true) => "online",
        Some(false) => "offline",
        None => "connecting",
    };
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let lines = vec![
        plain(fit(&format!("Profile:  {}", state.path.display()), room)),
        plain(fit(
            &format!("Identity: {}", state.snapshot.own_label),
            room,
        )),
        plain(fit(&format!("Server:   {}", state.snapshot.server), room)),
        plain(format!("State:    {online}")),
        plain(format!("Version:  {}", env!("CARGO_PKG_VERSION"))),
    ];
    text_panel(frame, area, "Status", lines, "Esc close", style);
}

fn draw_debug(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    style: Style,
) {
    let Some(debug) = &state.debug else {
        return;
    };
    let sync = debug
        .last_sync_ms
        .map_or("none".to_owned(), |ms| format!("{ms} ms"));
    let mut lines = vec![
        plain(format!("Send queue: {}", debug.queue)),
        plain(format!("Last sync:  {sync}")),
        plain("Recent errors:"),
    ];
    lines.extend(
        debug.errors.iter().map(|error| plain(format!("  {error}"))),
    );
    text_panel(frame, area, "Debug", lines, "Esc close", style);
}

pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let style = ui.style;
    match &state.panel {
        Panel::None => {}
        Panel::Help(rows) => {
            let room = panel_width(area.width).saturating_sub(4) as usize;
            let lines =
                rows.iter().map(|row| plain(fit(row, room))).collect();
            text_panel(frame, area, "Commands", lines, "Esc close", style);
        }
        Panel::Chats { .. } => draw_chats(frame, area, state, ui),
        Panel::Invitation(code) => draw_invitation(frame, area, code, ui),
        Panel::Verify { code, .. } => {
            draw_verify(frame, area, state, code, style);
        }
        Panel::Status => draw_status(frame, area, state, style),
        Panel::Debug => draw_debug(frame, area, state, style),
        // The group panels come with the group screen.
        Panel::Members | Panel::Requests | Panel::Invites => {}
    }
}
