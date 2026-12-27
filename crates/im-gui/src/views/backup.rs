//! The backups: the part of Settings, the bar above the chats, and the
//! sheet with the words of a new recovery key. The words are a secret:
//! they have no copy button, as a clipboard can go to other devices.
use super::limited::{limited, MAX_FIELD};
use super::new_chat::qr_code;
use super::onboarding::Fields;
use super::{buttons, form_button, layer, nothing, perform_in, sheet};
use crate::bridge::Bridge;
use crate::model::backup::{bar, Next};
use crate::model::qr::QrModules;
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity,
    InteractiveElement, IntoElement, ParentElement, PathPromptOptions,
    Render, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::recovery;
use im_app::state::Panel;
use im_app::view::ViewId;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

const COLUMNS: usize = 4;

/// Asks for one file or one folder; `None` after Cancel.
pub(super) async fn choose_path(
    folder: bool,
    cx: &mut gpui::AsyncApp,
) -> Option<PathBuf> {
    let options = PathPromptOptions {
        files: !folder,
        directories: folder,
        multiple: false,
        prompt: None,
    };
    let answer = cx.update(|cx| cx.prompt_for_paths(options));
    answer.await.ok()?.ok()??.pop()
}

pub(super) fn choose_folder(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &mut App,
) {
    let bridge = bridge.clone();
    cx.spawn(async move |cx| {
        if let Some(path) = choose_path(true, cx).await {
            cx.update(|cx| {
                perform_in(&bridge, view, Action::BackupFolder(path), cx)
            });
        }
    })
    .detach();
}

/// The part "Backup" of the Settings window.
pub(super) fn section(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> impl IntoElement {
    let state = &bridge.read(cx).session.state;
    let backup = &state.backup;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |age| age.as_secs());
    let muted = cx.theme().muted_foreground;
    let run = |action: fn() -> Action| {
        let bridge = bridge.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            perform_in(&bridge, view, action(), cx)
        }
    };
    let mut row = buttons(cx);
    if backup.words_needed {
        row = row.child(
            form_button("backup-words", cx)
                .debug_selector(|| "backup-words".into())
                .primary()
                .label(recovery::TYPE_WORDS)
                .on_click(run(|| Action::StartTakeRoots)),
        );
    }
    if state.snapshot.guide.is_some() {
        row = row.child(
            form_button("backup-guide", cx)
                .debug_selector(|| "backup-guide".into())
                .label(recovery::RETURN_GUIDE.title)
                .on_click(run(|| Action::ShowGuide)),
        );
    }
    if backup.key && backup.folder.is_some() {
        row = row.child(
            form_button("backup-now", cx)
                .label("Back up now")
                .on_click(run(|| Action::BackupNow)),
        );
    }
    if backup.key {
        let bridge = bridge.clone();
        row = row.child(
            form_button("backup-folder", cx)
                .debug_selector(|| "backup-folder".into())
                .label("Choose a folder…")
                .on_click(move |_, _, cx| {
                    choose_folder(&bridge, view, cx)
                }),
        );
    }
    // only the main device makes the key
    if backup.primary.is_none() {
        let label = if backup.key {
            "New recovery key…"
        } else {
            "Make a recovery key…"
        };
        row = row.child(
            form_button("backup-key", cx)
                .debug_selector(|| "backup-key".into())
                .label(label)
                .on_click(run(|| Action::StartRecoveryKey)),
        );
    }
    let lines = recovery::page(backup, now)
        .into_iter()
        .map(|line| div().text_sm().text_color(muted).child(line));
    div()
        .debug_selector(|| "backup-section".into())
        .flex()
        .flex_col()
        .gap_1()
        .pt_2()
        .child(
            div().font_weight(gpui::FontWeight::SEMIBOLD).child("Backup"),
        )
        .children(lines)
        .child(row.flex_wrap().pt_1())
}

