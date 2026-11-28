//! The verification sheet: the code of the open chat as emoji, words,
//! or hexadecimal groups, and "They match".
use super::{buttons, nothing, perform_in, sheet, window_layer};
use crate::bridge::Bridge;
use crate::model::verify::{verify_rows, VerifyForm};
use gpui::{
    div, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::{ActiveTheme, Selectable};
use im_app::action::Action;
use im_app::state::Panel;
use im_app::view::ViewId;
use im_core::client::Verification;

const FORMS: [(VerifyForm, &str); 3] = [
    (VerifyForm::Emoji, "Emoji"),
    (VerifyForm::Words, "Words"),
    (VerifyForm::Hex, "Code"),
];

pub struct VerifySheet {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) form: VerifyForm,
    _subscriptions: Vec<Subscription>,
}

impl VerifySheet {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions =
            vec![cx.observe(&bridge, |_, _, cx| cx.notify())];
        Self {
            bridge,
            view,
            form: VerifyForm::default(),
            _subscriptions: subscriptions,
        }
    }

    fn show(&mut self, form: VerifyForm, cx: &mut Context<Self>) {
        self.form = form;
        cx.notify();
    }
}

impl Render for VerifySheet {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let view = self.view;
        let state = &self.bridge.read(cx).session.state;
        let Panel::Verify { chat, code, .. } =
            &state.view_in(self.view).panel
        else {
            return nothing().into_any_element();
        };
        let chat = state.snapshot.chats.iter().find(|c| c.id == *chat);
        let label = chat
            .map(|chat| im_app::text::clean_text(&chat.label))
            .unwrap_or_default();
        let changed = chat.is_some_and(|chat| {
            chat.verification == Verification::KeyChanged
        });
        let rows = verify_rows(code, self.form);
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let mut switch = div().flex().gap_1();
        for (form, name) in FORMS {
            switch = switch.child(
                super::form_button(name, cx)
                    .label(name)
                    .selected(self.form == form)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.show(form, cx)
                    })),
            );
        }
        let big = self.form == VerifyForm::Emoji;
        let mut grid =
            div().flex().flex_col().gap_1().items_center().py_2();
        for row in rows {
            let line = div().child(row);
            grid = grid.child(if big { line.text_2xl() } else { line });
        }
        let mut card = sheet(&format!("Verify {label}"), cx)
            .debug_selector(|| "verification-sheet".into());
        if changed {
            card = card.child(div().text_sm().text_color(danger).child(
                "The identity of this person changed. Compare the new \
                 code before you send.",
            ));
        }
        let bridge = self.bridge.clone();
        let confirm = self.bridge.clone();
        let card = card
            .child(div().text_sm().text_color(muted).child(
                "Compare this code with the code on the other device, \
                 in person or on a call.",
            ))
            .child(switch)
            .child(grid)
            .child(
                buttons(cx)
                    .child(
                        super::form_button("not-now", cx)
                            .debug_selector(|| "verify-cancel".into())
                            .label("Cancel")
                            .on_click(move |_, _, cx| {
                                perform_in(
                                    &bridge,
                                    view,
                                    Action::ClosePanel,
                                    cx,
                                )
                            }),
                    )
                    .child(
                        super::form_button("match", cx)
                            .primary()
                            .label("They match")
                            .on_click(move |_, _, cx| {
                                perform_in(
                                    &confirm,
                                    view,
                                    Action::ConfirmVerify,
                                    cx,
                                )
                            }),
                    ),
            );
        window_layer(card, window, cx)
    }
}
