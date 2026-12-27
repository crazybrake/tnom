use super::forms::wrap;
use super::{feed, Feed, Style, UiState};
use crate::cell_width;
use im_app::commands::{typed, usage};
use im_app::completion::completion;
use im_app::recovery;
use im_app::state::Notice;
use im_app::state::{AppState, Panel, Unread};
use im_app::text::clean_text;
use im_app::view::ViewId;
use im_core::brand;
use im_core::client::{ChatView, Problem, Setup, Verification};
use im_core::group::{GroupKind, Rights};
use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::Modifier,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
    Frame,
};

const WIDE_STATUS: u16 = 50;
const MAX_SUGGESTIONS: usize = 5;
/// The most rows of the notes under the state of the connection, and of
/// a notice.
const MAX_NOTES: usize = 4;
const MAX_NOTICE: usize = 3;

/// Cuts text to a number of terminal cells.
pub(super) fn fit(text: &str, cells: usize) -> String {
    let mut used = 0;
    let mut output = String::new();
    for character in text.chars() {
        let size =
            unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + size > cells {
            break;
        }
        used += size;
        output.push(character);
    }
    output
}

fn chat_state(chat: &ChatView, style: Style) -> Span<'static> {
    // Saved messages have no peer to verify.
    if chat.saved {
        return Span::styled("notes to self", style.dim());
    }
    if chat.restored {
        return Span::styled("from a backup, only to read", style.dim());
    }
    if chat.setup == Setup::Pending {
        return Span::styled("… setup pending", style.warning());
    }
    if chat.setup == Setup::Expired {
        return Span::styled("✗ setup expired", style.error());
    }
    if chat.kind == GroupKind::Group {
        return group_state(chat, style);
    }
    match chat.verification {
        Verification::Verified => Span::styled("✓ verified", style.good()),
        Verification::Unverified => {
            Span::styled("! unverified", style.warning())
        }
        Verification::KeyChanged => {
            Span::styled("✗ key changed", style.error())
        }
    }
}

// Members, own role, and waiting requests for a manager. Each member
// is verified one by one, so the group has no single mark.
fn group_state(chat: &ChatView, style: Style) -> Span<'static> {
    let role = chat
        .role
        .map(|role| format!("{role:?}").to_lowercase())
        .unwrap_or_default();
    let mut text = format!("· {} members · {role}", chat.members.len());
    if chat.rights.has(Rights::INVITE) && !chat.requests.is_empty() {
        text.push_str(&format!(" · {} requests", chat.requests.len()));
        return Span::styled(text, style.warning());
    }
    Span::styled(text, style.dim())
}

/// True when the own role cannot send in the active group.
fn missed(chat: &ChatView) -> bool {
    chat.problem == Some(Problem::MissedHistory)
}

pub(super) fn read_only(state: &AppState) -> bool {
    state.active_chat().is_some_and(|chat| {
        chat.kind == GroupKind::Group
            && chat.setup == Setup::Ready
            && !chat.rights.has(Rights::SEND)
    })
}

fn top_line(state: &AppState, style: Style, width: u16) -> Line<'static> {
    let right = match state.other_unread() {
        Unread::None => String::new(),
        Unread::One { label, count } => {
            let name = fit(&im_app::text::clean_text(&label), 16);
            if count == 0 {
                format!("{name} new ●")
            } else {
                format!("{name} {count} ●")
            }
        }
        Unread::Many { count } => format!("{count} ●"),
    };
    let mut spans = Vec::new();
    match state.active_chat() {
        Some(chat) => {
            let mark = chat_state(chat, style);
            let room = (width as usize).saturating_sub(
                cell_width(&right) + cell_width(&mark.content) + 4,
            );
            let label = fit(&im_app::text::clean_text(&chat.label), room);
            spans.push(Span::raw(format!(" {label} ")));
            spans.push(mark);
        }
        None => spans.push(Span::raw(format!(" {}", brand::DISPLAY_NAME))),
    }
    let used: usize =
        spans.iter().map(|span| cell_width(&span.content)).sum();
    let gap =
        (width as usize).saturating_sub(used + cell_width(&right) + 1);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::styled(right, style.accent()));
    Line::from(spans)
}