/// The bar above the chats, when the backups need the person.
pub(super) fn chats_bar(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> Option<AnyElement> {
    let bar = bar(&bridge.read(cx).session.state)?;
    let phone = crate::mobile::is_phone(cx);
    let (go, later) = (bridge.clone(), bridge.clone());
    let mut row = buttons(cx);
    if bar.later {
        row = row.child(
            form_button("backup-later", cx)
                .debug_selector(|| "backup-later".into())
                .ghost()
                .label("Later")
                .on_click(move |_, _, cx| {
                    perform_in(&later, view, Action::BackupLater, cx)
                }),
        );
    }
    row = row.child(
        form_button("backup-next", cx)
            .debug_selector(|| "backup-next".into())
            .label(if phone && bar.next != Next::Setup {
                "Open Settings"
            } else {
                bar.next.label()
            })
            .on_click(move |_, _, cx| match bar.next {
                Next::Setup => {
                    perform_in(&go, view, Action::ShowSetup, cx)
                }
                // the phone does the rest in its Settings
                _ if phone => {
                    go.update(cx, |b, _| b.backup_requested = true);
                    perform_in(&go, view, Action::ShowDevices, cx)
                }
                Next::MakeKey => {
                    perform_in(&go, view, Action::StartRecoveryKey, cx)
                }
                Next::Words => {
                    perform_in(&go, view, Action::StartTakeRoots, cx)
                }
                Next::ChooseFolder => choose_folder(&go, view, cx),
            }),
    );
    let bar = div()
        .debug_selector(|| "backup-bar".into())
        .flex_none()
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .mb_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().text_sm().child(bar.text))
        .child(row);
    Some(bar.into_any_element())
}

/// The words of a new recovery key, then the check of three of them.
pub struct KeySheet {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) input: Entity<InputState>,
    /// The words are on paper: three of them are asked.
    pub(crate) checking: bool,
    qr: Option<Rc<QrModules>>,
    wrong: bool,
    _subscriptions: Vec<Subscription>,
}

impl KeySheet {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            limited(MAX_FIELD, window, cx).placeholder("Three words")
        });
        let subscriptions = vec![
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.check(window, cx)
                    }
                },
            ),
        ];
        Self {
            bridge,
            view,
            input,
            checking: false,
            qr: None,
            wrong: false,
            _subscriptions: subscriptions,
        }
    }

    /// The words of the open sheet, if the panel shows it.
    fn open(&self, cx: &App) -> bool {
        let state = &self.bridge.read(cx).session.state;
        state.key_form.is_some()
            && matches!(state.view_in(self.view).panel, Panel::RecoveryKey)
    }

    pub(crate) fn written(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.checking = true;
        self.qr = None;
        self.input.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn check(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.checking {
            return;
        }
        let words = Fields::take(&self.input, window, cx);
        let action = Action::RecoveryWords(words);
        perform_in(&self.bridge, self.view, action, cx);
        self.wrong = self.open(cx);
        cx.notify();
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open(cx) {
            self.checking = false;
            self.wrong = false;
            self.qr = None;
            if !self.input.read(cx).value().is_empty() {
                Fields::take(&self.input, window, cx);
            }
        } else if !self.checking && self.qr.is_none() {
            let state = &self.bridge.read(cx).session.state;
            self.qr = state
                .key_form
                .as_ref()
                .and_then(|form| QrModules::new(&form.words()))
                .map(Rc::new);
        }
    }

    /// The numbers go down, as a person writes a list.
    fn grid(&self, cx: &App) -> AnyElement {
        let state = &self.bridge.read(cx).session.state;
        let Some(form) = &state.key_form else {
            return nothing().into_any_element();
        };
        let words = form.words();
        let words: Vec<&str> = words.split(' ').collect();
        let columns =
            if crate::mobile::is_phone(cx) { 2 } else { COLUMNS };
        let rows = words.len().div_ceil(columns);
        let muted = cx.theme().muted_foreground;
        let mut grid =
            div().debug_selector(|| "recovery-words".into()).flex();
        for (column, part) in words.chunks(rows).enumerate() {
            let mut list = div().flex_1().flex().flex_col().gap_1();
            for (at, word) in part.iter().enumerate() {
                let number = column * rows + at + 1;
                list = list.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .w(px(20.))
                                .text_right()
                                .text_color(muted)
                                .child(number.to_string()),
                        )
                        .child((*word).to_owned()),
                );
            }
            grid = grid.child(list);
        }
        grid.into_any_element()
    }
}

