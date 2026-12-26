use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use im_app::action::Action;

const LINE_SCROLL: i32 = 1;
const PAGE_SCROLL: i32 = 10;

pub enum ComposerEdit {
    Insert(char),
    Newline,
    Backspace,
    /// The character after the cursor.
    Delete,
    DeleteWord,
    DeleteToStart,
    DeleteToEnd,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    Clear,
}

pub enum LocalEdit {
    Composer(ComposerEdit),
    Scroll(i32),
    PanelScroll(i32),
    PickerMove(i32),
    PickerFilter(char),
    PickerErase,
    PickerOpen,
    CopyInvitation,
    ConfirmVerify,
    CycleVerifyView,
    Form(ComposerEdit),
    SubmitForm,
    SubmitComposer,
    Complete,
    CompleteBack,
    StartSearch,
    /// Selects the newest message of the active chat.
    StartSelection,
    SelectionMove(i32),
    /// Asks once, then deletes the selected message.
    DeleteSelected,
    EndSelection,
}

pub enum UiEvent {
    Action(Action),
    Local(LocalEdit),
    None,
}

/// What the key map must know about the screen.
#[derive(Default)]
pub struct KeyContext {
    pub composer_empty: bool,
    pub form: bool,
    pub panel: bool,
    pub picker: bool,
    pub invitation: bool,
    pub verify: bool,
    /// The form is a hidden input of a running client: `/enroll` or
    /// `/device link`.
    pub enroll: bool,
    pub search: bool,
    pub search_prompt: bool,
    pub command_text: bool,
    /// A message is selected.
    pub selecting: bool,
}

fn local(edit: LocalEdit) -> UiEvent {
    UiEvent::Local(edit)
}

fn composer(edit: ComposerEdit) -> UiEvent {
    local(LocalEdit::Composer(edit))
}

fn map_form(key: KeyEvent, control: bool, enroll: bool) -> UiEvent {
    // The enrollment and link forms open in a running client, so
    // they only close.
    if enroll
        && (key.code == KeyCode::Esc
            || (control && matches!(key.code, KeyCode::Char('c' | 'd'))))
    {
        return UiEvent::Action(Action::ClosePanel);
    }
    match key.code {
        KeyCode::Char('c' | 'd') if control => {
            UiEvent::Action(Action::Quit)
        }
        KeyCode::Enter => local(LocalEdit::SubmitForm),
        _ => match line_edit(key.code, control) {
            Some(edit) => local(LocalEdit::Form(edit)),
            None => UiEvent::None,
        },
    }
}

/// The keys that edit one line.
fn line_edit(code: KeyCode, control: bool) -> Option<ComposerEdit> {
    Some(match code {
        KeyCode::Char('a') if control => ComposerEdit::Home,
        KeyCode::Char('e') if control => ComposerEdit::End,
        KeyCode::Char('w') if control => ComposerEdit::DeleteWord,
        KeyCode::Char('u') if control => ComposerEdit::DeleteToStart,
        KeyCode::Char('k') if control => ComposerEdit::DeleteToEnd,
        KeyCode::Char(character) if !control => {
            ComposerEdit::Insert(character)
        }
        KeyCode::Backspace => ComposerEdit::Backspace,
        KeyCode::Delete => ComposerEdit::Delete,
        KeyCode::Left => ComposerEdit::Left,
        KeyCode::Right => ComposerEdit::Right,
        KeyCode::Home => ComposerEdit::Home,
        KeyCode::End => ComposerEdit::End,
        _ => return None,
    })
}

fn map_panel(
    key: KeyEvent,
    context: &KeyContext,
    control: bool,
) -> UiEvent {
    match key.code {
        KeyCode::Esc => return UiEvent::Action(Action::ClosePanel),
        KeyCode::Char('c') if control => {
            return UiEvent::Action(Action::ClosePanel);
        }
        _ => {}
    }
    if context.picker {
        return match key.code {
            KeyCode::Up => local(LocalEdit::PickerMove(-1)),
            KeyCode::Down => local(LocalEdit::PickerMove(1)),
            KeyCode::Enter => local(LocalEdit::PickerOpen),
            KeyCode::Backspace => local(LocalEdit::PickerErase),
            KeyCode::Char(character) if !control => {
                local(LocalEdit::PickerFilter(character))
            }
            _ => UiEvent::None,
        };
    }
    match key.code {
        KeyCode::Char('y') if context.invitation && !control => {
            local(LocalEdit::CopyInvitation)
        }
        KeyCode::Enter if context.verify => {
            local(LocalEdit::ConfirmVerify)
        }
        KeyCode::Char('h') if context.verify && !control => {
            local(LocalEdit::CycleVerifyView)
        }
        KeyCode::Up => local(LocalEdit::PanelScroll(-LINE_SCROLL)),
        KeyCode::Down => local(LocalEdit::PanelScroll(LINE_SCROLL)),
        KeyCode::PageUp => local(LocalEdit::PanelScroll(-PAGE_SCROLL)),
        KeyCode::PageDown => local(LocalEdit::PanelScroll(PAGE_SCROLL)),
        _ => UiEvent::None,
    }
}

