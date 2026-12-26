use super::frame::fit;
use super::{Style, UiState};
use crate::{cell_width, wrap_text};
use im_app::state::AppState;
use im_app::text::{
    clean_text, member_hint, own_name_beside, request_symbols,
};
use im_app::time::{clock, day};
use im_core::client::{ChatView, Delivery, MessageView, Setup};
use ratatui::{
    layout::Rect,
    style::Modifier,
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

const TIME_CELLS: usize = 5;
const MARK_CELLS: usize = 3;
const MAX_NAME_CELLS: usize = 10;

/// The scroll position in rows from the bottom. Zero follows new messages.
#[derive(Default)]
pub struct Feed {
    pub scroll: usize,
    pub at_oldest: bool,
    chat: Option<String>,
    count: usize,
    hit: Option<(usize, usize, usize)>,
    selected: Option<usize>,
}

pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn divider(text: &str, width: usize, style: Style) -> Line<'static> {
    let label = format!(" {text} ");
    let rest = width.saturating_sub(cell_width(&label));
    let left = rest / 2;
    Line::styled(
        format!("{}{label}{}", "─".repeat(left), "─".repeat(rest - left)),
        style.dim(),
    )
}

fn mark(delivery: Delivery, style: Style) -> Span<'static> {
    match delivery {
        Delivery::Queued => Span::styled("·", style.dim()),
        Delivery::ServerAccepted => Span::styled("✓", style.dim()),
        Delivery::PeerReceived => Span::styled("✓✓", style.good()),
        Delivery::Failed => Span::styled("!", style.dim()),
    }
}

struct Context<'a> {
    chat: &'a ChatView,
    width: usize,
    style: Style,
    marker: Option<usize>,
    hit: Option<usize>,
    selected: Option<usize>,
    today: String,
    last_outgoing: Option<usize>,
}

// Each row repeats the sender, so that peer text cannot look like a new
// message from another person.
fn message_rows(
    index: usize,
    message: &MessageView,
    context: &Context,
) -> Vec<Line<'static>> {
    let Context { width, style, .. } = *context;
    let mut rows = Vec::new();
    let date = day(message.timestamp);
    let previous = index
        .checked_sub(1)
        .and_then(|before| context.chat.messages.get(before));
    let new_day = match previous {
        Some(before) => day(before.timestamp) != date,
        None => date != context.today,
    };
    if new_day {
        rows.push(divider(&date, width, style));
    }
    if context.marker == Some(index) {
        rows.push(divider("new", width, style));
    }
    // A system line of a group change has no author and no time.
    if let Some(event) = &message.event {
        let text = fit(&clean_text(event), width);
        let left = width.saturating_sub(cell_width(&text)) / 2;
        rows.push(Line::styled(
            format!("{}{text}", " ".repeat(left)),
            style.dim(),
        ));
        return rows;
    }
    let name_cells = (width / 5).min(MAX_NAME_CELLS);
    let label = match &message.sender {
        // A group row names its sender; a verified member has a mark.
        Some(sender) => {
            let verified = context.chat.members.iter().any(|member| {
                let shown = member.alias.as_ref().unwrap_or(&member.name);
                shown == sender && member.verified
            });
            let mark = if verified { " ✓" } else { "" };
            format!("{}{mark}", clean_text(sender))
        }
        None => clean_text(&context.chat.label),
    };
    let name =
        fit(if message.outgoing { "you" } else { &label }, name_cells);
    let pad = " ".repeat(name_cells - cell_width(&name).min(name_cells));
    let name_style =
        if message.outgoing { style.dim() } else { style.accent() };
    let gutter = TIME_CELLS + 1 + name_cells + 2;
    // An own name is only a grey hint after the shown name. A name that
    // another member also uses has a mark.
    let own = own_name_beside(
        message.sender.as_deref().unwrap_or_default(),
        message.sender_own_name.as_deref(),
        message.sender_clash,
    );
    let hint = own.and_then(|own| {
        let own = fit(&clean_text(own), MAX_NAME_CELLS);
        member_hint(Some(&own), message.sender_clash)
            .map(|hint| format!("{hint} "))
    });
    let hint_cells = hint.as_deref().map_or(0, cell_width);
    let text_cells =
        width.saturating_sub(gutter + MARK_CELLS + hint_cells).max(1);
    let wrapped: Vec<String> = if message.deleted {
        vec!["message deleted".to_owned()]
    } else {
        message
            .text
            .split('\n')
            .flat_map(|line| wrap_text(&clean_text(line), text_cells))
            .collect()
    };
    let last = wrapped.len().saturating_sub(1);
    let highlighted =
        context.hit == Some(index) || context.selected == Some(index);
    for (row, text) in wrapped.into_iter().enumerate() {
        let time = if row == 0 {
            clock(message.timestamp)
        } else {
            " ".repeat(TIME_CELLS)
        };
        let used = cell_width(&text);
        let mut text_style = if message.deleted {
            style.dim().add_modifier(Modifier::ITALIC)
        } else {
            ratatui::style::Style::default()
        };
        if highlighted {
            text_style = text_style.add_modifier(Modifier::REVERSED);
        }
        let mut spans = vec![
            Span::styled(time, style.dim()),
            Span::raw(" "),
            Span::styled(format!("{name}{pad}"), name_style),
            Span::raw("  "),
        ];
        match (&hint, row) {
            (Some(hint), 0) => {
                let tone = if message.sender_clash {
                    style.warning()
                } else {
                    style.dim()
                };
                spans.push(Span::styled(hint.clone(), tone));
            }
            (Some(_), _) => spans.push(Span::raw(" ".repeat(hint_cells))),
            (None, _) => {}
        }
        spans.push(Span::styled(text, text_style));
        if message.outgoing && row == last {
            spans.push(Span::raw(
                " ".repeat(text_cells.saturating_sub(used) + 1),
            ));
            spans.push(mark(message.delivery, style));
        }
        rows.push(Line::from(spans));
    }
    if context.last_outgoing == Some(index) {
        if let Some(problem) = context.chat.problem {
            let text = format!(
                "{}Delivery problem: {}",
                " ".repeat(gutter),
                problem.description()
            );
            rows.push(Line::styled(fit(&text, width), style.error()));
        }
    }
    rows
}