impl Render for KeySheet {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.sync(window, cx);
        if !self.open(cx) {
            return nothing().into_any_element();
        }
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let (bridge, view) = (self.bridge.clone(), self.view);
        let cancel = form_button("recovery-cancel", cx)
            .label("Cancel")
            .on_click(move |_, _, cx| {
                perform_in(&bridge, view, Action::ClosePanel, cx)
            });
        let mut card = sheet("Recovery key", cx)
            .debug_selector(|| "recovery-sheet".into());
        let next = if self.checking {
            let state = &self.bridge.read(cx).session.state;
            let [a, b, c] = state
                .key_form
                .as_ref()
                .map_or([0; 3], recovery::KeyForm::asked);
            card = card
                .child(format!(
                    "Type the words {a}, {b}, and {c} from your paper."
                ))
                .child(super::form_input(&self.input, cx));
            if self.wrong {
                card = card.child(
                    div()
                        .debug_selector(|| "recovery-wrong".into())
                        .text_sm()
                        .text_color(danger)
                        .child(recovery::WRONG_WORDS),
                );
            }
            form_button("recovery-check", cx).label("Continue").on_click(
                cx.listener(|this, _, window, cx| this.check(window, cx)),
            )
        } else {
            card = card
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(recovery::WRITE_DOWN),
                )
                .child(self.grid(cx))
                .children(self.qr.as_ref().map(|qr| {
                    div().flex().justify_center().child(qr_code(qr, 160.))
                }));
            form_button("recovery-written", cx)
                .label("I wrote them down")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.written(window, cx)
                }))
        };
        let row = buttons(cx).child(cancel).child(next.primary());
        layer(card.child(row), cx).into_any_element()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::model::fixtures::chat;
    use crate::views::shell::Shell;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};
    use im_app::worker::Event;
    use im_core::client::Snapshot;

    pub fn setup(
        cx: &mut TestAppContext,
    ) -> (Entity<Shell>, Entity<Bridge>, &mut VisualTestContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        std::mem::forget(dir);
        bridge.session.state.apply(Event::Ready(Snapshot {
            has_self: true,
            has_access: true,
            chats: vec![chat("a", "Ann")],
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
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (shell, cx) = cx.add_window_view(move |window, cx| {
            Shell::new(shared, ViewId::MAIN, false, window, cx)
        });
        cx.run_until_parked();
        (shell, bridge, cx)
    }

    pub fn change(
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
        f: impl FnOnce(&mut im_app::state::AppState),
    ) {
        bridge.update(cx, |b, cx| {
            f(&mut b.session.state);
            cx.notify();
        });
        cx.run_until_parked();
    }

    pub fn click(cx: &mut VisualTestContext, name: &'static str) {
        let at = cx.debug_bounds(name).expect(name).center();
        cx.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_word_sheet_is_empty_after_it_closes(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = setup(cx);
        let sheet = shell.read_with(cx, |s, _| s.recovery.clone());
        let start = |cx: &mut VisualTestContext| {
            change(&bridge, cx, |state| {
                state.dispatch(Action::StartRecoveryKey);
            });
        };
        start(cx);
        assert!(cx.debug_bounds("recovery-words").is_some());
        assert!(sheet.read_with(cx, |s, _| s.qr.is_some()));
        sheet.update_in(cx, |s, window, cx| s.written(window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("recovery-words").is_none());
        assert!(sheet.read_with(cx, |s, _| s.qr.is_none()));
        cx.simulate_input("one two three");
        sheet.update_in(cx, |s, window, cx| s.check(window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("recovery-wrong").is_some());
        cx.simulate_input("left");
        change(&bridge, cx, |state| {
            state.dispatch(Action::ClosePanel);
        });
        assert!(cx.debug_bounds("recovery-sheet").is_none());
        sheet.read_with(cx, |s, cx| {
            assert!(!s.checking && s.qr.is_none());
            assert!(s.input.read(cx).value().is_empty());
        });
        // the next key starts with its words again
        start(cx);
        assert!(cx.debug_bounds("recovery-words").is_some());
    }

    #[gpui::test]
    fn the_three_words_start_the_key(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = setup(cx);
        let sheet = shell.read_with(cx, |s, _| s.recovery.clone());
        change(&bridge, cx, |state| {
            state.dispatch(Action::StartRecoveryKey);
        });
        sheet.update_in(cx, |s, window, cx| s.written(window, cx));
        let asked = bridge.read_with(cx, |b, _| {
            let form = b.session.state.key_form.as_ref().unwrap();
            let words = form.words();
            let all: Vec<&str> = words.split(' ').collect();
            form.asked().map(|place| all[place - 1]).join(" ")
        });
        cx.simulate_input(&asked);
        sheet.update_in(cx, |s, window, cx| s.check(window, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("recovery-sheet").is_none());
        assert!(bridge.read_with(cx, |b, _| b
            .session
            .state
            .key_form
            .is_none()));
    }

    #[gpui::test]
    fn the_offer_shows_one_time_after_the_first_chat(
        cx: &mut TestAppContext,
    ) {
        let (_, bridge, cx) = setup(cx);
        assert!(cx.debug_bounds("backup-bar").is_none());
        change(&bridge, cx, |state| state.backup.offer = true);
        click(cx, "backup-later");
        let done = bridge.read_with(cx, |b, _| b.performed.clone());
        assert!(done.last().unwrap().contains("BackupLater"), "{done:?}");
        change(&bridge, cx, |state| state.backup.offer = false);
        assert!(cx.debug_bounds("backup-bar").is_none());
        change(&bridge, cx, |state| state.backup.remind = true);
        click(cx, "backup-next");
        assert!(cx.debug_bounds("recovery-sheet").is_some());
    }

    #[gpui::test]
    fn the_backup_line_tells_the_state(cx: &mut TestAppContext) {
        let (_, bridge, cx) = setup(cx);
        change(&bridge, cx, |state| {
            state.view_mut().panel = Panel::Devices;
        });
        assert!(cx.debug_bounds("backup-section").is_some());
        assert!(cx.debug_bounds("backup-key").is_some());
        assert!(cx.debug_bounds("backup-folder").is_none());
        // another own device makes the key
        change(&bridge, cx, |state| {
            state.backup.primary = Some("Mac".into());
        });
        assert!(cx.debug_bounds("backup-key").is_none());
        change(&bridge, cx, |state| state.backup.key = true);
        assert!(cx.debug_bounds("backup-folder").is_some());
    }

    /// The core counts a new chat into `remind`; the phone adds nothing.
    #[gpui::test]
    fn the_phone_reminds_after_a_new_chat(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (_, bridge, cx) = setup(cx);
        change(&bridge, cx, |state| state.backup.key = true);
        assert!(cx.debug_bounds("backup-bar").is_none());
        change(&bridge, cx, |state| state.backup.remind = true);
        let shown = bridge.read_with(cx, |b, _| bar(&b.session.state));
        assert_eq!(shown.unwrap().text, recovery::REMIND);
        click(cx, "backup-next");
        assert!(bridge.read_with(cx, |b, _| b.backup_requested));
        change(&bridge, cx, |state| state.backup.renew = true);
        let shown = bridge.read_with(cx, |b, _| bar(&b.session.state));
        assert_eq!(shown.unwrap().text, recovery::RENEW);
        change(&bridge, cx, |state| {
            state.backup.renew = false;
            state.backup.remind = false;
        });
        assert!(cx.debug_bounds("backup-bar").is_none());
    }
}
