//! The event loop. It joins terminal input, the session, and the view.

use crate::clipboard::copy_with_system_tool;
use crate::keys::{map_key, ComposerEdit, KeyContext, LocalEdit, UiEvent};
use crate::setup::{SetupPresets, Wizard};
use crate::terminal::{restore_terminal, TerminalGuard};
use crate::view::{
    draw, osc52, picker_chats, verify_ready, Cycle, UiState,
};
use anyhow::{anyhow, Result};
use crossterm::event::{self, Event as TermEvent, KeyCode};
use im_app::action::Action;
use im_app::commands::{is_secret_text, parse, usage, Parsed};
use im_app::completion::completion;
use im_app::recovery;
use im_app::session::Session;
use im_app::state::{Notice, Panel, Phase};
use im_app::worker::Start;
use im_core::client::BackupView;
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
    /// Service values for the setup steps, only in debug mode.
    pub presets: SetupPresets,
    /// The Tor bridges of `--snowflake` or `--bridges`, set before the
    /// profile opens.
    pub bridges: Option<im_core::client::Bridges>,
    /// The backup file of `--restore`.
    pub restore: Option<PathBuf>,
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
    refusals: u32,
    /// A new profile started from a link code: show the check words
    /// when it opens.
    show_link_sas: bool,
    quit_at: Option<Instant>,
    presets: SetupPresets,
    /// The backup view of the last notice, and the last asked request.
    backup: BackupView,
    asked: Option<&'static str>,
    /// The file of `--restore`, until its form gives an action.
    restore: Option<PathBuf>,
}

impl App {
    fn context(&self) -> KeyContext {
        let state = &self.session.state;
        KeyContext {
            composer_empty: self.ui.composer.text().is_empty(),
            form: !state.shows_chats() || state.view().panel.is_form(),
            enroll: state.view().panel.is_form(),
            panel: !matches!(state.view().panel, Panel::None),
            picker: matches!(state.view().panel, Panel::Chats { .. }),
            invitation: crate::view::copyable_code(state).is_some(),
            verify: matches!(state.view().panel, Panel::Verify { .. }),
            search: state.view().search.is_some(),
            search_prompt: self.saved_draft.is_some(),
            command_text: self.ui.composer.is_command_text(),
            selecting: self.ui.selection.is_some(),
        }
    }

    fn end_selection(&mut self) {
        self.ui.selection = None;
        self.ui.confirm_delete = false;
    }

    fn start_selection(&mut self) {
        let last = self
            .session
            .state
            .active_chat()
            .and_then(|chat| {
                chat.messages.iter().rev().find(|m| m.event.is_none())
            })
            .map(|message| message.id.clone());
        match last {
            Some(id) => {
                self.ui.selection = Some(id);
                self.ui.confirm_delete = false;
                self.notice(
                    "↑↓ select · Delete deletes · Esc ends".to_owned(),
                    false,
                );
            }
            None => self.notice("No messages to select".to_owned(), true),
        }
    }

    fn move_selection(&mut self, step: i32) {
        self.ui.confirm_delete = false;
        let Some(chat) = self.session.state.active_chat() else {
            return self.end_selection();
        };
        // A system line cannot be selected, so the steps skip it.
        let messages: Vec<_> =
            chat.messages.iter().filter(|m| m.event.is_none()).collect();
        let Some(last) = messages.len().checked_sub(1) else {
            return self.end_selection();
        };
        let current = self
            .ui
            .selection
            .as_ref()
            .and_then(|id| messages.iter().position(|m| &m.id == id))
            .unwrap_or(last);
        let next = current.saturating_add_signed(step as isize).min(last);
        self.ui.selection = Some(messages[next].id.clone());
    }

    // The first Delete asks, the second deletes. The message is found by
    // its ID, so a change of the list cannot delete another message.
    fn delete_selected(&mut self) {
        let Some(id) = self.ui.selection.clone() else {
            return;
        };
        let found = self
            .session
            .state
            .active_chat()
            .and_then(|chat| chat.messages.iter().find(|m| m.id == id))
            .map(|message| message.can_delete);
        match found {
            None => {
                self.end_selection();
                self.notice("The message is gone".to_owned(), true);
            }
            Some(false) => {
                self.ui.confirm_delete = false;
                self.notice(
                    "You cannot delete this message".to_owned(),
                    true,
                );
            }
            Some(true) if !self.ui.confirm_delete => {
                self.ui.confirm_delete = true;
                self.notice(
                    "Press Delete again to delete; Esc cancels".to_owned(),
                    false,
                );
            }
            Some(true) => {
                self.end_selection();
                self.perform(Action::DeleteMessage(id));
            }
        }
    }

    fn notice(&mut self, text: String, error: bool) {
        self.session.state.notice =
            Some(Notice { text, error, hint: None, in_sheet: false });
    }

    fn perform(&mut self, action: Action) {
        if matches!(action, Action::SelectChat(_) | Action::Open(_)) {
            self.end_selection();
        }
        if matches!(action, Action::Quit) {
            self.restore_saved_draft();
            self.quit_at.get_or_insert_with(Instant::now);
        }
        self.session.perform(action);
        self.apply_composer_update();
    }

