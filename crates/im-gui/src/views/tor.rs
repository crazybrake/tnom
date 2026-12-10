//! The Tor section: the state of Tor and the bridges of the profile. It
//! shows on the first screen ("Tor settings") and in the settings, so
//! that a first start in a censored network can choose a bridge before
//! the first connection.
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

/// The button of the first screen that opens this section.
pub const TOR_SETTINGS: &str = "Tor settings";
/// What the section says about bridges.
pub const TOR_HINT: &str = "Servers with an onion address go only \
    through Tor. Where Tor is blocked, use a bridge.";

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
            let text = field.read(cx).text().to_string();
            let text = text.trim();
            if text.is_empty() {
                return;
            }
            let action = Action::AddBridge(text.to_owned());
            perform_in(&shared, view, action, cx);
            field.update(cx, |state, cx| state.set_value("", window, cx));
        });
    column
        .child(row)
        .child(super::form_input(line, cx))
        .child(div().debug_selector(|| "tor-add-line".into()).child(add))
        .into_any_element()
}

/// The field of one own bridge line.
pub(crate) fn line_field(
    window: &mut gpui::Window,
    cx: &mut App,
) -> Entity<InputState> {
    use gpui::AppContext;
    cx.new(|cx| {
        InputState::new(window, cx)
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
