//! The Tor section of the settings: the state of Tor and the bridges of
//! the profile. With no bridge, Tor goes to Snowflake by itself when it
//! makes no progress; own bridge lines are for a network that blocks
//! Snowflake too.
use super::perform_in;
use crate::bridge::Bridge;
use gpui::{
    div, AnyElement, App, Entity, InteractiveElement, IntoElement,
    ParentElement, Styled,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::InputState;
use gpui_component::ActiveTheme;
use im_app::{action::Action, commands::tor_lines, view::ViewId};
use im_core::client::Bridges;

/// What the section says about bridges.
pub const TOR_HINT: &str = "Servers with an onion address go only \
    through Tor. Where the network blocks Tor, Tor goes to Snowflake by \
    itself. Add own bridge lines only where Snowflake is blocked too.";

/// The choices of the section, with their labels.
pub fn choices() -> [(&'static str, Bridges); 2] {
    [("No bridge", Bridges::Off), ("Snowflake", Bridges::Snowflake)]
}

/// The state of Tor and the bridges, the bridge choices, and a field
/// that adds one own bridge line.
pub(crate) fn section(
    bridge: &Entity<Bridge>,
    view: ViewId,
    line: &Entity<InputState>,
    cx: &App,
) -> AnyElement {
    let state = &bridge.read(cx).session.state;
    let muted = cx.theme().muted_foreground;
    let mut column = div()
        .debug_selector(|| "tor-section".into())
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_sm().text_color(muted).child(TOR_HINT));
    for text in tor_lines(&state.tor, &state.bridges) {
        column = column.child(div().text_sm().child(text));
    }
    let mut row = div().flex().gap_2();
    for (label, bridges) in choices() {
        let chosen = state.bridges == bridges;
        let selector = match bridges {
            Bridges::Snowflake => "tor-snowflake",
            _ => "tor-off",
        };
        let shared = bridge.clone();
        let mut button = super::form_button(selector, cx)
            .label(label)
            .on_click(move |_, _, cx| {
                let action = Action::SetBridges(bridges.clone());
                perform_in(&shared, view, action, cx);
            });
        if chosen {
            button = button.primary();
        }
        row = row.child(
            div().debug_selector(move || selector.into()).child(button),
        );
    }
    let shared = bridge.clone();
    let field = line.clone();
    let add = super::form_button("tor-add-line", cx)
        .label("Add bridge line")
        .on_click(move |_, window, cx| {
            add_line(&shared, view, &field, window, cx);
        });
    column
        .child(row)
        .child(super::form_input(line, cx))
        .child(div().debug_selector(|| "tor-add-line".into()).child(add))
        .into_any_element()
}

pub(crate) fn add_line(
    bridge: &Entity<Bridge>,
    view: ViewId,
    field: &Entity<InputState>,
    window: &mut gpui::Window,
    cx: &mut App,
) {
    let text = field.read(cx).text().to_string();
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    perform_in(bridge, view, Action::AddBridge(text.to_owned()), cx);
    field.update(cx, |state, cx| state.set_value("", window, cx));
}

/// The field of one own bridge line.
pub(crate) fn line_field(
    window: &mut gpui::Window,
    cx: &mut App,
) -> Entity<InputState> {
    use gpui::AppContext;
    cx.new(|cx| {
        super::limited::limited(super::limited::MAX_FIELD, window, cx)
            .placeholder("obfs4 ... or webtunnel ...")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tor_view_offers_off_snowflake_and_lines() {
        let labels: Vec<_> = choices().iter().map(|c| c.0).collect();
        assert_eq!(labels, ["No bridge", "Snowflake"]);
        assert_eq!(choices()[1].1, Bridges::Snowflake);
    }
}