    // A later key in one batch must see the composer of the new chat.
    fn apply_composer_update(&mut self) {
        if let Some(text) = self.session.state.take_composer_update() {
            if self.saved_draft.is_none() {
                self.ui.composer.set(&text);
            } else {
                self.saved_draft = Some(text);
            }
        }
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

    // Keeps a sent text or command for Up, but never an invitation code.
    fn remember_input(&mut self) {
        let text = self.ui.composer.text();
        if is_secret_text(text) {
            return;
        }
        let active = self.session.state.view().active.clone();
        let text = Zeroizing::new(text.to_owned());
        self.ui.histories.entry(active).or_default().push(&text);
    }

    fn submit_composer(&mut self) {
        let parsed = parse(self.ui.composer.text());
        if matches!(parsed, Parsed::Text(_) | Parsed::Run(_))
            && self.saved_draft.is_none()
        {
            self.remember_input();
        }
        match parsed {
            Parsed::Empty => {}
            Parsed::Text(_) if self.saved_draft.is_some() => {
                self.notice(
                    "Search takes one line; Esc cancels".to_owned(),
                    true,
                );
            }
            Parsed::Text(text) => self.perform(Action::Send(text)),
            // The first Enter shows what the code names; the text stays
            // for a second Enter.
            Parsed::Run(Action::Join(code, note))
                if self.saved_draft.is_none() =>
            {
                self.perform(Action::JoinAsk(code, note));
                if self.session.state.view().join_confirm.is_none() {
                    self.ui.composer.clear();
                    self.composer_changed();
                }
            }
            Parsed::Run(action) => {
                // The draft returns to its chat before a chat change.
                if self.saved_draft.is_some() {
                    self.restore_saved_draft();
                } else {
                    self.ui.composer.clear();
                    self.composer_changed();
                }
                self.perform(action);
            }
            Parsed::Unknown(name) => {
                let clean = im_app::text::clean_text(&name);
                self.notice(
                    format!("Unknown command /{clean}; text kept"),
                    true,
                );
            }
            Parsed::Refused(reason) => {
                self.ui.composer.clear();
                self.composer_changed();
                self.notice(reason.to_owned(), true);
            }
            Parsed::Usage(spec) => {
                self.notice(format!("Usage: {}", usage(spec)), true);
            }
        }
    }

    // Tab goes through what fits the typed letters, Shift-Tab goes back.
    // A single match gets a space when another argument can follow.
    fn complete(&mut self, back: bool) {
        let text = Zeroizing::new(self.ui.composer.text().to_owned());
        let cycle = self.ui.cycle.take().filter(|c| c.line == *text);
        let (completion, last) = match cycle {
            Some(cycle) => (cycle.completion, Some(cycle.index)),
            None => {
                let state = &self.session.state;
                let Some(found) = completion(&text, state) else {
                    return;
                };
                if let [only] = found.choices.as_slice() {
                    let tail = if only.more { " " } else { "" };
                    let line = format!("{}{tail}", found.line(&text, 0));
                    self.set_line(&line);
                    return;
                }
                let typed = found.typed(&text);
                (found, typed)
            }
        };
        let count = completion.choices.len();
        let index = match (last, back) {
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
            (None, false) => 0,
            (None, true) => count - 1,
        };
        let line = completion.line(&text, index);
        self.set_line(&line);
        self.ui.cycle = Some(Cycle { completion, index, line });
    }

    fn set_line(&mut self, line: &str) {
        self.ui.composer.set(line);
        self.composer_changed();
    }

    fn submit_form(&mut self) {
        let Some(form) = self.ui.form.as_mut() else {
            return;
        };
        match form.submit() {
            Ok(Some(action)) => self.start(action),
            Ok(None) => self.apply_presets(),
            Err(message) => self.notice(message.to_owned(), true),
        }
    }

    // An action of a form; a link start shows its check words later.
    fn start(&mut self, action: Action) {
        self.show_link_sas = matches!(
            action,
            Action::Unlock { setup: Some(Start::Link(_)), .. }
                | Action::Setup(Start::Link(_))
        );
        if !matches!(action, Action::Unlock { .. }) {
            self.restore = None;
        }
        self.perform(action);
        // A refusal at once leaves the form open: it takes input again.
        let refused =
            self.session.state.notice.as_ref().is_some_and(|n| n.error);
        if let (true, Some(form)) = (refused, self.ui.form.as_mut()) {
            form.resume();
        }
    }

    // Fills the service steps of the form from the debug presets.
    fn apply_presets(&mut self) {
        let Some(form) = self.ui.form.as_mut() else {
            return;
        };
        match form.take_presets(&mut self.presets) {
            Ok(Some(action)) => self.start(action),
            Ok(None) => {}
            Err(message) => self.notice(message.to_owned(), true),
        }
    }

    fn edit_composer(&mut self, edit: ComposerEdit) {
        if self.ui.selection.is_some() {
            self.end_selection();
        }
        let width = self.size.0.saturating_sub(5);
        let mut select = false;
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
            ComposerEdit::Delete => {
                composer.delete();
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
            ComposerEdit::DeleteToEnd => {
                composer.delete_to_end();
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
                if composer.up(width) {
                    return;
                }
                let active = self.session.state.view().active.clone();
                let history = self.ui.histories.entry(active).or_default();
                // Past the oldest entry, Up selects messages, also where
                // a terminal does not send Alt-Up.
                match history.older(composer.text()) {
                    Some(text) => {
                        composer.set(&text);
                        true
                    }
                    None => {
                        select = true;
                        false
                    }
                }
            }
            ComposerEdit::Down => {
                if composer.down(width) {
                    return;
                }
                let active = self.session.state.view().active.clone();
                let history = self.ui.histories.entry(active).or_default();
                let Some(text) = history.newer() else {
                    return;
                };
                composer.set(&text);
                true
            }
        };
        if changed {
            self.composer_changed();
        }
        if select {
            self.start_selection();
        }
    }

    fn edit(&mut self, edit: LocalEdit) {
        match edit {
            LocalEdit::Composer(edit) => self.edit_composer(edit),
            LocalEdit::StartSelection => self.start_selection(),
            LocalEdit::SelectionMove(step) => self.move_selection(step),
            LocalEdit::DeleteSelected => self.delete_selected(),
            LocalEdit::EndSelection => self.end_selection(),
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
                let view = self.ui.verify_view;
                if verify_ready(&self.session.state, view, width, height) {
                    self.perform(Action::ConfirmVerify);
                }
            }
            LocalEdit::CycleVerifyView => {
                self.ui.verify_view = self.ui.verify_view.next();
            }
            LocalEdit::Form(edit) => {
                if let Some(form) = self.ui.form.as_mut() {
                    form.edit(edit);
                }
            }
            LocalEdit::SubmitForm => self.submit_form(),
            LocalEdit::SubmitComposer => self.submit_composer(),
            LocalEdit::Complete => self.complete(false),
            LocalEdit::CompleteBack => self.complete(true),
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
        let Some(code) = crate::view::copyable_code(&self.session.state)
        else {
            return;
        };
        let code = Zeroizing::new(code.to_owned());
        if copy_with_system_tool(&code) {
            self.notice("Copied to the clipboard".to_owned(), false);
            return;
        }
        // No program can report if a terminal accepted this request.
        let sequence = Zeroizing::new(osc52(&code));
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
        // An open form takes the paste, also the /enroll form of an open
        // client; the composer must not get a secret.
        if let Some(form) = self.ui.form.as_mut() {
            let clean = text.trim_end_matches(['\r', '\n']);
            form.paste(&im_app::text::clean_text(clean));
            return;
        }
        let state = &self.session.state;
        if !state.shows_chats() {
            return;
        }
        match state.view().panel {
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

    fn finish_with_no_terminal(&mut self) {
        if self.quit_at.is_none() {
            self.perform(Action::Quit);
        }
        let stopped =
            |app: &Self| matches!(app.session.state.phase, Phase::Stopped);
        while !stopped(self)
            && self.quit_at.is_none_or(|at| at.elapsed() <= QUIT_LIMIT)
        {
            self.session.tick();
            std::thread::sleep(POLL);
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

    // Tells of a new backup or its problem, and once in a run what the
    // backups need. A notice that shows now stays.
    fn note_backup(&mut self) {
        let state = &mut self.session.state;
        if state.notice.is_some() || !matches!(state.phase, Phase::Open) {
            return;
        }
        let notice = |text: &str, error, hint| {
            Some(Notice {
                text: text.to_owned(),
                error,
                hint,
                in_sheet: false,
            })
        };
        let (old, new) = (&self.backup, &state.backup);
        if let Some(problem) = new.problem.filter(|_| old != new) {
            if old.problem != new.problem {
                let text = recovery::problem_text(problem);
                state.notice = notice(text, true, Some("/backup"));
            }
        } else if new.written > old.written
            && old.key
            // the shared state said it
            && (old.destroy_old || !new.destroy_old)
        {
            state.notice = notice(recovery::WRITTEN, false, None);
        } else if let Some(text) = recovery::request(new).filter(|text| {
            // the words have a line that stays
            !new.words_needed && self.asked != Some(*text)
        }) {
            self.asked = Some(text);
            let hint = match text {
                recovery::REMIND => "/backup folder PATH",
                recovery::RENEW => "/backup folder PATH or /backup later",
                _ => "/backup key or /backup later",
            };
            state.notice = notice(text, false, Some(hint));
        }
        self.backup = state.backup.clone();
    }

    // Keeps view-local state in step with the application state.
    fn sync(&mut self) -> bool {
        let changed = self.session.tick();
        self.note_backup();
        self.apply_composer_update();
        let state = &self.session.state;
        let failed = state.startup_failures != self.failures;
        self.failures = state.startup_failures;
        let refused = state.action_failures != self.refusals;
        self.refusals = state.action_failures;
        if failed {
            self.show_link_sas = false;
        }
        if self.show_link_sas && matches!(state.phase, Phase::Open) {
            self.show_link_sas = false;
            self.session.perform(Action::ShowDevices);
        }
        if failed || refused {
            if let Some(form) = self.ui.form.as_mut() {
                form.resume();
            }
        }
        self.place_restore();
        let state = &self.session.state;
        match state.phase {
            Phase::Locked { first } => {
                if failed || self.ui.form.is_none() {
                    self.ui.form = Some(
                        Wizard::new(first)
                            .for_restore(self.restore.is_some()),
                    );
                }
            }
            Phase::NeedsSetup => {
                let complete = self
                    .ui
                    .form
                    .as_ref()
                    .is_some_and(Wizard::is_incomplete);
                if !complete {
                    let restore = self
                        .ui
                        .form
                        .as_ref()
                        .is_some_and(Wizard::wants_restore);
                    let chats = !state.snapshot.chats.is_empty();
                    self.ui.form =
                        Some(if let Some(file) = &self.restore {
                            Wizard::restore_from(file.clone())
                        } else if restore {
                            Wizard::restore()
                        } else {
                            Wizard::incomplete().with_chats(chats)
                        });
                }
            }
            Phase::Open if matches!(state.view().panel, Panel::Enroll) => {
                let open =
                    self.ui.form.as_ref().is_some_and(Wizard::is_enroll);
                if !open {
                    self.ui.form = Some(Wizard::enroll());
                }
            }
            Phase::Open
                if matches!(state.view().panel, Panel::RemovePassword) =>
            {
                let open =
                    self.ui.form.as_ref().is_some_and(Wizard::is_remove);
                if !open {
                    self.ui.form = Some(Wizard::remove_password());
                }
            }
            Phase::Open
                if matches!(state.view().panel, Panel::LinkPassword) =>
            {
                let open = self.ui.form.as_ref().is_some_and(|form| {
                    form.is_link() && !form.is_remove()
                });
                if !open {
                    self.ui.form = Some(Wizard::link_password());
                }
            }
            Phase::Open
                if matches!(state.view().panel, Panel::RecoveryKey) =>
            {
                let open =
                    self.ui.form.as_ref().is_some_and(Wizard::is_recovery);
                if let (false, Some(key)) = (open, &state.key_form) {
                    self.ui.form = Some(Wizard::recovery(key));
                }
            }
            Phase::Open
                if matches!(state.view().panel, Panel::OldWords) =>
            {
                let form = self.ui.form.as_ref();
                if !form.is_some_and(Wizard::is_old_words) {
                    self.ui.form = Some(Wizard::old_words());
                }
            }
            Phase::Open | Phase::Reading | Phase::Stopped => {
                if let Panel::KeyLoss(loss) = state.view().panel {
                    let form = self.ui.form.as_ref();
                    if !form.is_some_and(Wizard::is_key_loss) {
                        self.ui.form = Some(Wizard::key_loss(loss));
                    }
                } else {
                    self.ui.form = None;
                }
            }
        }
        if matches!(state.view().panel, Panel::None) {
            self.ui.panel_scroll = 0;
            self.ui.picker = Default::default();
        }
        self.session.state.view_mut().at_bottom = self.ui.feed.scroll == 0;
        if matches!(self.session.state.view().panel, Panel::None) {
            self.session.perform(Action::MarkRead);
        }
        // A new form for the service steps takes the presets at once.
        self.apply_presets();
        changed
    }

    // `--restore` in a profile that opened: old chats of another file
    // give way to the form, and a profile with a server takes no file.
    fn place_restore(&mut self) {
        if self.restore.is_none() {
            return;
        }
        match self.session.state.phase {
            Phase::Reading => {
                self.session.perform(Action::ShowSetup);
                self.session.state.notice = None;
            }
            Phase::Open => {
                self.restore = None;
                self.notice(
                    "Restore works in a new profile only".to_owned(),
                    true,
                );
            }
            _ => {}
        }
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
        self.apply_presets();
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
        ui: UiState {
            verify_view: crate::view::start_view_here(),
            ..UiState::new(options.color)
        },
        saved_draft: None,
        size: (size.width, size.height),
        failures: 0,
        refusals: 0,
        show_link_sas: false,
        quit_at: None,
        presets: options.presets,
        backup: BackupView::default(),
        asked: None,
        restore: options.restore,
    };
    app.sync();
    if let Some(bridges) = options.bridges {
        app.perform(Action::SetBridges(bridges));
    }
    if let Some(password) = &options.password {
        app.feed_password(password);
    }
    if event_loop(&mut app, &mut terminal, &stop).is_err() {
        // The terminal is gone, as after a closed window. Drafts still go
        // to the worker, with no drawing.
        tracing::info!("terminal lost");
        app.finish_with_no_terminal();
    }
    if app.session.worker_lost() {
        return Err(anyhow!("profile worker ended"));
    }
    Ok(())
}

fn event_loop(
    app: &mut App,
    terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    stop: &AtomicBool,
) -> Result<()> {
    let mut dirty = true;
    while !matches!(app.session.state.phase, Phase::Stopped) {
        if stop.load(Ordering::SeqCst) && app.quit_at.is_none() {
            app.perform(Action::Quit);
        }
        if app.quit_at.is_some_and(|at| at.elapsed() > QUIT_LIMIT) {
            break;
        }
        dirty |= app.sync();
        if matches!(app.session.state.phase, Phase::Stopped) {
            break;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use im_app::worker::Event;
    use im_core::client::{ChatView, Setup, Snapshot, Verification};

    fn chat(id: &str, draft: &str) -> ChatView {
        ChatView {
            restored: false,
            saved: false,
            id: id.into(),
            label: id.into(),
            setup: Setup::Ready,
            verification: Verification::Verified,
            verification_code: "1111".into(),
            messages: Vec::new(),
            draft: draft.into(),
            problem: None,
            unread: 0,
            first_unread: None,
            kind: im_core::group::GroupKind::Direct,
            members: Vec::new(),
            title: String::new(),
            role: None,
            requests: Vec::new(),
            request_code: None,
            invites: Vec::new(),
            can_create: true,
            asks: Vec::new(),
            peer_access: None,
            return_waits: Vec::new(),
            returning: None,
            unproved: None,
            rights: im_core::group::Rights(0),
            admin_rights: im_core::group::Rights(0),
            history_differs: false,
            own_name: None,
            gateway: String::new(),
        }
    }

    fn app(root: &tempfile::TempDir) -> App {
        let path = root.path().join("p");
        let mut session = Session::new(path, false).unwrap();
        session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![chat("a", "mine"), chat("b", "bee")],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }));
        let mut app = App {
            session,
            ui: UiState::new(false),
            saved_draft: None,
            size: (80, 24),
            failures: 0,
            refusals: 0,
            show_link_sas: false,
            quit_at: None,
            presets: SetupPresets::default(),
            backup: BackupView::default(),
            asked: None,
            restore: None,
        };
        app.apply_composer_update();
        app
    }

    #[test]
    fn a_chat_change_updates_the_composer_at_once() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        assert_eq!(app.ui.composer.text(), "mine");
        app.perform(Action::SelectChat("b".into()));
        assert_eq!(app.ui.composer.text(), "bee");
        app.edit_composer(ComposerEdit::Insert('x'));
        assert_eq!(app.session.state.draft("b"), "beex");
        assert_eq!(app.session.state.draft("a"), "mine");
    }

    #[test]
    fn enter_on_a_code_asks_and_a_second_enter_sends() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        let code = format!("see tnom:{}", "a".repeat(70));
        app.ui.composer.set(&code);
        app.composer_changed();
        app.submit_composer();
        assert_eq!(app.ui.composer.text(), code);
        assert!(app.session.state.view().code_confirm.is_some());
        app.submit_composer();
        assert!(app.session.state.view().code_confirm.is_none());
        // The line is not kept for Up.
        let active = app.session.state.view().active.clone();
        let history = app.ui.histories.get_mut(&active);
        assert!(history.is_none_or(|h| h.older("").is_none()));
    }

    #[test]
    fn a_join_asks_first_and_a_second_enter_joins() {
        use im_core::group::contact::{ContactCode, GroupAdmission};
        use im_core::group::{GroupKind, InviteKind};
        use im_wire::Fixed;
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        let code = ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: 1,
            kind: GroupKind::Group,
            title: Some("Team".into()),
            admission: Some(GroupAdmission {
                group_id: Fixed([5; 32]),
                kind: InviteKind::Link,
            }),
            right: None,
            note: None,
        }
        .encode()
        .unwrap();
        let line = format!("/join {} met at the club", code.as_str());
        app.ui.composer.set(&line);
        app.composer_changed();
        app.submit_composer();
        assert_eq!(app.ui.composer.text(), line);
        assert!(app.session.state.view().join_confirm.is_some());
        app.submit_composer();
        assert!(app.session.state.view().join_confirm.is_none());
        assert_eq!(app.ui.composer.text(), "");
    }

    #[test]
    fn tab_goes_through_the_matches_of_each_argument() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        let mut press = |line: Option<&str>, back: bool| {
            if let Some(line) = line {
                app.ui.composer.set(line);
            }
            app.edit(if back {
                LocalEdit::CompleteBack
            } else {
                LocalEdit::Complete
            });
            app.ui.composer.text().to_owned()
        };
        // one match: the next argument can follow at once
        assert_eq!(press(Some("/ren"), false), "/rename ");
        assert_eq!(press(Some("/set c"), false), "/set code-warning ");
        assert_eq!(press(None, false), "/set code-warning on");
        assert_eq!(press(None, false), "/set code-warning off");
        assert_eq!(press(None, false), "/set code-warning on");
        assert_eq!(press(None, true), "/set code-warning off");
        // a space ends this argument: Tab goes through the next one
        assert_eq!(press(Some("/access "), false), "/access ask");
        assert_eq!(press(None, false), "/access offer");
        // a full word that other words start with is not the end
        assert_eq!(press(Some("/device"), false), "/devices");
        // Tab starts with the first match, Shift-Tab with the last
        assert_eq!(press(Some("/access a"), false), "/access ask");
        assert_eq!(press(Some("/access a"), true), "/access accept");
        // an edited line starts again
        assert_eq!(press(Some("/access of"), false), "/access offer ");
        // a message stays as it is
        assert_eq!(press(Some("hello"), false), "hello");
    }

