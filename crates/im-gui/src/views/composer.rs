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

/// One event of the native input field of the phone, for
/// `Root::phone_composer_event`: an edit of the text, a command (1 send,
/// 2 the end of a composition, 3 a check of pasted text, 4 focus, 5
/// height, 6 and 7 the input history), the height, and the focus.
#[derive(Clone, Copy, Debug)]
pub struct NativeComposerEvent<'a> {
    pub token: u64,
    pub revision: u64,
    pub sequence: u64,
    pub text: &'a str,
    pub command: u32,
    pub height: f32,
    pub focused: bool,
}

pub struct NativeComposerSnapshot {
    pub token: u64,
    pub revision: u64,
    pub sequence: u64,
    pub focus_request: u64,
    pub dismiss_request: u64,
    pub send_request: u64,
    pub bounds: Bounds<Pixels>,
    pub send_bounds: Option<Bounds<Pixels>>,
    pub send_enabled: bool,
    pub text: Zeroizing<String>,
    pub length: usize,
    pub font_size: f32,
    pub foreground: gpui::Rgba,
    pub background: gpui::Rgba,
    pub border: gpui::Rgba,
    pub accent: gpui::Rgba,
    pub focused: bool,
    pub keyboard_focus: bool,
    pub history: bool,
}

pub struct ComposerView {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) input: Entity<TextareaState>,
    phone_input_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    phone_send_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub(crate) model: Composer,
    histories: HashMap<ChatId, InputHistory>,
    chat: Option<ChatId>,
    /// A code of the message, after "Join this code"; the chat screen
    /// takes it into the "Enter a code" sheet.
    pub(crate) invitation: Option<Zeroizing<String>>,
    pub(super) read_only: bool,
    pub(crate) native: crate::model::native_input::NativeDocument,
    native_sent: Option<u64>,
    /// A sheet covers the field: `Shell::guard_composer` keeps it.
    pub(super) behind_sheet: bool,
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
                    InputEvent::Change
                        if !crate::mobile::native_composer(cx) =>
                    {
                        this.changed(cx)
                    }
                    _ => {}
                },
            ),
        ];
        let mut view = Self {
            bridge,
            view,
            input,
            phone_input_bounds: Rc::default(),
            phone_send_bounds: Rc::default(),
            model: Composer::default(),
            histories: HashMap::new(),
            chat: None,
            invitation: None,
            read_only: false,
            native: Default::default(),
            native_sent: None,
            behind_sheet: false,
            notice: None,
            seen_notice: None,
            _subscriptions: subscriptions,
        };
        view.sync(window, cx);
        view
    }

    pub(crate) fn native_snapshot(
        &self,
        window: &Window,
        cx: &App,
        include_text: bool,
    ) -> Option<NativeComposerSnapshot> {
        if !crate::mobile::native_composer(cx)
            || self.read_only
            || self.chat.is_none()
        {
            return None;
        }
        let bounds = self.phone_input_bounds.get()?;
        let theme = cx.theme();
        Some(NativeComposerSnapshot {
            token: self.native.token,
            revision: self.native.revision,
            sequence: self.native.sequence,
            focus_request: self.native.focus_request,
            dismiss_request: self.native.dismiss_request,
            send_request: self.native.send_request,
            bounds,
            send_bounds: self
                .phone_send_bounds
                .get()
                .filter(|_| !self.model.text.trim().is_empty()),
            send_enabled: !self.leave_pending(cx)
                && !self.model.text.trim().is_empty(),
            text: if include_text {
                self.model.text.clone()
            } else {
                Zeroizing::new(String::new())
            },
            length: self.model.text.len(),
            font_size: super::theme::text_tokens(cx).text_body.into(),
            foreground: theme.foreground.into(),
            background: theme.background.into(),
            border: theme.input.into(),
            accent: theme.primary.into(),
            focused: self.native.focused,
            keyboard_focus: crate::mobile::focus_visible(window, cx),
            history: self.model.walking_history(),
        })
    }

    pub(crate) fn native_event(
        &mut self,
        event: NativeComposerEvent<'_>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let NativeComposerEvent {
            token,
            revision,
            sequence,
            text,
            command,
            height,
            focused,
        } = event;
        if token != self.native.token || revision != self.native.revision {
            return false;
        }
        if command == 4 && !focused {
            self.native.focused = false;
            cx.notify();
            return true;
        }
        if self.chat.is_none() || (self.read_only && command != 2) {
            return false;
        }
        if command == 3 {
            let reason = im_app::commands::secret_kind(text)
                .and_then(im_app::commands::never_sent);
            if reason.is_some() {
                self.model.refused = reason;
                cx.notify();
                return false;
            }
            return true;
        }
        if command == 4 {
            self.native.focused = focused;
            if focused {
                gpui::Focusable::focus_handle(&self.input, cx)
                    .focus(window, cx);
            }
        } else if command == 5 {
            if height.is_finite()
                && (self.native.height - height).abs() > 0.5
            {
                self.native.height = height.clamp(44., 800.);
                cx.notify();
            }
            return true;
        } else if command == 6 || command == 7 {
            self.walk(command == 6, window, cx);
            return true;
        } else {
            if !self.native.edit(token, revision, sequence) {
                return false;
            }
            self.model.edited(Zeroizing::new(text.to_owned()));
            if self.read_only {
                self.input.update(cx, |input, cx| {
                    input.set_value(text, window, cx);
                });
            }
            self.notice = None;
            perform_quiet_in(
                &self.bridge,
                self.view,
                Action::EditDraft(self.model.text.clone()),
                cx,
            );
            if command == 1 && self.code_warning(cx).is_none() {
                self.send_ready(window, cx);
            }
        }
        cx.notify();
        true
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
            self.native.reset();
            self.native_sent = None;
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
        let became_read_only = read_only && !self.read_only;
        self.read_only = read_only;
        if became_read_only && crate::mobile::native_composer(cx) {
            self.input.update(cx, |input, cx| {
                input.set_value(self.model.text.as_str(), window, cx);
            });
        }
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
        if crate::mobile::native_composer(cx) {
            if text.is_empty() && self.native_sent.is_some() {
                let sequence = self.native_sent.take().unwrap();
                if !self.native.replace_if_current(sequence) {
                    perform_quiet_in(
                        &self.bridge,
                        self.view,
                        Action::EditDraft(self.model.text.clone()),
                        cx,
                    );
                    return;
                }
            } else if text != self.model.text {
                self.native.replace();
            }
        }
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
        if self.behind_sheet
            || self.read_only
            || self.leave_pending(cx)
            || self.code_warning(cx).is_some()
        {
            return;
        }
        self.send(window, cx);
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::mobile::native_composer(cx) {
            self.native.send_request += 1;
            cx.notify();
            return;
        }
        self.send_ready(window, cx);
    }

    fn send_ready(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
            if crate::mobile::native_composer(cx) {
                self.native_sent = Some(self.native.sequence);
            }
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
        self.native.replace();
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
        let field = self.input.read(cx);
        let kept = field.text().len() - field.selected_range().len();
        if self.model.too_long(kept + text.len()) {
            cx.notify();
            return true;
        }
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
        .filter(|notice| notice.error && !notice.in_sheet)
        .map(|notice| notice.text.clone())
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
        let native = crate::mobile::native_composer(cx);
        self.phone_send_bounds.set(None);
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
            column = column.child(
                div()
                    .p_2()
                    .text_color(muted)
                    .child(Banner::ReadOnly.text()),
            );
            if !self.model.text.is_empty() {
                column = column
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child("Draft (copy only)"),
                    )
                    .child(
                        div()
                            .debug_selector(|| "read-only-draft".into())
                            .child(
                                Textarea::new(&self.input).readonly(true),
                            ),
                    );
            }
            return column;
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
        let field = if crate::mobile::native_composer(cx) {
            div()
                .track_focus(&gpui::Focusable::focus_handle(
                    &self.input,
                    cx,
                ))
                .h(gpui::px(self.native.height))
                .w_full()
                .into_any_element()
        } else {
            field.into_any_element()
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
                    .when(!self.model.text.trim().is_empty(), |row| {
                        let place = self.phone_send_bounds.clone();
                        row.child(
                            div()
                                .debug_selector(|| "mobile-send".into())
                                .relative()
                                .when(native, |slot| slot.opacity(0.))
                                .child(
                                    canvas(
                                        move |bounds, _, _| {
                                            place.set(Some(bounds))
                                        },
                                        |_, _, _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                                .child(
                                    super::form_button("mobile-send", cx)
                                        .focus_ring(keyboard_focus)
                                        .primary()
                                        .label("Send")
                                        .disabled(self.leave_pending(cx))
                                        .on_click(cx.listener(
                                            |this, _, window, cx| {
                                                this.enter(window, cx)
                                            },
                                        )),
                                ),
                        )
                    }),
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
    fn closed_direct_draft_is_copyable_but_cannot_send(
        cx: &mut gpui::TestAppContext,
    ) {
        closed_draft(cx, false);
    }

    #[gpui::test]
    fn closed_direct_native_editor_keeps_the_copyable_draft(
        cx: &mut gpui::TestAppContext,
    ) {
        closed_draft(cx, true);
    }

    fn closed_draft(cx: &mut gpui::TestAppContext, native: bool) {
        use gpui::Focusable;
        cx.update(gpui_component::init);
        if native {
            cx.update(|cx| {
                cx.set_global(crate::mobile::Mobile::default());
                cx.set_global(crate::mobile::NativeComposer);
            });
        }
        let dir = tempfile::tempdir().unwrap();
        let mut model = state(vec![chat("a", "Alpha")]);
        model.dispatch(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = model;
            b
        });
        let source = bridge.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            ComposerView::new(source, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                if native {
                    assert!(v.native_event(
                        NativeComposerEvent {
                            token: v.native.token,
                            revision: v.native.revision,
                            sequence: 1,
                            text: "keep me",
                            command: 0,
                            height: 44.,
                            focused: true,
                        },
                        window,
                        cx,
                    ));
                } else {
                    v.input.read(cx).focus_handle(cx).focus(window, cx);
                }
            });
        });
        if !native {
            cx.simulate_input("keep me");
        }
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            snapshot.chats[0].setup = im_core::client::Setup::Expired;
            snapshot.chats[0].problem =
                Some(im_core::client::Problem::PeerLeft);
            b.session
                .state
                .apply(im_app::worker::Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("read-only-draft").is_some());
        assert!(cx.debug_bounds("message-input-frame").is_none());
        assert!(cx.debug_bounds("mobile-send").is_none());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                assert!(v.read_only);
                if native {
                    assert!(v.native_snapshot(window, cx, true).is_none());
                    assert!(!v.native_event(
                        NativeComposerEvent {
                            token: v.native.token,
                            revision: v.native.revision,
                            sequence: 2,
                            text: "bad",
                            command: 1,
                            height: 44.,
                            focused: true,
                        },
                        window,
                        cx,
                    ));
                    assert!(v.native_event(
                        NativeComposerEvent {
                            token: v.native.token,
                            revision: v.native.revision,
                            sequence: 2,
                            text: "keep me",
                            command: 2,
                            height: 44.,
                            focused: false,
                        },
                        window,
                        cx,
                    ));
                }
                v.enter(window, cx);
                assert_eq!(v.native.send_request, 0);
                v.input.read(cx).focus_handle(cx).focus(window, cx);
            });
        });
        cx.simulate_input("cannot edit");
        cx.update(|window, cx| {
            window.dispatch_action(
                Box::new(gpui_component::input::SelectAll),
                cx,
            );
            window.dispatch_action(
                Box::new(gpui_component::input::Copy),
                cx,
            );
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard().and_then(|item| item.text()),
                Some("keep me".into()),
            );
            assert_eq!(view.read(cx).model.text.as_str(), "keep me");
            assert_eq!(
                bridge.read(cx).session.state.draft("a"),
                "keep me"
            );
            assert!(bridge.read(cx).session.state.notice.is_none());
        });
    }

    #[gpui::test]
    fn native_input_send_bounds_follow_nonempty_draft(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let dir = tempfile::tempdir().unwrap();
        let mut model = state(vec![chat("a", "Alpha")]);
        model.dispatch(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| {
            let mut bridge =
                Bridge::new(dir.path().join("p"), false).unwrap();
            bridge.session.state = model;
            bridge
        });
        let (view, cx) = cx.add_window_view(move |window, cx| {
            ComposerView::new(bridge, ViewId::MAIN, window, cx)
        });
        for (sequence, text) in [(1, "hello"), (2, "   ")] {
            cx.update(|window, cx| {
                view.update(cx, |v, cx| {
                    assert!(v.native_event(
                        NativeComposerEvent {
                            token: v.native.token,
                            revision: v.native.revision,
                            sequence,
                            text,
                            command: 0,
                            height: 44.,
                            focused: true,
                        },
                        window,
                        cx
                    ));
                });
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                view.update(cx, |v, cx| {
                    let shot =
                        v.native_snapshot(window, cx, false).unwrap();
                    if text.trim().is_empty() {
                        assert!(shot.send_bounds.is_none());
                    } else {
                        let send = shot.send_bounds.expect("no send slot");
                        assert!(send.origin.x >= shot.bounds.right());
                        assert!(send.size.width >= gpui::px(44.));
                        assert!(send.size.height >= gpui::px(44.));
                        assert!(shot.send_enabled);
                    }
                });
            });
        }
    }

    #[gpui::test]
    fn native_input_edits_keep_draft_and_reject_old_document(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeComposer);
        });
        let dir = tempfile::tempdir().unwrap();
        let mut model = state(vec![chat("a", "Alpha"), chat("b", "Beta")]);
        model.dispatch(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            b.session.state = model;
            b
        });
        let source = bridge.clone();
        let (view, cx) = cx.add_window_view(move |window, cx| {
            ComposerView::new(source, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                let token = v.native.token;
                assert!(v.native_event(
                    NativeComposerEvent {
                        token,
                        revision: 1,
                        sequence: 1,
                        text: "hi 🌍",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert_eq!(v.model.text.as_str(), "hi 🌍");
                assert!(!v.native_event(
                    NativeComposerEvent {
                        token,
                        revision: 1,
                        sequence: 1,
                        text: "stale",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert_eq!(
                    v.bridge.read(cx).session.state.draft("a"),
                    "hi 🌍"
                );
                v.bridge.update(cx, |b, _| {
                    b.session
                        .state
                        .dispatch(Action::SelectChat("b".into()));
                });
                v.sync(window, cx);
                assert!(!v.native_event(
                    NativeComposerEvent {
                        token,
                        revision: 1,
                        sequence: 2,
                        text: "wrong chat",
                        command: 0,
                        height: 44.,
                        focused: true,
                    },
                    window,
                    cx,
                ));
                assert!(v.model.text.is_empty());
                assert_eq!(
                    v.bridge.read(cx).session.state.draft("a"),
                    "hi 🌍"
                );
            });
        });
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
