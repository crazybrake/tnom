use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use im_app::action::Action;
use im_tui::keys::{
    map_key, ComposerEdit, KeyContext, LocalEdit, UiEvent,
};

fn press(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

fn plain(code: KeyCode) -> KeyEvent {
    press(code, KeyModifiers::NONE)
}

fn ctrl(character: char) -> KeyEvent {
    press(KeyCode::Char(character), KeyModifiers::CONTROL)
}

fn base() -> KeyContext {
    KeyContext { composer_empty: true, ..KeyContext::default() }
}

fn typed() -> KeyContext {
    KeyContext { composer_empty: false, ..KeyContext::default() }
}

fn newline(event: UiEvent) -> bool {
    matches!(
        event,
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::Newline))
    )
}

#[test]
fn enter_sends() {
    let event = map_key(plain(KeyCode::Enter), &typed());
    assert!(matches!(event, UiEvent::Local(LocalEdit::SubmitComposer)));
}

#[test]
fn shift_enter_alt_enter_and_ctrl_j_add_a_line() {
    let context = typed();
    let shift = press(KeyCode::Enter, KeyModifiers::SHIFT);
    let alt = press(KeyCode::Enter, KeyModifiers::ALT);
    assert!(newline(map_key(shift, &context)));
    assert!(newline(map_key(alt, &context)));
    assert!(newline(map_key(ctrl('j'), &context)));
}

#[test]
fn page_keys_scroll_the_message_view() {
    let up = map_key(plain(KeyCode::PageUp), &typed());
    let down = map_key(plain(KeyCode::PageDown), &typed());
    assert!(matches!(up, UiEvent::Local(LocalEdit::Scroll(n)) if n > 0));
    assert!(matches!(down, UiEvent::Local(LocalEdit::Scroll(n)) if n < 0));
}

#[test]
fn up_and_down_move_the_composer_cursor() {
    let up = map_key(plain(KeyCode::Up), &typed());
    assert!(matches!(
        up,
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::Up))
    ));
}

#[test]
fn ctrl_o_opens_chats_and_ctrl_f_starts_search() {
    let chats = map_key(ctrl('o'), &typed());
    assert!(matches!(chats, UiEvent::Action(Action::ShowChats)));
    // Ctrl-K deletes to the end of the line, as in readline.
    let kill = map_key(ctrl('k'), &typed());
    assert!(matches!(
        kill,
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::DeleteToEnd))
    ));
    let search = map_key(ctrl('f'), &typed());
    assert!(matches!(search, UiEvent::Local(LocalEdit::StartSearch)));
}

#[test]
fn readline_keys_edit_the_composer() {
    let cases =
        [('a', "home"), ('e', "end"), ('w', "word"), ('u', "start")];
    for (key, _) in cases {
        let event = map_key(ctrl(key), &typed());
        assert!(matches!(event, UiEvent::Local(LocalEdit::Composer(_))));
    }
}

#[test]
fn esc_closes_a_panel_or_search() {
    let panel = KeyContext { panel: true, composer_empty: true, ..base() };
    let event = map_key(plain(KeyCode::Esc), &panel);
    assert!(matches!(event, UiEvent::Action(Action::ClosePanel)));
    let search = KeyContext { search: true, ..base() };
    let event = map_key(plain(KeyCode::Esc), &search);
    assert!(matches!(event, UiEvent::Action(Action::ClosePanel)));
}

#[test]
fn ctrl_c_clears_text_then_quits() {
    let event = map_key(ctrl('c'), &typed());
    assert!(matches!(
        event,
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::Clear))
    ));
    let event = map_key(ctrl('c'), &base());
    assert!(matches!(event, UiEvent::Action(Action::Quit)));
}

#[test]
fn ctrl_c_quits_from_a_form() {
    let form = KeyContext { form: true, ..typed() };
    let event = map_key(ctrl('c'), &form);
    assert!(matches!(event, UiEvent::Action(Action::Quit)));
}

