use super::forms::wrap;
use super::frame::fit;
use super::{Style, UiState, VerifyView};
use crate::{cell_width, verification_visible, wrap_text};
use base64::{engine::general_purpose::STANDARD, Engine};
use im_app::state::{AppState, Panel};
use im_app::text::{
    clean_text, member_hint, own_name_beside, request_line,
};
use im_core::client::{ChatView, TransferState};
use im_core::group::InviteKind;
use im_core::identity::{symbols_of_code, SYMBOLS};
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
pub fn verify_ready(
    state: &AppState,
    view: VerifyView,
    width: u16,
    height: u16,
) -> bool {
    let Panel::Verify { code, .. } = &state.view().panel else {
        return false;
    };
    let inner = panel_width(width).saturating_sub(4) as usize;
    let height = height as usize;
    let Some(rows) = view_rows(code, view, inner) else {
        return false;
    };
    let fits = rows.iter().all(|row| cell_width(row) <= inner);
    let visible = view != VerifyView::Hex
        || verification_visible(code, inner, height);
    fits && visible && rows.len() <= height.saturating_sub(12)
}

// Rows of up to six symbols. A narrow panel breaks a row of words in
// two, so that no word is cut.
fn symbol_rows(
    code: &str,
    words: bool,
    width: usize,
) -> Option<Vec<String>> {
    let symbols = symbols_of_code(code)?;
    let mut rows = Vec::new();
    for chunk in symbols.chunks(6) {
        let names: Vec<&str> = chunk
            .iter()
            .map(|index| {
                let (emoji, word) = SYMBOLS[*index];
                if words {
                    word
                } else {
                    emoji
                }
            })
            .collect();
        let row = names.join(" ");
        if cell_width(&row) <= width || !words {
            rows.push(row);
        } else {
            rows.extend(names.chunks(3).map(|half| half.join(" ")));
        }
    }
    Some(rows)
}

fn view_rows(
    code: &str,
    view: VerifyView,
    width: usize,
) -> Option<Vec<String>> {
    match view {
        VerifyView::Emoji => symbol_rows(code, false, width),
        VerifyView::Words => symbol_rows(code, true, width),
        VerifyView::Hex => Some(code_rows(code, width)),
    }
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
    ui: &UiState,
) {
    let style = ui.style;
    let view = ui.verify_view;
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let ready = verify_ready(state, view, area.width, area.height);
    let (lines, footer) = if ready {
        let mut lines = vec![
            plain("Compare this code through a trusted channel:"),
            plain(""),
        ];
        lines.extend(
            view_rows(code, view, room)
                .unwrap_or_default()
                .into_iter()
                .map(|row| Line::styled(row, style.warning())),
        );
        (lines, "Enter confirm · h view · Esc cancel")
    } else {
        let lines =
            vec![plain("Enlarge the window to see the full code.")];
        (lines, "Esc cancel")
    };
    text_panel(frame, area, "Verify identity", lines, footer, style);
}

