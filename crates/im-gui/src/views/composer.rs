//! The composer: Enter sends, Shift-Enter makes a new line, Up in an
//! empty composer shows the last sent text. A pasted device link code
//! never goes into the field. A send of another code opens a sheet
//! with the warning first.
use super::{buttons, perform_in, perform_quiet_in, sheet, window_layer};
use crate::bridge::Bridge;
use crate::model::banners::{banners, Banner};
use crate::model::composer::{Composer, PasteResult};
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, App, AppContext, Bounds, ClipboardItem, Context, Entity,
    EventEmitter, InteractiveElement, IntoElement, ParentElement, Pixels,
    Point, Render, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::{
    Enter, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_component::{ActiveTheme, Disableable, FocusableExt, Sizable};
use im_app::action::Action;
use im_app::commands::code_and_note;
use im_app::history::InputHistory;
use im_app::state::AppState;
use im_app::view::ViewId;
use im_core::client::ChatId;
use std::{cell::Cell, collections::HashMap, rc::Rc};
use zeroize::Zeroizing;

/// A code for the "Enter a code" sheet waits in
/// `ComposerView::invitation`.
pub struct InvitationPasted;

pub struct ComposerView {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) input: Entity<TextareaState>,
    phone_input_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) model: Composer,
    histories: HashMap<ChatId, InputHistory>,
    chat: Option<ChatId>,
    /// A code of the message, after "Join this code"; the chat screen
    /// takes it into the "Enter a code" sheet.
    pub(crate) invitation: Option<Zeroizing<String>>,
    read_only: bool,
    /// The last error notice of the state, until the next edit.
    notice: Option<String>,
    seen_notice: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<InvitationPasted> for ComposerView {}

