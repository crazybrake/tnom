use crate::bridge::Bridge;
use gpui::{
    div, Context, IntoElement, ParentElement, Render, Styled, Window,
};
use std::time::Duration;

const PUMP: Duration = Duration::from_millis(16);

/// The window content. For now it is empty; later tasks add screens.
pub struct Root {
    bridge: Bridge,
}

impl Root {
    pub fn new(
        bridge: Bridge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let entity = cx.entity();
        window
            .spawn(cx, async move |cx| loop {
                cx.background_executor().timer(PUMP).await;
                entity.update(cx, |this, cx| {
                    if this.bridge.pump() {
                        cx.notify();
                    }
                });
            })
            .detach();
        Self { bridge }
    }

    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }
}

impl Render for Root {
    fn render(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div().size_full().child("")
    }
}