fn map_control(character: char, context: &KeyContext) -> UiEvent {
    match character {
        'a' => composer(ComposerEdit::Home),
        'e' => composer(ComposerEdit::End),
        'w' => composer(ComposerEdit::DeleteWord),
        'u' => composer(ComposerEdit::DeleteToStart),
        'j' => composer(ComposerEdit::Newline),
        'k' => composer(ComposerEdit::DeleteToEnd),
        'o' => UiEvent::Action(Action::ShowChats),
        'f' => local(LocalEdit::StartSearch),
        'c' if context.composer_empty => UiEvent::Action(Action::Quit),
        'c' => composer(ComposerEdit::Clear),
        'd' if context.composer_empty => UiEvent::Action(Action::Quit),
        _ => UiEvent::None,
    }
}

pub fn map_key(key: KeyEvent, context: &KeyContext) -> UiEvent {
    if key.kind == KeyEventKind::Release {
        return UiEvent::None;
    }
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    if control && key.code == KeyCode::Char('q') {
        return UiEvent::Action(Action::Quit);
    }
    if context.form {
        return map_form(key, control, context.enroll);
    }
    if context.panel {
        return map_panel(key, context, control);
    }
    if key.code == KeyCode::Up && key.modifiers.contains(KeyModifiers::ALT)
    {
        return local(LocalEdit::StartSelection);
    }
    // A printable key ends a selection and goes to the composer.
    if context.selecting {
        match key.code {
            KeyCode::Up => return local(LocalEdit::SelectionMove(-1)),
            KeyCode::Down => return local(LocalEdit::SelectionMove(1)),
            KeyCode::Delete => return local(LocalEdit::DeleteSelected),
            KeyCode::Esc => return local(LocalEdit::EndSelection),
            _ => {}
        }
    }
    // Enter in a search moves to a match, so that it cannot send a draft.
    if context.search && !context.search_prompt && !context.command_text {
        match key.code {
            KeyCode::Enter | KeyCode::Down => {
                return UiEvent::Action(Action::SearchNext);
            }
            KeyCode::Up => {
                return UiEvent::Action(Action::SearchPrevious);
            }
            _ => {}
        }
    }
    let shift_or_alt =
        key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
    match key.code {
        KeyCode::Char(character) if control => {
            map_control(character, context)
        }
        KeyCode::Char(character) => {
            composer(ComposerEdit::Insert(character))
        }
        KeyCode::Enter if shift_or_alt => composer(ComposerEdit::Newline),
        KeyCode::Enter => local(LocalEdit::SubmitComposer),
        // Some terminals send Shift-Tab as a Tab with a modifier.
        KeyCode::BackTab => local(LocalEdit::CompleteBack),
        KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
            local(LocalEdit::CompleteBack)
        }
        KeyCode::Tab => local(LocalEdit::Complete),
        KeyCode::Backspace => composer(ComposerEdit::Backspace),
        KeyCode::Delete => composer(ComposerEdit::Delete),
        KeyCode::Left => composer(ComposerEdit::Left),
        KeyCode::Right => composer(ComposerEdit::Right),
        KeyCode::Up => composer(ComposerEdit::Up),
        KeyCode::Down => composer(ComposerEdit::Down),
        KeyCode::Home => composer(ComposerEdit::Home),
        KeyCode::End => composer(ComposerEdit::End),
        KeyCode::PageUp => local(LocalEdit::Scroll(PAGE_SCROLL)),
        KeyCode::PageDown => local(LocalEdit::Scroll(-PAGE_SCROLL)),
        KeyCode::Esc => UiEvent::Action(Action::ClosePanel),
        _ => UiEvent::None,
    }
}
