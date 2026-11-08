//! The "+ New" menu: "Invite a person" shows a one-time code with a
//! QR code and Copy; "Enter a code" takes a code and accepts it. Both
//! codes are secrets: they stay in zeroized memory here.
use super::onboarding::Fields;
use super::{buttons, layer, nothing, perform_in, sheet};
use crate::bridge::Bridge;
use crate::model::qr::QrModules;
use gpui::{
    canvas, div, fill, point, px, size, AnyElement, App, AppContext,
    Bounds, ClipboardItem, Context, Entity, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Render, Styled, Subscription,
    Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::commands::invitation_code;
use im_app::state::Panel;
use im_app::view::ViewId;
use std::rc::Rc;
use zeroize::Zeroizing;

const MODULE: f32 = 4.;

pub struct NewChat {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) menu: bool,
    /// True while the "Enter a code" sheet is open.
    pub(crate) joining: bool,
    pub(crate) field: Entity<InputState>,
    /// The shown invitation and its QR code.
    qr: Option<(Zeroizing<String>, Rc<QrModules>)>,
    copied: bool,
    _subscriptions: Vec<Subscription>,
}

impl NewChat {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            InputState::new(window, cx).masked(true).placeholder("im1:...")
        });
        let subscriptions = vec![
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &field,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.accept(window, cx)
                    }
                },
            ),
        ];
        Self {
            bridge,
            view,
            menu: false,
            joining: false,
            field,
            qr: None,
            copied: false,
            _subscriptions: subscriptions,
        }
    }

    /// True while the menu or a sheet of this view is open.
    pub(crate) fn is_open(&self) -> bool {
        self.menu || self.joining
    }

    /// Closes the menu and the "Enter a code" sheet.
    pub(crate) fn close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = false;
        if self.joining {
            self.cancel(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = !self.menu;
        cx.notify();
    }

    pub(crate) fn invite(&mut self, cx: &mut Context<Self>) {
        self.menu = false;
        self.copied = false;
        perform_in(&self.bridge, self.view, Action::Contact, cx);
        cx.notify();
    }

    /// Opens the "Enter a code" sheet, with a pasted code in the field.
    pub(crate) fn enter_code(
        &mut self,
        code: Option<Zeroizing<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = false;
        self.joining = true;
        let code = code.unwrap_or_default();
        self.field.update(cx, |field, cx| {
            field.set_value(code.as_str(), window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn accept(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.joining {
            return;
        }
        let text = Fields::take(&self.field, window, cx);
        let code = invitation_code(&text);
        self.joining = false;
        if !code.is_empty() {
            perform_in(&self.bridge, self.view, Action::Join(code), cx);
        }
        cx.notify();
    }

    pub(crate) fn cancel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Fields::take(&self.field, window, cx);
        self.joining = false;
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        // the toolkit keeps the clipboard text as a plain string.
        if let Some((code, _)) = &self.qr {
            cx.write_to_clipboard(ClipboardItem::new_string(
                code.as_str().to_owned(),
            ));
            self.copied = true;
        }
        cx.notify();
    }

    // The QR code is made once for each new invitation.
    fn sync_qr(&mut self, cx: &App) {
        let state = &self.bridge.read(cx).session.state;
        let Panel::Invitation(code) = &state.view_in(self.view).panel
        else {
            self.qr = None;
            return;
        };
        if self.qr.as_ref().is_some_and(|(old, _)| old == code) {
            return;
        }
        self.qr = QrModules::new(code)
            .map(|modules| (code.clone(), Rc::new(modules)));
        self.copied = false;
    }

    fn menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let item = |id: &'static str, label: &'static str| {
            Button::new(id).ghost().w_full().label(label)
        };
        let card = div()
            .absolute()
            .top(px(44.))
            .right(px(8.))
            .w(px(200.))
            .p_1()
            .flex()
            .flex_col()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .child(
                item("invite", "Invite a person").on_click(
                    cx.listener(|this, _, _, cx| this.invite(cx)),
                ),
            )
            .child(item("enter", "Enter a code").on_click(cx.listener(
                |this, _, window, cx| this.enter_code(None, window, cx),
            )));
        // a click outside the menu closes it.
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.toggle_menu(cx)),
            )
            .child(card)
            .into_any_element()
    }

    fn invitation(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((code, qr)) = &self.qr else {
            return nothing().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let view = self.view;
        let bridge = self.bridge.clone();
        let copied = if self.copied { "Copied" } else { "Copy" };
        let card = sheet("Invite a person", cx)
            .child(div().text_sm().text_color(muted).child(
                "Send this code to one person. It works once. Send \
                 it on a channel that you trust.",
            ))
            .child(div().flex().justify_center().child(qr_code(qr)))
            .child(
                div()
                    .text_xs()
                    .font_family("Menlo")
                    .text_color(muted)
                    .overflow_hidden()
                    .child(code.as_str().to_owned()),
            )
            .child(
                buttons()
                    .child(Button::new("close").label("Close").on_click(
                        move |_, _, cx| {
                            perform_in(
                                &bridge,
                                view,
                                Action::ClosePanel,
                                cx,
                            )
                        },
                    ))
                    .child(
                        Button::new("copy")
                            .primary()
                            .label(copied)
                            .on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.copy(cx)
                                }),
                            ),
                    ),
            );
        layer(card, cx).into_any_element()
    }

    fn join(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let card = sheet("Enter a code", cx)
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Paste the invitation code that you got."),
            )
            .child(Input::new(&self.field))
            .child(
                buttons()
                    .child(Button::new("cancel").label("Cancel").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.cancel(window, cx)
                        }),
                    ))
                    .child(
                        Button::new("accept")
                            .primary()
                            .label("Accept")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.accept(window, cx)
                                },
                            )),
                    ),
            );
        layer(card, cx).into_any_element()
    }
}