fn position(feed: &Feed) -> Option<String> {
    (feed.scroll > 0).then(|| {
        let oldest = if feed.at_oldest { "oldest " } else { "" };
        format!("↑ {oldest}{} rows", feed.scroll)
    })
}

/// Shows this notice in place of all other texts when there is one.
fn status_line(
    state: &AppState,
    notice: Option<&Notice>,
    style: Style,
    width: u16,
    feed: &Feed,
) -> Line<'static> {
    // in a chat, the state of the server of that chat.
    let online = match state.active_chat() {
        Some(chat) => state.chat_online(chat),
        None => state.online,
    };
    let (mark, mark_style) = match online {
        _ if state.has_no_server() => ("● no server", style.dim()),
        Some(true) => ("● online", style.good()),
        Some(false) => ("● offline", style.error()),
        None => ("● connecting", style.warning()),
    };
    let mut spans =
        vec![Span::raw(" "), Span::styled(mark.to_owned(), mark_style)];
    let dim = style.dim();
    spans.push(Span::styled(" · ", dim));
    if let Some(text) = im_app::commands::tor_text(&state.tor) {
        let tone = match state.tor {
            im_net::TorStatus::Ready => style.good(),
            im_net::TorStatus::Failed(_) => style.error(),
            _ => style.warning(),
        };
        spans.push(Span::styled(text, tone));
        spans.push(Span::styled(" · ", dim));
    }
    if let Some(text) = position(feed) {
        spans.push(Span::styled(text, style.accent()));
        spans.push(Span::styled(" · ", dim));
    }
    if let Some(notice) = notice {
        let tone =
            if notice.error { style.error() } else { style.accent() };
        let text = match notice.hint {
            Some(hint) => format!("{}. {hint}", notice.text),
            None => notice.text.clone(),
        };
        spans.push(Span::styled(text, tone));
        return Line::from(spans);
    }
    if let Some(search) = &state.view().search {
        let position = search.current + 1;
        let text = format!(
            "search {position}/{} · Enter next · Esc close",
            search.hits.len()
        );
        spans.push(Span::styled(text, style.accent()));
        return Line::from(spans);
    }
    // In a group, the own name there, so that a person sees what the
    // others see.
    let own = match state.active_chat() {
        Some(chat) if chat.kind == GroupKind::Group => chat
            .own_name
            .as_deref()
            .map_or_else(|| "no name".to_owned(), clean_text),
        _ => state.snapshot.own_label.clone(),
    };
    if !own.is_empty() {
        spans.push(Span::styled(format!("{own} · "), dim));
    }
    let hints = if width >= WIDE_STATUS {
        "^O chats · Alt-Up select · / commands"
    } else {
        "/ commands"
    };
    spans.push(Span::styled(hints, dim));
    Line::from(spans)
}

fn suggestion_lines(
    state: &AppState,
    ui: &UiState,
    width: u16,
) -> Vec<Line<'static>> {
    if !matches!(state.view().panel, Panel::None) {
        return Vec::new();
    }
    let text = ui.composer.text();
    let row = |mark: &str, name: &str, note: &str| {
        let name = format!(" {mark} {name:<15} ");
        let name = fit(&name, width as usize);
        let room = (width as usize).saturating_sub(cell_width(&name));
        Line::from(vec![
            Span::styled(name, ui.style.accent()),
            Span::styled(fit(note, room), ui.style.dim()),
        ])
    };
    // The usage stays while the person types the arguments. It comes from
    // the registry, so it never repeats a typed code.
    let mut lines: Vec<Line> = typed(text, state.place())
        .map(|(spec, _)| row(" ", &usage(spec), spec.summary))
        .into_iter()
        .collect();
    let cycle = ui.cycle.as_ref().filter(|cycle| cycle.line == text);
    let fresh = match cycle {
        Some(_) => None,
        None => completion(text, state),
    };
    let found = cycle.map(|cycle| &cycle.completion).or(fresh.as_ref());
    let current = cycle.map(|cycle| cycle.index);
    let room = MAX_SUGGESTIONS - lines.len();
    // The match in the line stays in view.
    let first = current.map_or(0, |at| (at + 1).saturating_sub(room));
    let choices = found.map_or(&[][..], |found| &found.choices);
    lines.extend(choices.iter().enumerate().skip(first).take(room).map(
        |(at, choice)| {
            let mark = if current == Some(at) { "›" } else { " " };
            row(mark, &choice.label, &choice.note)
        },
    ));
    lines
}

