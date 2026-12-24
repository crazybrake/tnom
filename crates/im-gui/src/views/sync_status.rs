//! The common connection/history strip, independent of chat selection.
use super::{form_button, perform_in, theme};
use crate::bridge::Bridge;
use gpui::{
    div, prelude::FluentBuilder, App, Div, Entity, InteractiveElement,
    ParentElement, Styled,
};
use gpui_component::button::ButtonVariants;
use im_app::{action::Action, sync_status, view::ViewId};

pub(super) fn strip(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> Div {
    let state = &bridge.read(cx).session.state;
    let phone = crate::mobile::is_phone(cx);
    let summary = sync_status::summary(state);
    let history = sync_status::history_line(state);
    if phone && history.is_none() {
        return div();
    }
    let target = bridge.clone();
    let mut strip = div()
        .debug_selector(|| "sync-status-strip".into())
        .flex_none()
        .min_w_0()
        .px_2()
        .pb_1()
        .text_sm()
        .text_color(theme::muted_text(cx))
        .when(!phone, |strip| {
            strip.child(
                form_button("sync-status-details", cx)
                    .ghost()
                    .debug_selector(|| "sync-status-details".into())
                    .label(summary)
                    .tooltip("Connection and history details")
                    .on_click(move |_, _, cx| {
                        perform_in(&target, view, Action::Status, cx)
                    }),
            )
        });
    if let Some(history) = history {
        strip = strip.child(
            div()
                .debug_selector(|| "history-progress".into())
                .child(history),
        );
    }
    strip
}
