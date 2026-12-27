//! A toast at the bottom of the window for each new notice of the
//! state. It goes away after 4 s. Error notices show in the composer.
use super::nothing;
use crate::bridge::Bridge;
use gpui::{
    div, px, Context, Entity, IntoElement, ParentElement, Render, Styled,
    Subscription, Window,
};
use gpui_component::ActiveTheme;
use std::time::Duration;

const SHOWN: Duration = Duration::from_secs(4);

pub struct Toast {
    bridge: Entity<Bridge>,
    pub(crate) text: Option<String>,
    /// The last notice of the state, to see a new one.
    seen: Option<String>,
    /// Rises for each shown text, so that an old timer does not hide a
    /// newer text.
    shown: u64,
    _subscriptions: Vec<Subscription>,
}

impl Toast {
    pub fn new(bridge: Entity<Bridge>, cx: &mut Context<Self>) -> Self {
        let subscriptions =
            vec![cx.observe(&bridge, |this, _, cx| this.sync(cx))];
        let mut toast = Self {
            bridge,
            text: None,
            seen: None,
            shown: 0,
            _subscriptions: subscriptions,
        };
        toast.sync(cx);
        toast
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let notice = state.notice.as_ref();
        let phone = crate::mobile::is_phone(cx);
        let text = notice
            .filter(|n| {
                !n.error
                    && !matches!(
                        n.text.as_str(),
                        im_app::worker::WARNING_ON
                            | im_app::worker::WARNING_OFF
                    )
                    && !(phone
                        && n.hint == Some(im_app::state::GROUP_HINT))
            })
            .map(|n| n.text.clone());
        if text == self.seen {
            return;
        }
        self.seen = text.clone();
        let Some(text) = text else {
            return;
        };
        self.text = Some(text);
        self.shown += 1;
        let shown = self.shown;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = this.update(cx, |toast, cx| {
                if toast.shown == shown {
                    toast.text = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Toast {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(text) = self.text.clone() else {
            return nothing().into_any_element();
        };
        let theme = cx.theme();
        div()
            .absolute()
            .bottom(px(88.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .max_w(px(480.))
                    .px_4()
                    .py_2()
                    .rounded_lg()
                    .shadow_md()
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .border_1()
                    .border_color(theme.border)
                    .text_sm()
                    .child(text),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext;
    use im_app::state::Notice;

    #[gpui::test]
    fn gui_settings_confirmation_is_silent(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let bridge =
            cx.new(|_| Bridge::new(dir.path().join("p"), false).unwrap());
        let toast = cx.new(|cx| Toast::new(bridge.clone(), cx));
        for text in
            [im_app::worker::WARNING_ON, im_app::worker::WARNING_OFF]
        {
            bridge.update(cx, |b, cx| {
                b.session.state.notice = Some(Notice {
                    text: text.into(),
                    error: false,
                    hint: None,
                    in_sheet: false,
                });
                cx.notify();
            });
            cx.run_until_parked();
            assert!(toast.read_with(cx, |t, _| t.text.is_none()));
            assert_eq!(
                bridge.read_with(cx, |b, _| b
                    .session
                    .state
                    .notice
                    .as_ref()
                    .unwrap()
                    .text
                    .clone()),
                text
            );
        }
        bridge.update(cx, |b, cx| {
            b.session.state.notice = Some(Notice {
                text: "New chat".into(),
                error: false,
                hint: None,
                in_sheet: false,
            });
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            toast.read_with(cx, |t, _| t.text.clone()),
            Some("New chat".into())
        );
    }
}
