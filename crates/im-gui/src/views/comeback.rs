//! The return into the chats after a restore: the guide, the status line,
//! the form for the old words, and the question before a loss. The texts
//! come from `im_app::recovery`.
use super::limited::{limited, MAX_FIELD};
use super::onboarding::Fields;
use super::{buttons, form_button, layer, nothing, perform_in, sheet};
use crate::bridge::Bridge;
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Div, Entity,
    InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::recovery;
use im_app::state::{Panel, Phase};
use im_app::view::ViewId;

/// How many chats this client comes back to; a press opens the guide.
pub(super) fn status_line(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> Option<AnyElement> {
    let state = &bridge.read(cx).session.state;
    let text = recovery::return_status(&state.snapshot)?;
    let bridge = bridge.clone();
    let line = div().flex_none().px_2().pb_1().child(
        form_button("return-status", cx)
            .debug_selector(|| "return-status".into())
            .ghost()
            .label(text)
            .tooltip(recovery::RETURN_GUIDE.title)
            .on_click(move |_, _, cx| {
                perform_in(&bridge, view, Action::ShowGuide, cx)
            }),
    );
    Some(line.into_any_element())
}

/// The sheets of the panels `ReturnGuide`, `OldWords`, and `KeyLoss`.
pub struct ComebackSheet {
    bridge: Entity<Bridge>,
    view: ViewId,
    /// The old words; they leave the field when the form closes.
    pub(crate) input: Entity<InputState>,
    /// The form of the words is on the screen.
    asks: bool,
    _subscriptions: Vec<Subscription>,
}

impl ComebackSheet {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            limited(MAX_FIELD, window, cx).placeholder("24 words")
        });
        let subscriptions = vec![
            cx.observe_in(&bridge, window, |this, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.send(cx)
                    }
                },
            ),
        ];
        Self {
            bridge,
            view,
            input,
            asks: false,
            _subscriptions: subscriptions,
        }
    }

    // The bridge calls this also when a lock takes the window away.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let asks = matches!(state.phase, Phase::Open)
            && matches!(state.view_in(self.view).panel, Panel::OldWords);
        if asks && !self.asks {
            self.input.update(cx, |field, cx| field.focus(window, cx));
        } else if !asks && !self.input.read(cx).value().is_empty() {
            Fields::take(&self.input, window, cx);
        }
        self.asks = asks;
    }

    /// The words stay in the field: one of them can be wrong.
    fn send(&mut self, cx: &mut Context<Self>) {
        if self.asks {
            let words = Fields::peek(&self.input, cx);
            let action = Action::TakeRoots(words);
            perform_in(&self.bridge, self.view, action, cx);
        }
    }

    fn button(
        &self,
        name: &'static str,
        label: &'static str,
        action: fn() -> Action,
        cx: &App,
    ) -> gpui_component::button::Button {
        let (bridge, view) = (self.bridge.clone(), self.view);
        form_button(name, cx)
            .debug_selector(move || name.into())
            .label(label)
            .on_click(move |_, _, cx| {
                perform_in(&bridge, view, action(), cx)
            })
    }

    fn guide(&self, window: &Window, cx: &App) -> Div {
        let guide = self.bridge.read(cx).session.state.guide();
        let lines = guide.lines.iter().enumerate().map(|(at, line)| {
            div()
                .debug_selector(move || format!("return-guide-line-{at}"))
                .child(*line)
        });
        // the title and the button stay on a small screen
        let height =
            (window.viewport_size().height - px(220.)).max(px(80.));
        let text = div()
            .id("return-guide-text")
            .flex()
            .flex_col()
            .gap_2()
            .text_sm()
            .max_h(height)
            .overflow_y_scroll()
            .children(lines);
        let close = self.button(
            "return-guide-close",
            "Close",
            || Action::ClosePanel,
            cx,
        );
        sheet(guide.title, cx)
            .debug_selector(|| "return-guide".into())
            .child(text)
            .child(buttons(cx).child(close.primary()))
    }

    fn old_words(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.bridge.read(cx).session.state;
        let error = state.roots_error.clone();
        let pending = state.roots_pending;
        let mut card = sheet(recovery::OLD_WORDS_TITLE, cx)
            .debug_selector(|| "old-words-sheet".into())
            .child(div().text_sm().child(recovery::WORDS_NEEDED))
            .child(super::form_input(&self.input, cx));
        if let Some(error) = error {
            card = card.child(
                div()
                    .debug_selector(|| "old-words-error".into())
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error),
            );
        }
        let lost = self.button(
            "old-words-lost",
            recovery::WORDS_LOST,
            || Action::LostWords,
            cx,
        );
        let cancel = self.button(
            "old-words-cancel",
            "Cancel",
            || Action::ClosePanel,
            cx,
        );
        let send = form_button("old-words-send", cx)
            .debug_selector(|| "old-words-send".into())
            .primary()
            .loading(pending)
            .label("Continue")
            .on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        card.child(
            buttons(cx)
                .flex_wrap()
                .child(lost.ghost())
                .child(cancel)
                .child(send),
        )
    }

    fn loss(&self, loss: recovery::Loss, cx: &App) -> Div {
        let no = self.button(
            "key-loss-no",
            "Cancel",
            || Action::ClosePanel,
            cx,
        );
        let yes = self.button(
            "key-loss-yes",
            recovery::LOSE_CHATS,
            || Action::AcceptLoss,
            cx,
        );
        sheet(recovery::OLD_WORDS_TITLE, cx)
            .debug_selector(|| "key-loss-sheet".into())
            .child(div().text_sm().child(recovery::loss_text(loss)))
            .child(buttons(cx).child(no).child(yes.danger()))
    }
}