fn draw_group_panel(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    style: Style,
) {
    let Some(chat) = state.active_chat() else {
        return;
    };
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let row = |text: String| plain(fit(&text, room));
    let (title, mut lines): (&str, Vec<Line<'static>>) = match state
        .view()
        .panel
    {
        Panel::Members => (
            "Members",
            chat.members
                .iter()
                .flat_map(|member| {
                    let role = format!("{:?}", member.role).to_lowercase();
                    let check = if member.verified { "✓" } else { " " };
                    let own = if member.own { "you" } else { "" };
                    // An alias shows first, with the local name that
                    // commands also take. An own name is only a hint.
                    let name = match &member.alias {
                        Some(alias) => format!(
                            "{} = {}",
                            clean_text(alias),
                            clean_text(&member.name)
                        ),
                        None => clean_text(&member.name),
                    };
                    let own_name = own_name_beside(
                        member.alias.as_ref().unwrap_or(&member.name),
                        member.own_name.as_deref(),
                        member.name_clash,
                    );
                    let hint = member_hint(own_name, member.name_clash)
                        .map_or_else(String::new, |hint| {
                            format!(" {hint}")
                        });
                    // a long name goes on in the next line, so that the
                    // role and the mark stay on the screen
                    let text = format!(
                        "{name:<18} {role:<7} {check} {own}{hint}"
                    );
                    wrap_text(&text, room.max(1)).into_iter().map(plain)
                })
                .collect(),
        ),
        Panel::Requests => (
            "Join requests",
            chat.requests
                .iter()
                .enumerate()
                .map(|(index, request)| {
                    row(request_line(index + 1, request))
                })
                .collect(),
        ),
        _ => (
            "Invitations",
            chat.invites
                .iter()
                .enumerate()
                .map(|(index, invite)| {
                    let kind = match invite.kind {
                        InviteKind::Once => "code",
                        InviteKind::Link => "link",
                    };
                    let days = invite
                        .expires_at
                        .saturating_sub(super::feed::now())
                        .div_ceil(86_400);
                    let approval =
                        if invite.approval { "  approval" } else { "" };
                    row(format!(
                        "{}  {kind}  {} uses  {days} days{approval}",
                        index + 1,
                        invite.uses_left
                    ))
                })
                .collect(),
        ),
    };
    if lines.is_empty() {
        lines.push(plain("None"));
    }
    text_panel(frame, area, title, lines, "Esc close", style);
}

fn draw_status(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let mut lines = vec![
        plain(fit(&format!("Profile:  {}", state.path.display()), room)),
        plain(fit(
            &format!("Identity: {}", state.snapshot.own_label),
            room,
        )),
        plain(format!("Servers:  {}", state.snapshot.gateways.len())),
        plain(format!(
            "State:    {}",
            im_app::sync_status::summary(state)
        )),
        plain(format!("Version:  {}", env!("CARGO_PKG_VERSION"))),
    ];
    for gateway in state
        .snapshot
        .gateways
        .iter()
        .filter(|g| g.registered || g.can_create)
    {
        let (name, balance) = im_app::text::gateway_line(gateway);
        lines.push(plain(fit(
            &format!("Gateway #{}: {name}, {balance}", gateway.id),
            room,
        )));
    }
    for (name, value) in im_app::sync_status::server_lines(state) {
        lines.push(plain(format!("{name}: {value}")));
    }
    if let Some(history) = im_app::sync_status::history_line(state) {
        lines.push(plain(history));
    }
    for detail in im_app::sync_status::history_details(state) {
        lines.push(plain(detail));
    }
    if state.snapshot.history.as_ref().is_some_and(|h| h.failed) {
        lines.push(plain("Use /history to retry"));
    }
    let rows: Vec<String> = lines
        .iter()
        .flat_map(|line| {
            let text: String = line
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect();
            wrap_text(&text, room.max(1))
        })
        .collect();
    scroll_panel(frame, area, "Status", &rows, ui);
}

/// A panel whose rows scroll when they do not fit.
fn scroll_panel(
    frame: &mut Frame,
    area: Rect,
    title: &str,
    rows: &[String],
    ui: &mut UiState,
) {
    let style = ui.style;
    let inner = open_box(frame, area, title, rows.len() + 1, style);
    let body = inner.height.saturating_sub(1) as usize;
    ui.panel_scroll = ui.panel_scroll.min(rows.len().saturating_sub(body));
    let shown: Vec<Line> = rows
        .iter()
        .skip(ui.panel_scroll)
        .take(body)
        .map(|row| plain(row.clone()))
        .collect();
    let chunks =
        Layout::vertical([Constraint::Min(1), Constraint::Length(1)])
            .split(inner);
    frame.render_widget(Paragraph::new(shown), chunks[0]);
    frame.render_widget(
        Paragraph::new("PgUp/PgDn scroll · Esc close").style(style.dim()),
        chunks[1],
    );
}

fn draw_guide(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let room = panel_width(area.width).saturating_sub(7) as usize;
    let guide = state.guide();
    let one = guide.lines.len() == 1;
    let mut rows = Vec::new();
    for (at, line) in guide.lines.iter().enumerate() {
        for (part, row) in wrap(line, room).into_iter().enumerate() {
            rows.push(match part {
                _ if one => row,
                0 => format!("{}. {row}", at + 1),
                _ => format!("   {row}"),
            });
        }
    }
    scroll_panel(frame, area, guide.title, &rows, ui);
}

fn draw_backup(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    ui: &mut UiState,
) {
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let mut page = state.backup_page();
    if state.backup.words_needed {
        page.push("/backup words  takes the words".to_owned());
    }
    if state.snapshot.guide.is_some() {
        page.push("/restore  shows what happens after a restore".into());
    }
    let rows: Vec<String> =
        page.iter().flat_map(|line| wrap(line, room)).collect();
    scroll_panel(frame, area, "Backup", &rows, ui);
}

/// The code that `y` copies: an invitation, or an open link code that
/// no request took yet.
pub fn copyable_code(state: &AppState) -> Option<&str> {
    match &state.view().panel {
        Panel::Invitation(code) => Some(code.as_str()),
        Panel::Devices => {
            let link = state.snapshot.link.as_ref()?;
            let code = link.code.as_ref()?;
            let open = link.request.is_none()
                && link.expires_at > super::feed::now();
            open.then_some(code.as_str())
        }
        _ => None,
    }
}

fn draw_devices(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    style: Style,
) {
    let room = panel_width(area.width).saturating_sub(4) as usize;
    let snapshot = &state.snapshot;
    let mut lines = vec![plain("Devices")];
    for device in &snapshot.devices {
        let mut tags = Vec::new();
        if device.this {
            tags.push("this device");
        }
        if device.primary {
            tags.push("primary");
        }
        let tags = if tags.is_empty() {
            String::new()
        } else {
            format!("  ({})", tags.join(", "))
        };
        lines.push(plain(fit(
            &format!("  {}{tags}", clean_text(&device.name)),
            room,
        )));
    }
    let now = super::feed::now();
    if let Some(sas) = &snapshot.link_sas {
        lines.push(plain(""));
        lines.push(plain("Compare this code with your other device."));
        lines.push(plain(format!("  {}", clean_text(sas))));
    }
    if let Some(link) = &snapshot.link {
        lines.push(plain(""));
        if let Some((name, sas)) = &link.request {
            lines.push(plain(fit(
                &format!(
                    "{} wants to link. Compare the code on both \
                     screens:",
                    clean_text(name)
                ),
                room,
            )));
            lines.push(plain(format!("  {}", clean_text(sas))));
            lines.push(plain("/device confirm  or  /device reject"));
        } else if let (Some(code), true) =
            (&link.code, link.expires_at > now)
        {
            let left = link.expires_at - now;
            lines.push(plain(format!(
                "Link code (expires in {} min):",
                left.div_ceil(60)
            )));
            for row in wrap_text(code, room) {
                lines.push(plain(row));
            }
            lines.push(plain("On the new device: /device join CODE NAME"));
        }
    }
    if !snapshot.transfers.is_empty() {
        lines.push(plain(""));
        lines.push(plain("Chats of the new device"));
        for transfer in &snapshot.transfers {
            let text = match &transfer.state {
                TransferState::Soon => "joins soon".to_owned(),
                TransferState::OldPeer(person) => format!(
                    "waits until {} opens the new version once",
                    clean_text(person)
                ),
                TransferState::ReadOnly => {
                    "read only on this device".to_owned()
                }
                TransferState::Unproved => {
                    "waits until another member writes".to_owned()
                }
            };
            lines.push(plain(fit(
                &format!("  {}: {text}", clean_text(&transfer.chat)),
                room,
            )));
        }
    }
    if state.backup.words_needed {
        lines.push(plain(""));
        let text = im_app::recovery::WORDS_NEEDED;
        lines.extend(wrap(text, room).into_iter().map(plain));
        lines.push(plain("/backup words  takes the words"));
    }
    if let Some(text) = im_app::onboard::link_elsewhere(&snapshot.devices)
    {
        lines.push(plain(""));
        lines.push(plain(fit(&clean_text(&text), room)));
    } else if snapshot.link.is_none() && snapshot.link_sas.is_none() {
        lines.push(plain(""));
        lines.push(plain("/device link  adds a device"));
    }
    let keys = if copyable_code(state).is_some() {
        "y copy · Esc close"
    } else {
        "Esc close"
    };
    text_panel(frame, area, "Devices", lines, keys, style);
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
    match &state.view().panel {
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
            draw_verify(frame, area, state, code, ui);
        }
        Panel::Status => draw_status(frame, area, state, ui),
        Panel::Debug => draw_debug(frame, area, state, style),
        // The form view draws the hidden inputs.
        Panel::Enroll
        | Panel::LinkPassword
        | Panel::RemovePassword
        | Panel::RecoveryKey
        | Panel::OldWords
        | Panel::KeyLoss(_) => {}
        Panel::Backup => draw_backup(frame, area, state, ui),
        Panel::ReturnGuide => draw_guide(frame, area, state, ui),
        Panel::Devices => draw_devices(frame, area, state, style),
        Panel::Members | Panel::Requests | Panel::Invites => {
            draw_group_panel(frame, area, state, style);
        }
    }
}
