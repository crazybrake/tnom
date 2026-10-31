//! The event loop. It joins terminal input, the session, and the view.

use crate::clipboard::copy_with_system_tool;
use crate::keys::{map_key, ComposerEdit, KeyContext, LocalEdit, UiEvent};
use crate::setup::Wizard;
use crate::terminal::{restore_terminal, TerminalGuard};
use crate::view::{draw, osc52, picker_chats, verify_ready, UiState};
use anyhow::Result;
use crossterm::event::{self, Event as TermEvent, KeyCode};
use im_app::action::Action;
use im_app::commands::{parse, suggestions, usage, Parsed};
use im_app::session::Session;
use im_app::state::{Notice, Panel, Phase};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io::{stdout, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const POLL: Duration = Duration::from_millis(40);
const NEXT_EVENT: Duration = Duration::from_millis(1);
const MAX_EVENTS_PER_FRAME: usize = 256;
const QUIT_LIMIT: Duration = Duration::from_secs(12);
const SEARCH_PREFIX: &str = "/search ";

pub struct RunOptions {
    pub debug: bool,
    pub color: bool,
    pub password: Option<Zeroizing<String>>,
}

/// Prints only the source location. A panic message can hold user data.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        restore_terminal();
        let location = info.location().map_or_else(
            || "unknown".to_owned(),
            |at| format!("{}:{}", at.file(), at.line()),
        );
        eprintln!("Internal failure at {location}");
    }));
}

// Names only the kind of key, because a typed character is user data.
fn key_kind(code: KeyCode) -> &'static str {
    match code {
        KeyCode::Char(_) => "text",
        KeyCode::Enter => "enter",
        KeyCode::Esc => "escape",
        KeyCode::Tab => "tab",
        KeyCode::Backspace => "backspace",
        _ => "other",
    }
}

struct App {
    session: Session,
    ui: UiState,
    saved_draft: Option<Zeroizing<String>>,
    size: (u16, u16),
    failures: u32,
    quit_at: Option<Instant>,
}

impl App {
    fn context(&self) -> KeyContext {
        let state = &self.session.state;
        KeyContext {
            composer_empty: self.ui.composer.text().is_empty(),
            form: !matches!(state.phase, Phase::Open),
            panel: !matches!(state.panel, Panel::None),
            picker: matches!(state.panel, Panel::Chats { .. }),
            invitation: matches!(state.panel, Panel::Invitation(_)),
            verify: matches!(state.panel, Panel::Verify { .. }),
            search: state.search.is_some(),
        }
    }

    fn notice(&mut self, text: String, error: bool) {
        self.session.state.notice = Some(Notice { text, error });
    }

    fn perform(&mut self, action: Action) {
        if matches!(action, Action::Quit) {
            self.restore_saved_draft();
            self.quit_at.get_or_insert_with(Instant::now);
        }
        self.session.perform(action);
    }

    // Writes the composer text as the draft of the active chat.
    fn composer_changed(&mut self) {
        if self.saved_draft.is_some() {
            return;
        }
        let text = Zeroizing::new(self.ui.composer.text().to_owned());
        self.session.perform(Action::EditDraft(text));
    }

    fn restore_saved_draft(&mut self) {
        if let Some(text) = self.saved_draft.take() {
            self.ui.composer.set(&text);
            self.composer_changed();
        }
    }

    fn submit_composer(&mut self) {
        let parsed = parse(self.ui.composer.text());
        match parsed {
            Parsed::Empty => {}
            Parsed::Text(text) => self.perform(Action::Send(text)),
            Parsed::Run(action) => {
                self.ui.composer.clear();
                self.composer_changed();
                self.perform(action);
                self.restore_saved_draft();
            }
            Parsed::Unknown(name) => {
                let clean = im_app::text::clean_text(&name);
                self.notice(
                    format!("Unknown command /{clean}; text kept"),
                    true,
                );
            }
            Parsed::Usage(spec) => {
                self.notice(format!("Usage: {}", usage(spec)), true);
            }
        }
    }

    fn complete(&mut self) {
        let state = &self.session.state;
        let found = suggestions(
            self.ui.composer.text(),
            state.active.is_some(),
            state.debug.is_some(),
        );
        if let Some(spec) = found.first() {
            let tail = if spec.args.is_empty() { "" } else { " " };
            self.ui.composer.set(&format!("/{}{tail}", spec.name));
            self.composer_changed();
        }
    }

    fn submit_form(&mut self) {
        let Some(form) = self.ui.form.as_mut() else {
            return;
        };
        match form.submit() {
            Ok(Some(action)) => self.perform(action),
            Ok(None) => {}
            Err(message) => self.notice(message.to_owned(), true),
        }
    }