impl Render for ComebackSheet {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = &self.bridge.read(cx).session.state;
        let card = match state.view_in(self.view).panel {
            Panel::ReturnGuide => self.guide(window, cx),
            Panel::OldWords => self.old_words(cx),
            Panel::KeyLoss(loss) => self.loss(loss, cx),
            _ => return nothing().into_any_element(),
        };
        layer(card, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use crate::model::fixtures::{chat, state};
    use crate::views::backup::tests::{change, click, setup};
    use gpui::TestAppContext;
    use im_app::action::Action;
    use im_app::recovery;
    use im_app::state::Panel;
    use im_app::worker::Event;
    use im_core::client::{ChatView, Problem, ReturnState, Snapshot};

    fn returning(id: &str, how: ReturnState) -> ChatView {
        ChatView {
            restored: true,
            returning: Some(how),
            ..chat(id, "Bob")
        }
    }

    fn restored(chats: Vec<ChatView>, guide: bool) -> Snapshot {
        Snapshot {
            returning: chats.len(),
            guide: Some(guide),
            ..state(chats).snapshot
        }
    }

    #[gpui::test]
    fn the_guide_opens_once_after_a_restore(cx: &mut TestAppContext) {
        let (_, bridge, cx) = setup(cx);
        let back = || vec![returning("a", ReturnState::Waiting)];
        let ready = |guide| Event::Ready(restored(back(), guide));
        change(&bridge, cx, |state| state.apply(ready(true)));
        assert!(cx.debug_bounds("return-guide").is_some());
        assert!(cx.debug_bounds("return-guide-line-7").is_some());
        click(cx, "return-guide-close");
        assert!(cx.debug_bounds("return-guide").is_none());
        // the next start shows only the status, and its press the guide
        change(&bridge, cx, |state| state.apply(ready(false)));
        assert!(cx.debug_bounds("return-guide").is_none());
        click(cx, "return-status");
        assert!(cx.debug_bounds("return-guide").is_some());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("return-guide").is_none());
        // the page of the backups opens it too
        change(&bridge, cx, |state| {
            state.view_mut().panel = Panel::Devices;
        });
        click(cx, "backup-guide");
        assert!(cx.debug_bounds("return-guide").is_some());
    }