fn draw_composer(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &UiState,
    inner_width: u16,
) {
    let style = ui.style;
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded);
    if let Some(note) = ui.composer.byte_note() {
        let tone = if ui.composer.over_limit() {
            style.error()
        } else {
            style.warning()
        };
        block = block.title_top(
            Line::from(Span::styled(format!(" {note} "), tone))
                .right_aligned(),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let (column, row) = ui.composer.cursor(inner_width);
    let first = row.saturating_sub(inner.height.saturating_sub(1));
    let lines: Vec<Line> = ui
        .composer
        .lines(inner_width)
        .into_iter()
        .enumerate()
        .skip(first as usize)
        .take(inner.height as usize)
        .map(|(index, text)| {
            let prompt = if index == 0 { " › " } else { "   " };
            Line::from(vec![
                Span::styled(prompt, style.accent()),
                Span::raw(text),
            ])
        })
        .collect();
    // the line takes only commands in a chat of a backup, and on a
    // device whose person came back on another one
    let restored = state.active_chat().is_some_and(|chat| chat.restored);
    let closed = state
        .closed_text()
        .or_else(|| restored.then_some("Only to read"))
        .filter(|_| ui.composer.text().is_empty());
    let lines = match closed {
        Some(text) => vec![Line::styled(
            format!(" ›  {text} · / for commands"),
            style.dim(),
        )],
        None => lines,
    };
    frame.render_widget(Paragraph::new(lines), inner);
    frame.set_cursor_position(Position::new(
        inner.x + 3 + column,
        inner.y + (row - first),
    ));
}

/// The local lines of a code that waits for a second Enter: the
/// warning or what a `/join` code names, and the keys, wrapped at the
/// width. At most 4 lines.
fn confirm_lines(state: &AppState, width: u16) -> Vec<Line<'static>> {
    let view = state.view();
    let text = match (&view.code_confirm, &view.join_confirm) {
        (Some(confirm), _) => {
            format!("{} {CONFIRM_KEYS}", confirm.warning)
        }
        (None, Some(join)) => format!("{}. {JOIN_KEYS}", join.line),
        (None, None) => return Vec::new(),
    };
    let room = usize::from(width.saturating_sub(2)).max(1);
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line)
                if cell_width(line) + 1 + cell_width(word) <= room =>
            {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.extend(crate::wrap_text(word, room)),
        }
    }
    lines
        .into_iter()
        .take(4)
        .map(|line| Line::from(format!(" {line}")))
        .collect()
}

/// The keys of a code that waits for a confirm.
pub const CONFIRM_KEYS: &str = "Enter sends it; Esc cancels.";

/// The keys of a `/join` that waits for a confirm.
pub const JOIN_KEYS: &str = "Enter joins; Esc cancels.";

