//! Draws application state. This module holds no application rules.

mod feed;
mod forms;
mod frame;
mod panels;

pub use feed::Feed;
pub use panels::{osc52, picker_chats, verify_ready, ChatPicker};

use crate::composer::Composer;
use crate::setup::Wizard;
use im_app::state::{AppState, Phase};
use ratatui::{
    style::{Color, Modifier, Style as CellStyle},
    widgets::{Paragraph, Wrap},
    Frame,
};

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

/// State that exists only for this terminal view.
pub struct UiState {
    pub feed: Feed,
    pub composer: Composer,
    pub style: Style,
    pub form: Option<Wizard>,
    pub picker: ChatPicker,
    pub panel_scroll: usize,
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
        }
        Phase::Locked { .. } | Phase::NeedsSetup => {
            forms::draw(frame, area, state, ui);
        }
        Phase::Stopped => {}
    }
}
