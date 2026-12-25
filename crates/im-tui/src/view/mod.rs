//! Draws application state. This module holds no application rules.

mod feed;
mod forms;
mod frame;
mod panels;

pub use feed::Feed;
pub use panels::{
    copyable_code, osc52, picker_chats, verify_ready, ChatPicker,
};

use crate::composer::Composer;
use crate::setup::Wizard;
use im_app::completion::Completion;
use im_app::history::InputHistory;
use im_app::state::{AppState, Phase};
use im_core::client::ChatId;
use ratatui::{
    style::{Color, Modifier, Style as CellStyle},
    widgets::{Paragraph, Wrap},
    Frame,
};
use std::collections::HashMap;

pub const MIN_WIDTH: u16 = 40;
pub const MIN_HEIGHT: u16 = 10;

#[derive(Clone, Copy)]
pub struct Style {
    pub color: bool,
}

impl Style {
    fn tint(self, color: Color) -> CellStyle {
        if self.color {
            CellStyle::default().fg(color)
        } else {
            CellStyle::default()
        }
    }

    fn good(self) -> CellStyle {
        self.tint(Color::Green)
    }

    fn warning(self) -> CellStyle {
        self.tint(Color::Yellow).add_modifier(Modifier::BOLD)
    }

    fn error(self) -> CellStyle {
        self.tint(Color::Red).add_modifier(Modifier::BOLD)
    }

    fn accent(self) -> CellStyle {
        self.tint(Color::Cyan)
    }

    fn dim(self) -> CellStyle {
        CellStyle::default().add_modifier(Modifier::DIM)
    }
}

/// How the verification panel shows the code. `h` cycles the views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyView {
    Emoji,
    Words,
    Hex,
}

impl VerifyView {
    pub fn next(self) -> Self {
        match self {
            Self::Emoji => Self::Words,
            Self::Words => Self::Hex,
            Self::Hex => Self::Emoji,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Emoji => "emoji",
            Self::Words => "words",
            Self::Hex => "hex",
        }
    }
}

/// The first view: words on a console that cannot show emoji.
pub fn start_view(term: &str, locale: &str) -> VerifyView {
    let locale = locale.to_ascii_lowercase();
    let utf8 = locale.contains("utf-8") || locale.contains("utf8");
    if term == "linux" || !utf8 {
        VerifyView::Words
    } else {
        VerifyView::Emoji
    }
}

/// The view for this process, from `TERM` and the locale variables.
pub fn start_view_here() -> VerifyView {
    let term = std::env::var("TERM").unwrap_or_default();
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    start_view(&term, &locale)
}

/// State that exists only for this terminal view.
pub struct UiState {
    pub feed: Feed,
    pub composer: Composer,
    pub style: Style,
    pub form: Option<Wizard>,
    pub picker: ChatPicker,
    pub panel_scroll: usize,
    pub verify_view: VerifyView,
    /// The input history of each chat, and of no chat.
    pub histories: HashMap<Option<ChatId>, InputHistory>,
    /// The ID of the selected message, so that new rows cannot move it.
    pub selection: Option<String>,
    /// Delete was pressed once on the selected message.
    pub confirm_delete: bool,
    /// The matches that Tab goes through.
    pub cycle: Option<Cycle>,
}

/// A completion with several matches. It holds until the line changes.
pub struct Cycle {
    pub completion: Completion,
    /// The match in the line; none while the line has the common start.
    pub index: Option<usize>,
    /// The line that Tab made.
    pub line: String,
}

impl UiState {
    pub fn new(color: bool) -> Self {
        Self {
            feed: Feed::default(),
            composer: Composer::default(),
            style: Style { color },
            form: None,
            picker: ChatPicker::default(),
            panel_scroll: 0,
            verify_view: VerifyView::Emoji,
            histories: HashMap::new(),
            selection: None,
            confirm_delete: false,
            cycle: None,
        }
    }
}

pub fn draw(frame: &mut Frame, state: &AppState, ui: &mut UiState) {
    let area = frame.area();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!(
            "Window too small; need {MIN_WIDTH}x{MIN_HEIGHT} or more"
        );
        let paragraph = Paragraph::new(text).wrap(Wrap { trim: true });
        frame.render_widget(paragraph, area);
        return;
    }
    match state.phase {
        Phase::Open => {
            frame::draw_main(frame, area, state, ui);
            panels::draw(frame, area, state, ui);
            if matches!(
                state.view().panel,
                im_app::state::Panel::Enroll
                    | im_app::state::Panel::LinkPassword
                    | im_app::state::Panel::RemovePassword
            ) {
                forms::draw(frame, area, state, ui);
            }
        }
        Phase::Locked { .. } | Phase::NeedsSetup => {
            forms::draw(frame, area, state, ui);
        }
        Phase::Stopped => {}
    }
}