impl ComposerView {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(
                    1,
                    if crate::mobile::is_phone(cx) { 5 } else { 8 },
                )
                .submit_on_enter(!crate::mobile::is_phone(cx))
                .placeholder("Message")
        });
        let subscriptions = vec![
            cx.observe_in(&bridge, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { shift: false, .. }
                        if !crate::mobile::is_phone(cx) =>
                    {
                        this.enter(window, cx)
                    }
                    InputEvent::Change => this.changed(cx),
                    _ => {}
                },
            ),
        ];
        let mut view = Self {
            bridge,
            view,
            input,
            phone_input_bounds: Rc::default(),
            model: Composer::default(),
            histories: HashMap::new(),
            chat: None,
            invitation: None,
            read_only: false,
            notice: None,
            seen_notice: None,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    pub(super) fn contains_phone_input(
        &self,
        point: Point<Pixels>,
    ) -> bool {
        self.phone_input_bounds
            .get()
            .is_some_and(|bounds| bounds.contains(&point))
    }

    // A chat change gives the draft of the new chat, and a done send
    // gives an empty text. Each chat has its own input history.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (update, active, read_only, notice) =
            self.bridge.update(cx, |bridge, _| {
                let state = &mut bridge.session.state;
                let chat = state.active_chat_of(self.view);
                let read_only = chat.is_some_and(|chat| {
                    banners(chat).contains(&Banner::ReadOnly)
                });
                let notice = error_notice(state, self.view);
                let active = state.view_in(self.view).active.clone();
                (
                    state.take_composer_update_of(self.view),
                    active,
                    read_only,
                    notice,
                )
            });
        if active != self.chat {
            let history = std::mem::take(&mut self.model.history);
            if let Some(old) = self.chat.take() {
                self.histories.insert(old, history);
            }
            if let Some(new) = &active {
                let history = self.histories.remove(new);
                self.model.history = history.unwrap_or_default();
            }
            self.chat = active;
            self.model.refused = None;
            self.invitation = None;
        }
        self.read_only = read_only;
        if notice != self.seen_notice {
            self.seen_notice = notice.clone();
            self.notice = notice;
        }
        if let Some(text) = update {
            self.show(text, window, cx);
        }
        cx.notify();
    }

    fn show(
        &mut self,
        text: Zeroizing<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |input, cx| {
            input.set_value(text.as_str(), window, cx);
        });
        self.model.edited(text);
    }

    // The field text is plain memory in the toolkit; the model keeps a
    // zeroized copy, and the state keeps it as the draft.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text();
        let mut copy = Zeroizing::new(String::with_capacity(text.len()));
        for chunk in text.chunks() {
            copy.push_str(chunk);
        }
        self.model.edited(copy.clone());
        self.notice = None;
        perform_quiet_in(
            &self.bridge,
            self.view,
            Action::EditDraft(copy),
            cx,
        );
        cx.notify();
    }

    /// Enter in the field. While the sheet of a code is open, Enter does
    /// nothing: only its "Send" button sends, so that a double Enter or
    /// a key repeat cannot send before the warning shows.
    pub(crate) fn enter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.code_warning(cx).is_some() {
            return;
        }
        self.send(window, cx);
    }

    fn send(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only || self.leave_pending(cx) {
            return;
        }
        // an old notice must not look like the result of this send.
        if let Some(action) = self.model.enter() {
            let action = match action {
                Action::Send(text) if crate::mobile::is_phone(cx) => {
                    Action::PreviewSend(text)
                }
                action => action,
            };
            self.bridge.update(cx, |bridge, _| {
                bridge.session.state.notice = None;
            });
            perform_in(&self.bridge, self.view, action, cx);
            let state = &self.bridge.read(cx).session.state;
            self.notice = error_notice(state, self.view);
        }
        cx.notify();
    }

    fn leave_pending(&self, cx: &App) -> bool {
        self.chat.as_deref().is_some_and(|id| {
            self.bridge.read(cx).session.state.leave_pending(id)
        })
    }

    // Up and Down walk the history only when the model allows it;
    // else the field moves the cursor.
    fn walk(
        &mut self,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let moved =
            if older { self.model.up() } else { self.model.down() };
        if !moved {
            return;
        }
        cx.stop_propagation();
        let text = self.model.text.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(text.as_str(), window, cx);
        });
        perform_quiet_in(
            &self.bridge,
            self.view,
            Action::EditDraft(text),
            cx,
        );
        cx.notify();
    }

    /// True when the paste is done here and the field must not insert
    /// the text.
    fn pasted(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let consumed = match self.model.paste(text) {
            PasteResult::Inserted => false,
            PasteResult::LinkCode => true,
        };
        cx.notify();
        consumed
    }

    /// The warning of a send of a code that waits for a confirm.
    pub(crate) fn code_warning(&self, cx: &App) -> Option<String> {
        let state = &self.bridge.read(cx).session.state;
        let confirm = state.view_in(self.view).code_confirm.as_ref()?;
        Some(confirm.warning.clone())
    }

    /// "Join this code": the code of the message opens "Enter a code";
    /// the text stays in the field.
    pub(crate) fn join_code(&mut self, cx: &mut Context<Self>) {
        let (code, _) = code_and_note(&self.model.text);
        perform_quiet_in(
            &self.bridge,
            self.view,
            Action::CancelCodeSend,
            cx,
        );
        self.invitation = Some(code);
        cx.emit(InvitationPasted);
        cx.notify();
    }

    /// "Cancel": the text stays in the field and nothing goes.
    pub(crate) fn cancel_code(&mut self, cx: &mut Context<Self>) {
        perform_quiet_in(
            &self.bridge,
            self.view,
            Action::CancelCodeSend,
            cx,
        );
        cx.notify();
    }

    fn confirm_sheet(
        &self,
        warning: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let card = sheet("Send a code?", cx)
            .debug_selector(|| "code-confirm-sheet".into())
            .child(div().text_sm().child(warning))
            .child(
                buttons(cx)
                    .child(
                        super::form_button("code-cancel", cx)
                            .debug_selector(|| "code-cancel".into())
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_code(cx)
                            })),
                    )
                    .child(
                        super::form_button("code-join", cx)
                            .debug_selector(|| "code-join".into())
                            .label("Join this code")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.join_code(cx)
                            })),
                    )
                    .child(
                        super::form_button("code-send", cx)
                            .debug_selector(|| "code-send".into())
                            .primary()
                            .label("Send")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.send(window, cx)
                                },
                            )),
                    ),
            );
        window_layer(card, window, cx)
    }
}

pub(crate) fn error_notice(
    state: &AppState,
    view: ViewId,
) -> Option<String> {
    state
        .notice_of(view)
        .filter(|notice| notice.error)
        .map(|notice| notice.text.clone())
}

#[cfg(test)]
mod notice_tests {
    use super::*;
    use crate::model::fixtures::{chat, state};

    #[test]
    fn an_access_error_is_hidden_in_another_chat() {
        let mut state = state(vec![chat("a", "Alpha"), chat("b", "Beta")]);
        state.dispatch(Action::SelectChat("a".into()));
        state
            .dispatch(Action::AnswerAskOf(im_wire::Fixed([99; 32]), true));
        assert!(error_notice(&state, ViewId::MAIN).is_some());
        state.dispatch(Action::SelectChat("b".into()));
        assert_eq!(error_notice(&state, ViewId::MAIN), None);
    }