// The modules are drawn as rectangles, black on white, so that a camera
// reads them in a dark theme too.
fn qr_code(qr: &Rc<QrModules>) -> AnyElement {
    let side = qr.side as f32 * MODULE;
    let qr = qr.clone();
    div()
        .bg(gpui::white())
        .size(px(side))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<gpui::Pixels>, _, window, _| {
                    let step = px(MODULE);
                    for y in 0..qr.side {
                        for x in 0..qr.side {
                            if !qr.is_dark(x, y) {
                                continue;
                            }
                            let origin = bounds.origin
                                + point(step * x as f32, step * y as f32);
                            window.paint_quad(fill(
                                Bounds::new(origin, size(step, step)),
                                gpui::black(),
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

impl Render for NewChat {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.sync_qr(cx);
        let mut layers = div().absolute().inset_0();
        let mut shown = false;
        if self.menu {
            layers = layers.child(self.menu(cx));
            shown = true;
        }
        if self.qr.is_some() {
            layers = layers.child(self.invitation(cx));
            shown = true;
        }
        if self.joining {
            layers = layers.child(self.join(cx));
            shown = true;
        }
        if !shown {
            return nothing().into_any_element();
        }
        layers.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::NewChat;
    use crate::bridge::Bridge;
    use gpui::{AppContext, TestAppContext};
    use im_app::view::ViewId;
    use zeroize::Zeroizing;

    #[gpui::test]
    fn accept_in_the_join_sheet_performs_join(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let code = "│ im1:abc\n│ def │".to_owned();
                let code = Zeroizing::new(code);
                view.enter_code(Some(code), window, cx);
                assert!(view.joining);
                view.accept(window, cx);
                assert!(!view.joining);
                assert_eq!(view.field.read(cx).value().as_ref(), "");
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed, ["Join im1:abcdef"]);
    }

    #[gpui::test]
    fn cancel_in_the_join_sheet_performs_nothing(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let code = Zeroizing::new("im1:abc".to_owned());
                view.enter_code(Some(code), window, cx);
                view.cancel(window, cx);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert!(performed.is_empty());
    }
}
