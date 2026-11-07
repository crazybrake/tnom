//! GPUI views. Only this module tree, `bridge.rs`, and `main.rs` use
//! GPUI types.
mod chat;
mod composer;
mod feed;
mod onboarding;
mod root;
mod sidebar;
pub use chat::bind_keys;
pub use root::Root;

use crate::bridge::Bridge;
use gpui::{App, Entity};
use im_app::action::Action;

/// Performs an action and redraws each view of the bridge.
pub(crate) fn perform(
    bridge: &Entity<Bridge>,
    action: Action,
    cx: &mut App,
) {
    bridge.update(cx, |bridge, cx| {
        bridge.session.perform(action);
        cx.notify();
    });
}

/// Performs an action that changes nothing on the screen, such as a
/// draft write, so that a key press does not redraw all views.
pub(crate) fn perform_quiet(
    bridge: &Entity<Bridge>,
    action: Action,
    cx: &mut App,
) {
    bridge.update(cx, |bridge, _| bridge.session.perform(action));
}