    fn edit_composer(&mut self, edit: ComposerEdit) {
        let width = self.size.0.saturating_sub(5);
        let composer = &mut self.ui.composer;
        let changed = match edit {
            ComposerEdit::Insert(character) => {
                composer.insert_char(character);
                true
            }
            ComposerEdit::Newline => {
                composer.newline();
                true
            }
            ComposerEdit::Backspace => {
                composer.backspace();
                true
            }
            ComposerEdit::DeleteWord => {
                composer.delete_word();
                true
            }
            ComposerEdit::DeleteToStart => {
                composer.delete_to_start();
                true
            }
            ComposerEdit::Clear => {
                composer.clear();
                true
            }
            ComposerEdit::Home => {
                composer.home();
                false
            }
            ComposerEdit::End => {
                composer.end();
                false
            }
            ComposerEdit::Left => {
                composer.left();
                false
            }
            ComposerEdit::Right => {
                composer.right();
                false
            }
            ComposerEdit::Up => {
                composer.up(width);
                false
            }
            ComposerEdit::Down => {
                composer.down(width);
                false
            }
        };
        if changed {
            self.composer_changed();
        }
    }

    fn edit(&mut self, edit: LocalEdit) {
        match edit {
            LocalEdit::Composer(edit) => self.edit_composer(edit),
            LocalEdit::Scroll(rows) => {
                let scroll = &mut self.ui.feed.scroll;
                *scroll = scroll.saturating_add_signed(rows as isize);
            }
            LocalEdit::PanelScroll(rows) => {
                let scroll = &mut self.ui.panel_scroll;
                *scroll = scroll.saturating_add_signed(rows as isize);
            }
            LocalEdit::PickerMove(step) => {
                let picker = &mut self.ui.picker;
                picker.selected =
                    picker.selected.saturating_add_signed(step as isize);
            }
            LocalEdit::PickerFilter(character) => {
                self.ui.picker.filter.push(character);
                self.ui.picker.selected = 0;
            }
            LocalEdit::PickerErase => {
                self.ui.picker.filter.pop();
                self.ui.picker.selected = 0;
            }
            LocalEdit::PickerOpen => {
                let state = &self.session.state;
                let id = picker_chats(state, &self.ui.picker)
                    .get(self.ui.picker.selected)
                    .map(|chat| chat.id.clone());
                if let Some(id) = id {
                    self.perform(Action::SelectChat(id));
                }
            }
            LocalEdit::CopyInvitation => self.copy_invitation(),
            LocalEdit::ConfirmVerify => {
                let (width, height) = self.size;
                if verify_ready(&self.session.state, width, height) {
                    self.perform(Action::ConfirmVerify);
                }
            }
            LocalEdit::FormInsert(character) => {
                if let Some(form) = self.ui.form.as_mut() {
                    form.input.push(character);
                }
            }
            LocalEdit::FormErase => {
                if let Some(form) = self.ui.form.as_mut() {
                    form.input.pop();
                }
            }
            LocalEdit::SubmitForm => self.submit_form(),
            LocalEdit::SubmitComposer => self.submit_composer(),
            LocalEdit::Complete => self.complete(),
            LocalEdit::StartSearch => {
                if self.saved_draft.is_none() {
                    let text =
                        Zeroizing::new(self.ui.composer.text().to_owned());
                    self.saved_draft = Some(text);
                }
                self.ui.composer.set(SEARCH_PREFIX);
            }
        }
    }

    fn copy_invitation(&mut self) {
        let Panel::Invitation(code) = &self.session.state.panel else {
            return;
        };
        if copy_with_system_tool(code) {
            self.notice("Copied to the clipboard".to_owned(), false);
            return;
        }
        // No program can report if a terminal accepted this request.
        let sequence = Zeroizing::new(osc52(code));
        let mut out = stdout();
        let written =
            out.write_all(sequence.as_bytes()).and_then(|()| out.flush());
        match written {
            Ok(()) => self.notice(
                "Asked the terminal to copy. If paste is empty, select \
                 the code with the mouse"
                    .to_owned(),
                false,
            ),
            Err(_) => self.notice("Copy failed".to_owned(), true),
        }
    }

    fn paste(&mut self, text: &str) {
        let state = &self.session.state;
        if !matches!(state.phase, Phase::Open) {
            if let Some(form) = self.ui.form.as_mut() {
                let clean = text.trim_end_matches(['\r', '\n']);
                form.input.push_str(&im_app::text::clean_text(clean));
            }
            return;
        }
        match state.panel {
            Panel::None => {
                self.ui.composer.insert_paste(text);
                self.composer_changed();
            }
            Panel::Chats { .. } => {
                self.ui
                    .picker
                    .filter
                    .push_str(&im_app::text::clean_text(text));
            }
            _ => {}
        }
    }