    #[test]
    fn the_search_prompt_cannot_send_text() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.edit(LocalEdit::StartSearch);
        app.ui.composer.insert_paste("foo\nbar");
        app.submit_composer();
        let state = &mut app.session.state;
        assert!(state.notice.as_ref().is_some_and(|n| n.error));
        let probe = Action::Send(Zeroizing::new("x".to_owned()));
        assert!(!state.dispatch(probe).is_empty());
        // the sent text leaves the composer at once.
        assert_eq!(state.draft("a"), "");
        assert!(app.saved_draft.is_some());
    }

    #[test]
    fn open_from_the_search_prompt_keeps_each_draft_in_its_chat() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.edit(LocalEdit::StartSearch);
        app.ui.composer.set("/open b");
        app.submit_composer();
        let state = &app.session.state;
        assert_eq!(state.view().active.as_deref(), Some("b"));
        assert_eq!(app.ui.composer.text(), "bee");
        assert_eq!(state.draft("a"), "mine");
        assert_eq!(state.draft("b"), "bee");
        assert!(app.saved_draft.is_none());
    }

    #[test]
    fn a_search_from_the_prompt_restores_the_draft() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.edit(LocalEdit::StartSearch);
        app.ui.composer.set("/search zzz");
        app.submit_composer();
        assert_eq!(app.ui.composer.text(), "mine");
        assert_eq!(app.session.state.draft("a"), "mine");
    }

    #[test]
    fn a_paste_goes_to_the_enroll_form() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.perform(Action::ShowEnroll);
        app.sync();
        let secret = "A".repeat(43);
        app.paste(&format!("{secret}\n"));
        let form = app.ui.form.as_ref().expect("enroll form");
        assert_eq!(form.input.as_str(), secret);
        assert_eq!(app.ui.composer.text(), "mine");
    }

    /// A backup file with one chat, and its words.
    fn backup_file(path: &std::path::Path) -> Zeroizing<String> {
        let key = im_core::backup::RecoveryKey::generate().unwrap();
        let file = std::fs::File::create(path).unwrap();
        let mut writer =
            im_core::backup::Writer::new(file, &key.keys()).unwrap();
        let member = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
        for part in [
            r#"{"manifest":{"made_at":1,"device":"Mac","chats":1}}"#
                .into(),
            format!(
                r#"{{"chat":{{"gid":"b2xk","kind":"direct",
                "label":"Old friend","own":"{member}"}}}}"#
            ),
            r#"{"history":{"gid":"b2xk","entries":[{"id":"m1",
                "outgoing":true,"text":"long ago","timestamp":1,
                "delivery":"PeerReceived"}]}}"#
                .into(),
        ] {
            writer.part(part.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        key.words()
    }

    /// Types a line into the form and lets the worker answer.
    fn type_line(app: &mut App, text: &str, done: impl Fn(&App) -> bool) {
        app.ui.form.as_mut().expect("a form").paste(text);
        app.submit_form();
        for _ in 0..1000 {
            app.sync();
            if done(app) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no answer: {:?}", app.session.state.notice.is_some());
    }

    #[test]
    fn a_new_profile_restores_and_reads_with_no_server() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("old.tnombackup");
        let words = backup_file(&file);
        let mut app = app(&root);
        app.session =
            Session::new(root.path().join("new"), false).unwrap();
        app.sync();
        let title = |app: &App| {
            app.ui.form.as_ref().map(|form| form.title().to_owned())
        };
        let now = |_: &App| true;
        type_line(&mut app, "a long password", now);
        type_line(&mut app, "a long password", now);
        let restores = |app: &App| {
            title(app).as_deref() == Some("Restore from a backup")
        };
        type_line(&mut app, "restore", restores);
        type_line(&mut app, file.to_str().unwrap(), now);
        // a wrong word keeps the form
        let failed = |app: &App| {
            app.session.state.notice.as_ref().is_some_and(|n| n.error)
        };
        type_line(&mut app, "abandon", failed);
        app.session.state.notice = None;
        // it stays, so that the person can mend it
        for _ in "abandon".chars() {
            app.ui.form.as_mut().unwrap().edit(ComposerEdit::Backspace);
        }
        let reading =
            |app: &App| matches!(app.session.state.phase, Phase::Reading);
        type_line(&mut app, &words, reading);
        assert!(app.ui.form.is_none());
        let chat = app.session.state.active_chat().unwrap();
        assert_eq!(chat.label, "Old friend");
        assert_eq!(chat.messages[0].text, "long ago");
        app.perform(Action::ShowSetup);
        app.sync();
        type_line(&mut app, "read", reading);
        app.perform(Action::Quit);
    }

    #[test]
    fn the_restore_option_asks_only_the_password_and_the_words() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("old.tnombackup");
        let words = backup_file(&file);
        let mut app = app(&root);
        let label =
            |app: &App| app.ui.form.as_ref().unwrap().label().to_string();
        let asks = |app: &App| {
            app.ui.form.as_ref().is_some_and(|form| {
                form.label() == "The 24 recovery words:"
            })
        };
        let reading =
            |app: &App| matches!(app.session.state.phase, Phase::Reading);
        let now = |_: &App| true;
        // a new profile, then the same profile with its restored chats
        for first in [true, false] {
            app.session =
                Session::new(root.path().join("new"), false).unwrap();
            app.ui.form = None;
            app.restore = Some(file.clone());
            app.sync();
            if first {
                type_line(&mut app, "a long password", now);
            }
            type_line(&mut app, "a long password", asks);
            for _ in 0..5 {
                std::thread::sleep(POLL);
                app.sync();
            }
            assert_eq!(label(&app), "The 24 recovery words:");
            type_line(&mut app, &words, reading);
            assert!(app.ui.form.is_none());
            app.sync();
            assert!(reading(&app));
            app.perform(Action::Quit);
            while !matches!(app.session.state.phase, Phase::Stopped) {
                std::thread::sleep(POLL);
                app.sync();
            }
        }
    }

    #[test]
    fn a_profile_with_a_server_takes_no_restore() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.session.state.notice = None;
        app.restore = Some(root.path().join("old.tnombackup"));
        app.place_restore();
        let notice = app.session.state.notice.as_ref().unwrap();
        assert_eq!(notice.text, "Restore works in a new profile only");
        assert!(app.restore.is_none());
    }

    #[test]
    fn a_bad_file_or_word_leaves_the_restore_form_open() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("my old.tnombackup");
        let words = backup_file(&file);
        let cut = root.path().join("cut.tnombackup");
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&cut, &bytes[..bytes.len() - 1]).unwrap();
        let mut app = app(&root);
        app.session =
            Session::new(root.path().join("new"), false).unwrap();
        app.sync();
        let now = |_: &App| true;
        type_line(&mut app, "a long password", now);
        type_line(&mut app, "a long password", now);
        type_line(&mut app, "restore", |app| {
            app.ui.form.as_ref().is_some_and(|form| {
                form.title() == "Restore from a backup"
            })
        });
        let label =
            |app: &App| app.ui.form.as_ref().unwrap().label().to_string();
        let failed = |app: &App| {
            app.session.state.notice.as_ref().is_some_and(|n| n.error)
        };
        type_line(&mut app, cut.to_str().unwrap(), now);
        type_line(&mut app, &words, failed);
        assert_eq!(label(&app), "Path of the backup file:");
        app.session.state.notice = None;
        // a file dropped into a terminal has escaped spaces
        let dropped = file.to_str().unwrap().replace(' ', "\\ ");
        type_line(&mut app, &dropped, now);
        assert_eq!(label(&app), "The 24 recovery words:");
        // the words stay, so the person mends only the wrong one
        type_line(&mut app, &format!("{}x", *words), failed);
        let notice = app.session.state.notice.take().unwrap();
        assert_eq!(notice.text, "Word 24 is not in the word list");
        // a word in the middle can be mended too
        let form = app.ui.form.as_mut().unwrap();
        form.edit(ComposerEdit::Backspace);
        form.edit(ComposerEdit::Home);
        form.edit(ComposerEdit::Right);
        form.edit(ComposerEdit::Insert('x'));
        form.edit(ComposerEdit::Backspace);
        type_line(&mut app, "", |app| {
            matches!(app.session.state.phase, Phase::Reading)
        });
        app.perform(Action::Quit);
    }

    #[test]
    fn the_old_words_and_the_loss_have_their_forms() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.session.state.notice = None;
        app.session.state.backup.words_needed = true;
        app.session.state.backup.stale = true;
        app.session.state.backup.offer = true;
        app.session.state.backup.without_root = 2;
        // the request has its own line, so no notice hides it
        app.note_backup();
        assert!(app.session.state.notice.is_none());
        let label = |app: &App| {
            app.ui.form.as_ref().map(|form| form.label().to_string())
        };
        app.perform(Action::StartRecoveryKey);
        app.sync();
        assert_eq!(label(&app).as_deref(), Some("The 24 recovery words:"));
        app.ui.form.as_mut().unwrap().paste("abandon");
        app.submit_form();
        assert!(!app.ui.form.as_ref().unwrap().is_working());
        app.ui.form.as_mut().unwrap().input.clear();
        app.submit_form();
        app.sync();
        let yes = Some("Type yes to make a new key:");
        assert_eq!(label(&app).as_deref(), yes);
        app.ui.form.as_mut().unwrap().paste("yes");
        app.submit_form();
        app.sync();
        assert!(app.ui.form.as_ref().is_some_and(Wizard::is_recovery));
        app.perform(Action::ClosePanel);
        app.sync();
        assert!(app.ui.form.is_none());
        assert!(app.session.state.key_form.is_none());
        app.perform(Action::Quit);
    }

    #[test]
    fn a_backup_request_shows_once_and_a_problem_shows() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.session.state.notice = None;
        app.session.state.backup.offer = true;
        app.note_backup();
        let shown = |app: &App| {
            app.session.state.notice.as_ref().map(|n| n.text.clone())
        };
        assert_eq!(shown(&app).as_deref(), Some(recovery::KEY_OFFER));
        app.session.state.notice = None;
        app.note_backup();
        assert_eq!(shown(&app), None);
        let problem = im_core::client::BackupProblem::NoFolder;
        app.session.state.backup.problem = Some(problem);
        app.note_backup();
        let text = recovery::problem_text(problem);
        assert_eq!(shown(&app).as_deref(), Some(text));
        app.session.state.notice = None;
        app.note_backup();
        assert_eq!(shown(&app), None);
        app.session.state.backup.problem = None;
        app.session.state.backup.key = true;
        app.session.state.backup.offer = false;
        app.note_backup();
        app.session.state.backup.written = Some(7);
        app.note_backup();
        assert_eq!(shown(&app).as_deref(), Some("The backup is written"));
    }

    #[test]
    fn the_word_to_destroy_the_old_files_stays_alone() {
        use im_core::client::BackupView;
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        let state = &mut app.session.state;
        let new = BackupView { key: true, ..Default::default() };
        state.apply(Event::Backup(new.clone()));
        state.notice = None;
        app.note_backup();
        let written =
            BackupView { written: Some(7), destroy_old: true, ..new };
        app.session.state.apply(Event::Backup(written));
        app.note_backup();
        let notice = app.session.state.notice.take().unwrap();
        assert!(notice.text.ends_with(recovery::DESTROY_OLD));
        // no second notice about the same file comes after it
        app.note_backup();
        assert!(app.session.state.notice.is_none());
    }

    #[test]
    fn a_restore_asks_for_a_new_file_and_then_for_a_key() {
        use im_core::client::BackupView;
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        let mut asks = |renew| {
            let state = &mut app.session.state;
            state.notice = None;
            state.apply(Event::Backup(BackupView {
                key: true,
                stale: true,
                offer: true,
                remind: renew,
                renew,
                ..Default::default()
            }));
            app.note_backup();
            let notice = app.session.state.notice.take();
            notice.map(|one| (one.text, one.hint.unwrap()))
        };
        let (text, hint) = asks(true).unwrap();
        assert_eq!(text, recovery::RENEW);
        assert_eq!(hint, "/backup folder PATH or /backup later");
        assert_eq!(asks(true), None, "once in a run");
        // "later" hides the first one only
        assert_eq!(asks(false).unwrap().0, recovery::STALE_OFFER);
    }

    #[test]
    fn a_failed_action_resumes_the_open_form() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.perform(Action::ShowEnroll);
        app.sync();
        let form = app.ui.form.as_mut().expect("enroll form");
        form.input = "A".repeat(43).into();
        assert!(matches!(form.submit(), Ok(Some(_))));
        assert!(form.is_working());
        app.session.state.apply(Event::Failed(false, "refused"));
        app.sync();
        let form = app.ui.form.as_ref().expect("enroll form");
        assert!(!form.is_working());
    }

    #[test]
    fn up_moves_rows_before_history() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.ui.composer.set("sent");
        app.submit_composer();
        app.ui.composer.set("one\ntwo");
        app.edit_composer(ComposerEdit::Up);
        assert_eq!(app.ui.composer.text(), "one\ntwo");
        app.edit_composer(ComposerEdit::Up);
        assert_eq!(app.ui.composer.text(), "sent");
        app.edit_composer(ComposerEdit::Down);
        assert_eq!(app.ui.composer.text(), "one\ntwo");
    }

    #[test]
    fn a_join_code_is_not_recorded() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.ui.composer.set("/join tnom:secretcode");
        app.submit_composer();
        app.ui.composer.clear();
        app.edit_composer(ComposerEdit::Up);
        assert!(!app.ui.composer.text().contains("secretcode"));
    }

    #[test]
    fn each_chat_has_its_own_history() {
        let root = tempfile::tempdir().unwrap();
        let mut app = app(&root);
        app.ui.composer.set("for a");
        app.submit_composer();
        app.perform(Action::SelectChat("b".into()));
        app.ui.composer.clear();
        app.edit_composer(ComposerEdit::Up);
        assert_eq!(app.ui.composer.text(), "");
        app.perform(Action::SelectChat("a".into()));
        app.ui.composer.clear();
        app.edit_composer(ComposerEdit::Up);
        assert_eq!(app.ui.composer.text(), "for a");
    }

    fn text(id: &str, outgoing: bool) -> im_core::client::MessageView {
        im_core::client::MessageView {
            id: id.into(),
            outgoing,
            text: id.into(),
            timestamp: 1,
            delivery: im_core::client::Delivery::PeerReceived,
            sender: None,
            deleted: false,
            can_delete: outgoing,
            event: None,
            sender_own_name: None,
            sender_clash: false,
            sender_id: None,
        }
    }

    fn show(app: &mut App, messages: Vec<im_core::client::MessageView>) {
        let mut first = chat("a", "");
        first.messages = messages;
        app.session.state.apply(Event::Update(
            Snapshot {
                has_self: true,
                has_access: true,
                chats: vec![first, chat("b", "bee")],
                own_label: String::new(),
                server: String::new(),
                gateways: Vec::new(),
                last_chat: None,
                code_warning: true,
                devices: Vec::new(),
                link: None,
                link_sas: None,
                removed: false,
                self_log_closed: false,
                removal_lost: None,
                returning: 0,
                replaced: false,
                guide: None,
                returns: Vec::new(),
                transfers: Vec::new(),
                history: None,
            },
            true,
        ));
    }

    fn empty_app(root: &tempfile::TempDir) -> App {
        let mut app = app(root);
        app.ui.composer.clear();
        app.composer_changed();
        app
    }

    fn event(id: &str) -> im_core::client::MessageView {
        let mut line = text(id, false);
        line.text = String::new();
        line.event = Some(format!("{id} joined"));
        line
    }

    #[test]
    fn selection_skips_events() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(
            &mut app,
            vec![
                text("one", true),
                event("e1"),
                text("two", true),
                event("e2"),
            ],
        );
        app.edit(LocalEdit::StartSelection);
        assert_eq!(app.ui.selection.as_deref(), Some("two"));
        app.edit(LocalEdit::SelectionMove(-1));
        assert_eq!(app.ui.selection.as_deref(), Some("one"));
        app.edit(LocalEdit::SelectionMove(1));
        assert_eq!(app.ui.selection.as_deref(), Some("two"));
        app.edit(LocalEdit::SelectionMove(1));
        assert_eq!(app.ui.selection.as_deref(), Some("two"));
        show(&mut app, vec![event("e3")]);
        app.end_selection();
        app.edit(LocalEdit::StartSelection);
        assert!(app.ui.selection.is_none());
    }

    #[test]
    fn up_with_no_history_starts_selection() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true), text("two", true)]);
        app.edit_composer(ComposerEdit::Up);
        assert_eq!(app.ui.selection.as_deref(), Some("two"));
    }

    #[test]
    fn up_at_the_oldest_entry_starts_selection() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true)]);
        app.ui.composer.set("sent");
        app.submit_composer();
        app.ui.composer.clear();
        app.edit_composer(ComposerEdit::Up);
        assert!(app.ui.selection.is_none());
        app.edit_composer(ComposerEdit::Up);
        // the newest row is the sent text that waits for the worker.
        assert_eq!(app.ui.selection.as_deref(), Some("waiting-0"));
    }

    #[test]
    fn delete_asks_once_then_deletes() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true), text("two", false)]);
        app.edit(LocalEdit::StartSelection);
        app.edit(LocalEdit::DeleteSelected);
        assert!(app
            .session
            .state
            .notice
            .as_ref()
            .is_some_and(|n| n.error));
        assert!(!app.ui.confirm_delete);
        app.edit(LocalEdit::SelectionMove(-1));
        assert_eq!(app.ui.selection.as_deref(), Some("one"));
        app.edit(LocalEdit::DeleteSelected);
        assert!(app.ui.confirm_delete);
        let asked = app.session.state.notice.as_ref().unwrap();
        assert!(asked.text.contains("Delete again"));
        app.edit(LocalEdit::DeleteSelected);
        assert!(!app.ui.confirm_delete);
        assert!(app.ui.selection.is_none());
    }

    #[test]
    fn esc_ends_selection_and_a_letter_goes_to_the_composer() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true)]);
        app.edit(LocalEdit::StartSelection);
        app.edit(LocalEdit::EndSelection);
        assert!(app.ui.selection.is_none());
        app.edit(LocalEdit::StartSelection);
        app.edit(LocalEdit::Composer(ComposerEdit::Insert('x')));
        assert!(app.ui.selection.is_none());
        assert_eq!(app.ui.composer.text(), "x");
    }

    #[test]
    fn selection_follows_the_message_id_when_texts_arrive() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true), text("two", true)]);
        app.edit(LocalEdit::StartSelection);
        app.edit(LocalEdit::SelectionMove(-1));
        show(
            &mut app,
            vec![text("zero", true), text("one", true), text("two", true)],
        );
        assert_eq!(app.ui.selection.as_deref(), Some("one"));
        app.edit(LocalEdit::SelectionMove(-1));
        assert_eq!(app.ui.selection.as_deref(), Some("zero"));
    }

    #[test]
    fn a_deleted_selected_message_cannot_be_deleted_twice() {
        let root = tempfile::tempdir().unwrap();
        let mut app = empty_app(&root);
        show(&mut app, vec![text("one", true)]);
        app.edit(LocalEdit::StartSelection);
        app.edit(LocalEdit::DeleteSelected);
        assert!(app.ui.confirm_delete);
        let mut gone = text("one", true);
        gone.deleted = true;
        gone.can_delete = false;
        show(&mut app, vec![gone]);
        app.edit(LocalEdit::DeleteSelected);
        assert!(!app.ui.confirm_delete);
        assert!(app
            .session
            .state
            .notice
            .as_ref()
            .is_some_and(|n| n.error));
    }
}