    #[gpui::test]
    fn a_file_with_no_keys_shows_one_line(cx: &mut TestAppContext) {
        let (_, bridge, cx) = setup(cx);
        change(&bridge, cx, |state| {
            state.phase = im_app::state::Phase::NeedsSetup;
            let key = im_core::backup::RecoveryKey::generate().unwrap();
            let file = "/backup".into();
            state.dispatch(Action::Restore { file, words: key.words() });
            state.apply(Event::Restored(vec![ChatView {
                restored: true,
                ..chat("a", "Bob")
            }]));
        });
        assert!(cx.debug_bounds("return-guide-line-0").is_some());
        assert!(cx.debug_bounds("return-guide-line-1").is_none());
        // Esc works before the setup of a server too
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("return-guide").is_none());
    }

    #[gpui::test]
    fn a_returning_chat_shows_its_line(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = setup(cx);
        let two = vec![
            returning("a", ReturnState::NeedsInvitation),
            chat("b", "Ann"),
        ];
        let line = recovery::return_line(&two[0]).unwrap();
        change(&bridge, cx, |state| {
            state.apply(Event::Update(restored(two, false), true));
        });
        // the row has no message, so it says why
        let rows = bridge.read_with(cx, |b, _| {
            crate::model::chats::chat_rows(&b.session.state, "")
        });
        let row = rows.iter().find(|row| row.id == "a").unwrap();
        assert_eq!(row.preview, line);
        change(&bridge, cx, |state| {
            state.dispatch(Action::SelectChat("a".into()));
        });
        assert!(cx.debug_bounds("return-line").is_some());
        let read_only = |cx: &mut gpui::VisualTestContext| {
            let composer = shell.read_with(cx, |s, _| s.composer.clone());
            composer.read_with(cx, |c, _| c.read_only)
        };
        assert!(read_only(cx));
        // a row with no history can go
        change(&bridge, cx, |state| {
            let commands =
                state.dispatch(Action::Leave { confirmed: true });
            assert_eq!(commands.len(), 1);
        });
        change(&bridge, cx, |state| {
            state.dispatch(Action::SelectChat("b".into()));
        });
        assert!(cx.debug_bounds("return-line").is_none());
        assert!(!read_only(cx));
    }

    #[gpui::test]
    fn a_replaced_chat_closes_alone(cx: &mut TestAppContext) {
        let (shell, bridge, cx) = setup(cx);
        let gone = ChatView {
            problem: Some(Problem::Replaced),
            ..chat("a", "Bob")
        };
        change(&bridge, cx, |app| {
            app.apply(Event::Update(
                state(vec![gone, chat("b", "Ann")]).snapshot,
                true,
            ));
        });
        for (id, closed) in [("a", true), ("b", false)] {
            change(&bridge, cx, |state| {
                state.dispatch(Action::SelectChat(id.into()));
            });
            let composer = shell.read_with(cx, |s, _| s.composer.clone());
            let shown = composer.read_with(cx, |c, _| c.read_only);
            assert_eq!(shown, closed, "{id}");
        }
    }

    #[gpui::test]
    fn the_words_field_shows_when_roots_are_missing(
        cx: &mut TestAppContext,
    ) {
        let (_, bridge, cx) = setup(cx);
        change(&bridge, cx, |state| {
            state.backup.key = true;
            state.backup.words_needed = true;
        });
        // the request stays until the words come
        assert!(cx.debug_bounds("backup-later").is_none());
        click(cx, "backup-next");
        assert!(cx.debug_bounds("old-words-sheet").is_some());
        cx.simulate_input("private zoo");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("old-words-error").is_some());
        // a wrong word can be made right
        let text = bridge.read_with(cx, |b, _| {
            b.session.state.roots_error.clone().unwrap()
        });
        assert!(!text.contains("private"), "{text}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("old-words-sheet").is_none());
        // the page of the backups and of the devices has it too
        for start in ["backup-words", "backup-key"] {
            change(&bridge, cx, |state| {
                state.view_mut().panel = Panel::Devices;
            });
            click(cx, start);
            assert!(cx.debug_bounds("old-words-sheet").is_some());
            assert!(cx.debug_bounds("old-words-error").is_none());
        }
        let key = im_core::backup::RecoveryKey::generate().unwrap();
        cx.simulate_input(&key.words());
        click(cx, "old-words-send");
        assert!(
            bridge.read_with(cx, |b, _| { b.session.state.roots_pending })
        );
        let done = im_core::client::Roots { chats: 1, kept: 0 };
        change(&bridge, cx, |state| {
            state.apply(Event::RootsTaken(Ok(done)));
        });
        assert!(cx.debug_bounds("old-words-sheet").is_none());
    }

    #[gpui::test]
    fn lost_words_ask_before_a_new_key(cx: &mut TestAppContext) {
        let (_, bridge, cx) = setup(cx);
        change(&bridge, cx, |state| {
            state.backup.key = true;
            state.backup.words_needed = true;
            state.backup.without_root = 2;
            state.dispatch(Action::StartTakeRoots);
        });
        click(cx, "old-words-lost");
        assert!(cx.debug_bounds("key-loss-sheet").is_some());
        let form = |cx: &mut gpui::VisualTestContext| {
            bridge.read_with(cx, |b, _| b.session.state.key_form.is_some())
        };
        assert!(!form(cx));
        click(cx, "key-loss-no");
        assert!(cx.debug_bounds("key-loss-sheet").is_none());
        assert!(!form(cx));
        change(&bridge, cx, |state| {
            state.dispatch(Action::StartTakeRoots);
        });
        click(cx, "old-words-lost");
        click(cx, "key-loss-yes");
        assert!(form(cx));
        assert!(cx.debug_bounds("recovery-words").is_some());
    }
}