    fn handle(&mut self, event: TermEvent) {
        match event {
            TermEvent::Key(key) => {
                tracing::trace!(key = key_kind(key.code), "key");
                self.session.state.notice = None;
                match map_key(key, &self.context()) {
                    UiEvent::Action(Action::ClosePanel) => {
                        self.perform(Action::ClosePanel);
                        self.restore_saved_draft();
                    }
                    UiEvent::Action(action) => self.perform(action),
                    UiEvent::Local(edit) => self.edit(edit),
                    UiEvent::None => {}
                }
            }
            TermEvent::Paste(text) => {
                let text = Zeroizing::new(text);
                self.paste(&text);
            }
            _ => {}
        }
    }

    fn handle_all(&mut self) -> Result<()> {
        for _ in 0..MAX_EVENTS_PER_FRAME {
            self.handle(event::read()?);
            // A zero timeout does not return events that are already read.
            if !event::poll(NEXT_EVENT)? {
                break;
            }
        }
        Ok(())
    }

    // Keeps view-local state in step with the application state.
    fn sync(&mut self) -> bool {
        let changed = self.session.tick();
        if let Some(text) = self.session.state.take_composer_update() {
            if self.saved_draft.is_none() {
                self.ui.composer.set(&text);
            } else {
                self.saved_draft = Some(text);
            }
        }
        let state = &self.session.state;
        let failed = state.startup_failures != self.failures;
        self.failures = state.startup_failures;
        match state.phase {
            Phase::Locked { first } => {
                if failed || self.ui.form.is_none() {
                    self.ui.form = Some(Wizard::new(first));
                }
            }
            Phase::NeedsSetup => {
                let complete = self
                    .ui
                    .form
                    .as_ref()
                    .is_some_and(Wizard::is_incomplete);
                if !complete {
                    self.ui.form = Some(Wizard::incomplete());
                }
            }
            Phase::Open | Phase::Stopped => self.ui.form = None,
        }
        if matches!(state.panel, Panel::None) {
            self.ui.panel_scroll = 0;
            self.ui.picker = Default::default();
        }
        self.session.state.at_bottom = self.ui.feed.scroll == 0;
        if matches!(self.session.state.panel, Panel::None) {
            self.session.perform(Action::MarkRead);
        }
        changed
    }

    // A password from a descriptor fills the password steps of the form.
    fn feed_password(&mut self, password: &str) {
        let Some(form) = self.ui.form.as_mut() else {
            return;
        };
        while form.takes_password() {
            form.input.clear();
            form.input.push_str(password);
            match form.submit() {
                Ok(Some(action)) => {
                    self.session.perform(action);
                    return;
                }
                Ok(None) => {}
                Err(message) => {
                    let message = message.to_owned();
                    self.notice(message, true);
                    return;
                }
            }
        }
    }
}

pub fn run(profile: PathBuf, options: RunOptions) -> Result<()> {
    install_panic_hook();
    tracing::info!("start");
    let stop = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(libc::SIGTERM, stop.clone())?;
    signal_hook::flag::register(libc::SIGHUP, stop.clone())?;
    let session = Session::new(profile, options.debug)?;
    let _guard = TerminalGuard::start()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let size = terminal.size()?;
    let mut app = App {
        session,
        ui: UiState::new(options.color),
        saved_draft: None,
        size: (size.width, size.height),
        failures: 0,
        quit_at: None,
    };
    app.sync();
    let mut dirty = true;
    if let Some(password) = &options.password {
        app.feed_password(password);
    }
    while !matches!(app.session.state.phase, Phase::Stopped) {
        if stop.load(Ordering::SeqCst) && app.quit_at.is_none() {
            app.perform(Action::Quit);
        }
        if app.quit_at.is_some_and(|at| at.elapsed() > QUIT_LIMIT) {
            break;
        }
        dirty |= app.sync();
        let area = terminal.size()?;
        dirty |= app.size != (area.width, area.height);
        app.size = (area.width, area.height);
        // A draw writes to the terminal, so draw only after a change.
        if dirty {
            let started = Instant::now();
            terminal.draw(|frame| {
                draw(frame, &app.session.state, &mut app.ui);
            })?;
            tracing::trace!(
                spent_us = started.elapsed().as_micros() as u64,
                "draw"
            );
            dirty = false;
        }
        if event::poll(POLL)? {
            dirty = true;
            app.handle_all()?;
        }
    }
    Ok(())
}
