//! The iOS color choices for the app and an individual chat.
use super::{form_button, perform_in};
use crate::bridge::Bridge;
use gpui::{div, rgb, App, Div, Entity, Hsla, ParentElement, Styled};
use gpui_component::{ActiveTheme, Colorize, Selectable};
use im_app::{action::Action, view::ViewId};
use im_core::client::{Appearance, AppearanceField, ChatId};

pub(super) const PALETTE: [(&str, u32); 8] = [
    ("Slate", 0x475569),
    ("Blue", 0x1d4ed8),
    ("Teal", 0x0f766e),
    ("Green", 0x3f6212),
    ("Gold", 0x92400e),
    ("Red", 0xb91c1c),
    ("Rose", 0x9d174d),
    ("Violet", 0x6d28d9),
];

fn tint(base: Hsla, color: u32, cx: &App) -> Hsla {
    let base_weight = if cx.theme().mode.is_dark() { 0.76 } else { 0.86 };
    base.mix_oklab(rgb(color).into(), base_weight)
}

pub(super) fn surface(
    appearance: &Appearance,
    chat: Option<&str>,
    base: Hsla,
    cx: &App,
) -> Hsla {
    if !crate::mobile::is_phone(cx) {
        return base;
    }
    appearance
        .effective(chat, AppearanceField::Background)
        .map_or(base, |color| tint(base, color, cx))
}

pub(super) fn controls(
    bridge: &Entity<Bridge>,
    view: ViewId,
    chat: Option<&ChatId>,
    cx: &App,
) -> Div {
    let state = &bridge.read(cx).session.state;
    let chosen = state.appearance.chosen(chat.map(String::as_str));
    let theme = cx.theme();
    let fields = [
        (AppearanceField::Background, "Background"),
        (AppearanceField::Circle, "Chat circle"),
    ];
    let mut panel = div().flex().flex_col().gap_2();
    for (index, (field, label)) in fields.into_iter().enumerate() {
        if chat.is_none() && field == AppearanceField::Circle {
            continue;
        }
        let current = chosen.get(field);
        let options = std::iter::once(("Default", None))
            .chain(PALETTE.map(|(label, color)| (label, Some(color))));
        let mut row = div().flex().flex_wrap().gap_1();
        for (label, color) in options {
            let bridge = bridge.clone();
            let chat = chat.cloned();
            let mut button = form_button((label, index), cx)
                .selected(current == color)
                .accessibility_label(format!("{label} {field:?} color"))
                .tooltip(label)
                .on_click(move |_, _, cx| {
                    perform_in(
                        &bridge,
                        view,
                        Action::SetAppearance(chat.clone(), field, color),
                        cx,
                    );
                });
            button = if let Some(color) = color {
                let fill = if field == AppearanceField::Background {
                    tint(theme.background, color, cx)
                } else {
                    rgb(color).into()
                };
                button
                    .min_w(super::theme::PHONE_CONTROL_SIZE)
                    .p_0()
                    .border_2()
                    .border_color(if current == Some(color) {
                        theme.ring
                    } else {
                        theme.border
                    })
                    .child(
                        div().size(gpui::px(24.)).rounded_full().bg(fill),
                    )
            } else {
                button.label(label)
            };
            row = row.child(button);
        }
        panel = panel.child(label).child(row);
    }
    panel
}