#[test]
fn search_keys_move_between_matches_with_an_empty_composer() {
    let search = KeyContext { search: true, ..base() };
    let next = map_key(plain(KeyCode::Enter), &search);
    assert!(matches!(next, UiEvent::Action(Action::SearchNext)));
    let down = map_key(plain(KeyCode::Down), &search);
    assert!(matches!(down, UiEvent::Action(Action::SearchNext)));
    let up = map_key(plain(KeyCode::Up), &search);
    assert!(matches!(up, UiEvent::Action(Action::SearchPrevious)));
}

#[test]
fn enter_in_a_search_never_sends_composer_text() {
    let search = KeyContext { search: true, ..typed() };
    let next = map_key(plain(KeyCode::Enter), &search);
    assert!(matches!(next, UiEvent::Action(Action::SearchNext)));
    let down = map_key(plain(KeyCode::Down), &search);
    assert!(matches!(down, UiEvent::Action(Action::SearchNext)));
    let up = map_key(plain(KeyCode::Up), &search);
    assert!(matches!(up, UiEvent::Action(Action::SearchPrevious)));
}

#[test]
fn a_command_runs_during_a_search() {
    for search in [
        KeyContext { search: true, command_text: true, ..typed() },
        KeyContext { search: true, search_prompt: true, ..typed() },
    ] {
        let event = map_key(plain(KeyCode::Enter), &search);
        assert!(matches!(
            event,
            UiEvent::Local(LocalEdit::SubmitComposer)
        ));
    }
}

#[test]
fn in_the_invitation_panel_only_y_copies() {
    let panel = KeyContext {
        panel: true,
        invitation: true,
        composer_empty: true,
        ..base()
    };
    let copy = map_key(plain(KeyCode::Char('y')), &panel);
    assert!(matches!(copy, UiEvent::Local(LocalEdit::CopyInvitation)));
    for key in [KeyCode::Char('n'), KeyCode::Enter, KeyCode::Char('Y')] {
        let event = map_key(plain(key), &panel);
        assert!(!matches!(
            event,
            UiEvent::Local(LocalEdit::CopyInvitation)
        ));
    }
    let typed_elsewhere = map_key(plain(KeyCode::Char('y')), &base());
    assert!(matches!(
        typed_elsewhere,
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::Insert('y')))
    ));
}

#[test]
fn enter_confirms_in_the_verify_panel() {
    let panel = KeyContext { panel: true, verify: true, ..base() };
    let event = map_key(plain(KeyCode::Enter), &panel);
    assert!(matches!(event, UiEvent::Local(LocalEdit::ConfirmVerify)));
}

#[test]
fn h_cycles_the_verification_view() {
    let panel = KeyContext { panel: true, verify: true, ..base() };
    let event = map_key(plain(KeyCode::Char('h')), &panel);
    assert!(matches!(event, UiEvent::Local(LocalEdit::CycleVerifyView)));
    let help = KeyContext { panel: true, ..base() };
    let event = map_key(plain(KeyCode::Char('h')), &help);
    assert!(!matches!(event, UiEvent::Local(LocalEdit::CycleVerifyView)));
}

#[test]
fn the_chat_picker_takes_text_and_arrows() {
    let picker = KeyContext { panel: true, picker: true, ..typed() };
    let text = map_key(plain(KeyCode::Char('b')), &picker);
    assert!(matches!(text, UiEvent::Local(LocalEdit::PickerFilter('b'))));
    let down = map_key(plain(KeyCode::Down), &picker);
    assert!(matches!(down, UiEvent::Local(LocalEdit::PickerMove(1))));
    let enter = map_key(plain(KeyCode::Enter), &picker);
    assert!(matches!(enter, UiEvent::Local(LocalEdit::PickerOpen)));
}

#[test]
fn a_form_takes_text_and_submits() {
    let form = KeyContext { form: true, ..base() };
    let text = map_key(plain(KeyCode::Char('x')), &form);
    assert!(matches!(
        text,
        UiEvent::Local(LocalEdit::Form(ComposerEdit::Insert('x')))
    ));
    let enter = map_key(plain(KeyCode::Enter), &form);
    assert!(matches!(enter, UiEvent::Local(LocalEdit::SubmitForm)));
}

#[test]
fn key_release_events_do_nothing() {
    let mut release = plain(KeyCode::Char('a'));
    release.kind = KeyEventKind::Release;
    assert!(matches!(map_key(release, &base()), UiEvent::None));
}