pub(super) fn draw_main(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let style = ui.style;
    let inner_width = area.width.saturating_sub(5);
    let composer_rows = ui.composer.height(inner_width, area.height / 3);
    let shown = suggestion_lines(state, ui, area.width);
    let warning = state.active_chat().and_then(|chat| {
        if chat.verification == Verification::KeyChanged {
            Some(" Identity changed; sending is blocked. Use /verify.")
        } else if chat.history_differs {
            Some(" The group history differs between members.")
        } else if missed(chat) {
            Some(" Missed group history; history checks are off here.")
        } else {
            None
        }
    });
    let connection = im_app::sync_status::summary(state);
    let mut sync = vec![format!("{connection} · /status")];
    if let Some(back) = recovery::return_status(&state.snapshot) {
        sync.push(format!("{back} · /restore"));
    }
    if let Some(history) = im_app::sync_status::history_line(state) {
        sync.push(history);
    }
    let sync_height: usize = sync
        .iter()
        .map(|line| {
            cell_width(line)
                .max(1)
                .div_ceil(usize::from(area.width).max(1))
        })
        .sum();
    let confirm = confirm_lines(state, area.width);
    let room = usize::from(area.width.saturating_sub(2)).max(1);
    // the request for the old words stays until it is done
    let mut notes = Vec::new();
    if state.backup.words_needed {
        let text = format!("{}. /backup words", recovery::WORDS_NEEDED);
        notes.extend(wrap(&text, room));
    }
    let line = state.active_chat().and_then(recovery::return_line);
    let line = line.map(|line| wrap(&line, room)).unwrap_or_default();
    // the line of the chat has a row under each other note
    notes.truncate(MAX_NOTES - line.len().min(1));
    notes.extend(line);
    notes.truncate(MAX_NOTES);
    let notes: Vec<Line> = notes
        .into_iter()
        .map(|row| Line::styled(format!(" {row}"), style.warning()))
        .collect();
    // a notice shows in full, or its text ends early and its hint stays
    let most = MAX_NOTICE.max(usize::from(area.height / 3));
    let mut notice = state.notice_of(ViewId::MAIN).cloned();
    let mut status_rows = 1;
    while let Some(shown) = &mut notice {
        let status =
            status_line(state, Some(shown), style, area.width, &ui.feed);
        let text: String =
            status.spans.iter().map(|one| one.content.as_ref()).collect();
        status_rows = wrap(&text, room).len().max(1);
        let words = shown.text.trim_end_matches('…');
        let Some((rest, _)) = words.rsplit_once(' ') else { break };
        if status_rows <= most {
            break;
        }
        shown.text = format!("{rest}…");
    }
    let chunks = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(sync_height.min(4) as u16),
        Constraint::Length(u16::from(warning.is_some())),
        Constraint::Length(notes.len() as u16),
        Constraint::Min(1),
        Constraint::Length(confirm.len() as u16),
        Constraint::Length(composer_rows + 2),
        Constraint::Length(shown.len() as u16),
        Constraint::Length(status_rows.min(most) as u16),
    ])
    .split(area);
    frame.render_widget(
        Paragraph::new(top_line(state, style, area.width)),
        chunks[0],
    );
    frame.render_widget(
        Paragraph::new(sync.join("\n"))
            .wrap(Wrap { trim: false })
            .style(style.dim()),
        chunks[1],
    );
    if let Some(text) = warning {
        frame.render_widget(
            Paragraph::new(fit(text, area.width as usize))
                .style(style.error().add_modifier(Modifier::BOLD)),
            chunks[2],
        );
    }
    frame.render_widget(Paragraph::new(notes), chunks[3]);
    let chunks = &chunks[1..];
    feed::draw(frame, chunks[3], state, ui);
    frame.render_widget(
        Paragraph::new(confirm).style(style.warning()),
        chunks[4],
    );
    let chunks = &chunks[1..];
    if read_only(state) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(style.dim());
        let inner = block.inner(chunks[4]);
        frame.render_widget(block, chunks[4]);
        frame.render_widget(
            Paragraph::new(" read only").style(style.dim()),
            inner,
        );
    } else {
        draw_composer(frame, chunks[4], state, ui, inner_width);
    }
    frame.render_widget(Paragraph::new(shown), chunks[5]);
    // the feed set its position now
    let shown = notice.as_ref();
    let status = status_line(state, shown, style, area.width, &ui.feed);
    let mut status = Paragraph::new(status);
    if shown.is_some() {
        status = status.wrap(Wrap { trim: false });
    }
    frame.render_widget(status, chunks[6]);
}