fn empty_chat(
    area: Rect,
    frame: &mut Frame,
    style: Style,
    text: Vec<String>,
) {
    let lines: Vec<Line> = text
        .into_iter()
        .map(|line| Line::styled(line, style.dim()))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

// Keeps a scrolled view on its rows, and moves it to a new search hit.
fn rows_after(chat: &ChatView, index: usize, context: &Context) -> usize {
    chat.messages[index + 1..]
        .iter()
        .enumerate()
        .map(|(offset, view)| {
            message_rows(index + 1 + offset, view, context).len()
        })
        .sum()
}

fn update_position(
    feed: &mut Feed,
    state: &AppState,
    chat: &ChatView,
    context: &Context,
) {
    if feed.chat.as_deref() != Some(chat.id.as_str()) {
        feed.chat = Some(chat.id.clone());
        feed.scroll = 0;
        feed.count = chat.messages.len();
        feed.hit = None;
    }
    if chat.messages.len() > feed.count && feed.scroll > 0 {
        let added: usize = chat.messages[feed.count..]
            .iter()
            .enumerate()
            .map(|(offset, message)| {
                message_rows(feed.count + offset, message, context).len()
            })
            .sum();
        feed.scroll += added;
    }
    feed.count = chat.messages.len();
    let hit = state.view().search.as_ref().and_then(|search| {
        let found = search.hits.get(search.current)?;
        Some((found.message, found.start, search.current))
    });
    if hit != feed.hit {
        if let Some((message, _, _)) = hit {
            feed.scroll = chat.messages[message + 1..]
                .iter()
                .enumerate()
                .map(|(offset, view)| {
                    message_rows(message + 1 + offset, view, context).len()
                })
                .sum();
        }
        feed.hit = hit;
    }
    // A new selection scrolls to its message.
    if context.selected != feed.selected {
        if let Some(index) = context.selected {
            feed.scroll = rows_after(chat, index, context);
        }
        feed.selected = context.selected;
    }
}

pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let style = ui.style;
    let Some(chat) = state.active_chat() else {
        let text = vec![
            String::new(),
            " No chats yet.".to_owned(),
            " /contact creates a code for a new direct chat.".to_owned(),
            " /join CODE accepts an invitation.".to_owned(),
        ];
        empty_chat(area, frame, style, text);
        return;
    };
    let context = Context {
        chat,
        width: area.width as usize,
        style,
        marker: state.view().new_marker,
        hit: state
            .view()
            .search
            .as_ref()
            .and_then(|search| search.hits.get(search.current))
            .map(|hit| hit.message),
        selected: ui.selection.as_ref().and_then(|id| {
            chat.messages.iter().position(|message| &message.id == id)
        }),
        today: day(now()),
        last_outgoing: chat.messages.iter().rposition(|m| m.outgoing),
    };
    update_position(&mut ui.feed, state, chat, &context);
    if chat.messages.is_empty() {
        let group = chat.kind == im_core::group::GroupKind::Group;
        let mut text = if chat.setup == Setup::Pending && group {
            let mut text = vec![
                " Waiting to be added to the group.".to_owned(),
                " A link needs approval by an owner or admin.".to_owned(),
            ];
            if let Some(code) = &chat.request_code {
                text.push(format!(
                    " Your request code: {}",
                    request_symbols(code)
                ));
            }
            text
        } else if chat.setup == Setup::Pending {
            vec![
                " Waiting for the other person.".to_owned(),
                " An invitation works once. If it was used before, ask"
                    .to_owned(),
                " for a new code from /contact.".to_owned(),
            ]
        } else {
            vec![" No messages yet.".to_owned()]
        };
        if let Some(problem) = chat.problem {
            text.push(format!(" {}", problem.description()));
        }
        empty_chat(area, frame, style, text);
        return;
    }
    // Build only the rows that the view needs, from the newest message.
    let height = area.height as usize;
    let wanted = ui.feed.scroll.saturating_add(height);
    let mut blocks: Vec<Vec<Line>> = Vec::new();
    let mut total = 0;
    let mut reached_first = false;
    for (index, message) in chat.messages.iter().enumerate().rev() {
        let rows = message_rows(index, message, &context);
        total += rows.len();
        blocks.push(rows);
        reached_first = index == 0;
        if total >= wanted {
            break;
        }
    }
    ui.feed.scroll = ui.feed.scroll.min(total.saturating_sub(height));
    ui.feed.at_oldest = reached_first && ui.feed.scroll + height >= total;
    let rows: Vec<Line> = blocks.into_iter().rev().flatten().collect();
    let end = rows.len() - ui.feed.scroll;
    let start = end.saturating_sub(height);
    let visible = rows[start..end].to_vec();
    let top = height.saturating_sub(visible.len());
    let mut lines = vec![Line::raw(""); top];
    lines.extend(visible);
    frame.render_widget(Paragraph::new(lines), area);
}