    #[gpui::test]
    fn a_phone_access_error_can_be_dismissed(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let dir = tempfile::tempdir().unwrap();
        let mut model = state(vec![chat("a", "Alpha")]);
        model.dispatch(Action::SelectChat("a".into()));
        model.apply(im_app::worker::Event::AccessAnswerFailed(
            "a".into(),
            "Could not check the invitation balance; try again",
        ));
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = model;
            bridge
        });
        let source = bridge.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            ComposerView::new(source, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(300.)));
        cx.run_until_parked();
        let dismiss = cx.debug_bounds("dismiss-error").unwrap();
        assert!(dismiss.right() <= gpui::px(390.));
        assert!(dismiss.size.height >= gpui::px(44.));
        cx.simulate_click(dismiss.center(), Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| b
            .session
            .state
            .notice
            .is_none()));
        assert!(cx.debug_bounds("composer-error").is_none());
    }
}

fn paste_handler(
    view: gpui::WeakEntity<ComposerView>,
) -> impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static {
    move |item, _, cx| {
        let Some(text) = item.text() else {
            return false;
        };
        let text = Zeroizing::new(text);
        view.update(cx, |view, cx| view.pasted(&text, cx)).unwrap_or(false)
    }
}

impl Render for ComposerView {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let border = theme.border;
        let phone = crate::mobile::is_phone(cx);
        let keyboard_focus = crate::mobile::focus_visible(window, cx);
        let mut column = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(border);
        if self.read_only {
            self.phone_input_bounds.set(None);
            return column.child(
                div()
                    .p_2()
                    .text_color(muted)
                    .child(Banner::ReadOnly.text()),
            );
        }
        let radius = super::theme::tokens().radius_bubble;
        let field = Textarea::new(&self.input)
            .on_paste(paste_handler(cx.weak_entity()));
        let field = if phone {
            super::phone_input_style(field, cx)
                .bordered(keyboard_focus)
                .border_1()
                .border_color(cx.theme().input)
        } else {
            // the desktop wrapper draws a fixed border around the field.
            field.bordered(false).rounded(radius)
        };
        let input_border = cx.theme().input;
        let input = div()
            .debug_selector(|| "message-input-frame".into())
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                this.walk(true, window, cx)
            }))
            .capture_action(cx.listener(
                |this, _: &MoveDown, window, cx| {
                    this.walk(false, window, cx)
                },
            ))
            // the field passes a plain Enter on; it ends here, so
            // that the key does not come back as a typed line break.
            .on_action(|_: &Enter, _, _| {})
            .when(!phone, |input| {
                input.border_1().border_color(input_border).rounded(radius)
            })
            .when(phone, |input| {
                let place = self.phone_input_bounds.clone();
                input.relative().child(
                    canvas(
                        move |bounds, _, _| place.set(Some(bounds)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(field);
        column = if phone {
            column.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(input))
                    .child(
                        div()
                            .debug_selector(|| "mobile-send".into())
                            .child(
                                super::form_button("mobile-send", cx)
                                    .focus_ring(keyboard_focus)
                                    .primary()
                                    .label("Send")
                                    .disabled(
                                        self.model.text.trim().is_empty()
                                            || self.leave_pending(cx),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.enter(window, cx)
                                        },
                                    )),
                            ),
                    ),
            )
        } else {
            column.child(input)
        };
        let refused = self.model.refused.map(str::to_owned);
        if let Some(text) = refused {
            column = column
                .child(div().text_sm().text_color(danger).child(text));
        } else if let Some(text) = self.notice.clone() {
            let bridge = self.bridge.clone();
            let view = self.view;
            column = column.child(
                div()
                    .debug_selector(|| "composer-error".into())
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(danger)
                            .child(text),
                    )
                    .child(
                        super::form_button("dismiss-error", cx)
                            .small()
                            .debug_selector(|| "dismiss-error".into())
                            .label("Dismiss")
                            .on_click(move |_, _, cx| {
                                perform_in(
                                    &bridge,
                                    view,
                                    Action::DismissNotice,
                                    cx,
                                )
                            }),
                    ),
            );
        }
        if let Some(warning) = self.code_warning(cx) {
            column = column.child(self.confirm_sheet(warning, window, cx));
        }
        column
    }
}
