use crate::bridge::Bridge;
use gpui::{
    div, Context, Entity, IntoElement, ParentElement, Render, Styled,
    Subscription, Window,
};

/// The window content. For now it is empty; later tasks add screens.
/// It shares the app-level bridge and redraws when the bridge notifies.
pub struct Root {
    bridge: Entity<Bridge>,
    _observe: Subscription,
}

impl Root {
    pub fn new(
        bridge: Entity<Bridge>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let _observe = cx.observe(&bridge, |_, _, cx| cx.notify());
        Self { bridge, _observe }
    }

    pub fn bridge(&self) -> &Entity<Bridge> {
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