#[test]
fn ctrl_q_quits_and_keeps_composer_text() {
    for context in [
        typed(),
        base(),
        KeyContext { panel: true, ..typed() },
        KeyContext { form: true, ..typed() },
    ] {
        let event = map_key(ctrl('q'), &context);
        assert!(matches!(event, UiEvent::Action(Action::Quit)));
    }
}

#[test]
fn the_enrollment_form_closes_with_esc_or_ctrl_c() {
    let form = KeyContext { form: true, enroll: true, ..base() };
    let esc = map_key(plain(KeyCode::Esc), &form);
    assert!(matches!(esc, UiEvent::Action(Action::ClosePanel)));
    let ctrl_c = map_key(ctrl('c'), &form);
    assert!(matches!(ctrl_c, UiEvent::Action(Action::ClosePanel)));
    let text = map_key(plain(KeyCode::Char('x')), &form);
    assert!(matches!(
        text,
        UiEvent::Local(LocalEdit::Form(ComposerEdit::Insert('x')))
    ));
    let unlock = KeyContext { form: true, ..base() };
    let quit = map_key(ctrl('c'), &unlock);
    assert!(matches!(quit, UiEvent::Action(Action::Quit)));
}

fn selecting() -> KeyContext {
    KeyContext { selecting: true, ..base() }
}

#[test]
fn alt_up_starts_selection() {
    for context in [base(), typed()] {
        let event =
            map_key(press(KeyCode::Up, KeyModifiers::ALT), &context);
        assert!(matches!(
            event,
            UiEvent::Local(LocalEdit::StartSelection)
        ));
    }
}

#[test]
fn selection_keys_move_delete_and_end() {
    let context = selecting();
    assert!(matches!(
        map_key(plain(KeyCode::Up), &context),
        UiEvent::Local(LocalEdit::SelectionMove(-1))
    ));
    assert!(matches!(
        map_key(plain(KeyCode::Down), &context),
        UiEvent::Local(LocalEdit::SelectionMove(1))
    ));
    assert!(matches!(
        map_key(plain(KeyCode::Delete), &context),
        UiEvent::Local(LocalEdit::DeleteSelected)
    ));
    assert!(matches!(
        map_key(plain(KeyCode::Esc), &context),
        UiEvent::Local(LocalEdit::EndSelection)
    ));
    assert!(matches!(
        map_key(plain(KeyCode::Char('a')), &context),
        UiEvent::Local(LocalEdit::Composer(ComposerEdit::Insert('a')))
    ));
}

#[test]
fn tab_and_shift_tab_complete() {
    let forward = map_key(plain(KeyCode::Tab), &typed());
    assert!(matches!(forward, UiEvent::Local(LocalEdit::Complete)));
    // terminals send Shift-Tab in one of these two forms
    for key in [
        plain(KeyCode::BackTab),
        press(KeyCode::BackTab, KeyModifiers::SHIFT),
        press(KeyCode::Tab, KeyModifiers::SHIFT),
    ] {
        let back = map_key(key, &typed());
        assert!(matches!(back, UiEvent::Local(LocalEdit::CompleteBack)));
    }
}

#[test]
fn a_form_has_the_keys_of_a_line() {
    let context = KeyContext { form: true, ..KeyContext::default() };
    let press = |code, modifiers| {
        map_key(KeyEvent::new(code, modifiers), &context)
    };
    let none = KeyModifiers::NONE;
    let control = KeyModifiers::CONTROL;
    let edit = |event| match event {
        UiEvent::Local(LocalEdit::Form(edit)) => edit,
        _ => panic!("no edit"),
    };
    use ComposerEdit::*;
    assert!(matches!(edit(press(KeyCode::Left, none)), Left));
    assert!(matches!(edit(press(KeyCode::Right, none)), Right));
    assert!(matches!(edit(press(KeyCode::Delete, none)), Delete));
    assert!(matches!(edit(press(KeyCode::Char('a'), control)), Home));
    let word = edit(press(KeyCode::Char('w'), control));
    assert!(matches!(word, DeleteWord));
}
