//! The phone palette and its device-local mode preference.
use super::form_button;
use crate::bridge::Bridge;
use crate::model::settings::{GuiSettings, ThemePreference};
use gpui::{
    div, rgb, App, Div, Entity, Global, InteractiveElement, ParentElement,
    Styled, Window,
};
use gpui_component::{ActiveTheme, Selectable, Theme, ThemeMode};

struct PhoneTheme {
    choice: ThemePreference,
    applied: Option<ThemeMode>,
    error: Option<String>,
}
impl Global for PhoneTheme {}

pub(super) fn choice(cx: &App) -> ThemePreference {
    cx.try_global::<PhoneTheme>()
        .map_or(ThemePreference::System, |s| s.choice)
}

pub(super) fn initialize(
    choice: ThemePreference,
    window: &mut Window,
    cx: &mut App,
) {
    if !crate::mobile::is_phone(cx) {
        return;
    }
    cx.set_global(PhoneTheme { choice, applied: None, error: None });
    crate::mobile::theme_mode(match choice {
        ThemePreference::System => 0,
        ThemePreference::Light => 1,
        ThemePreference::Dark => 2,
    });
    sync_phone_theme(window, cx);
}

/// Called by the phone host; it does no file I/O and only updates on change.
pub fn sync_phone_theme(window: &mut Window, cx: &mut App) {
    let Some(state) = cx.try_global::<PhoneTheme>() else { return };
    let mode = match state.choice {
        ThemePreference::System => cx.window_appearance().into(),
        ThemePreference::Light => ThemeMode::Light,
        ThemePreference::Dark => ThemeMode::Dark,
    };
    if state.applied == Some(mode) {
        return;
    }
    cx.global_mut::<PhoneTheme>().applied = Some(mode);
    Theme::change(mode, None, cx);
    let dark = mode.is_dark();
    Theme::update(cx, |theme| {
        let color = |light, dark_color| {
            rgb(if dark { dark_color } else { light }).into()
        };
        theme.background = color(0xf5f7fb, 0x101720);
        theme.foreground = color(0x17212f, 0xedf2f7);
        theme.sidebar = color(0xffffff, 0x151f2d);
        theme.sidebar_foreground = theme.foreground;
        theme.popover = color(0xffffff, 0x1b2838);
        theme.popover_foreground = theme.foreground;
        theme.input = theme.popover;
        theme.border = color(0xc3cdda, 0x42546d);
        theme.sidebar_border = theme.border;
        theme.muted = color(0xedf1f6, 0x202e40);
        theme.muted_foreground = color(0x526176, 0xb0bfd1);
        theme.primary = color(0x245cc5, 0x2f62bd);
        theme.primary_foreground = rgb(0xffffff).into();
        theme.primary_hover = color(0x1d4ca5, 0x396fcc);
        theme.primary_active = color(0x173e8a, 0x24529f);
        theme.secondary = color(0xe6ebf2, 0x26364b);
        theme.secondary_foreground = theme.foreground;
        theme.secondary_hover = color(0xd9e1ec, 0x30435b);
        theme.secondary_active = color(0xcbd7e6, 0x394f6b);
        theme.accent = color(0xe0eaff, 0x28426a);
        theme.accent_foreground = color(0x153e80, 0xedf2f7);
        theme.ring = color(0x245cc5, 0x84b2ff);
        theme.caret = theme.ring;
        theme.selection = theme.accent;
        theme.colors.list = theme.background;
        theme.list_even = theme.background;
        theme.list_head = theme.sidebar;
        theme.list_hover = theme.accent;
        theme.list_active = theme.accent;
        theme.list_active_border = theme.border;
        theme.sidebar_accent = theme.accent;
        theme.sidebar_accent_foreground = theme.accent_foreground;
        theme.sidebar_primary = theme.primary;
        theme.sidebar_primary_foreground = theme.primary_foreground;
        theme.link = color(0x1d4fa9, 0x9bc1ff);
        theme.link_hover = theme.link;
        theme.danger = color(0xb4233b, 0xffa0ad);
        theme.danger_foreground = theme.primary_foreground;
        theme.button_primary = theme.primary;
        theme.button_primary_foreground = theme.primary_foreground;
        theme.button_primary_hover = theme.primary_hover;
        theme.button_primary_active = theme.primary_active;
        theme.button_secondary = theme.secondary;
        theme.button_secondary_foreground = theme.secondary_foreground;
        theme.button_secondary_hover = theme.secondary_hover;
        theme.button_secondary_active = theme.secondary_active;
        theme.button = theme.popover;
        theme.button_foreground = theme.foreground;
        theme.button_hover = theme.accent;
        theme.button_active = theme.secondary;
        theme.button_danger = color(0xb4233b, 0xac263d);
        theme.button_danger_foreground = theme.primary_foreground;
        theme.button_danger_hover = color(0x981e32, 0x932034);
        theme.button_danger_active = color(0x81192a, 0x7c1b2c);
    });
    window.refresh();
}

pub(super) fn controls(bridge: &Entity<Bridge>, cx: &App) -> Div {
    let profile = bridge.read(cx).session.state.path.clone();
    let chosen = cx
        .try_global::<PhoneTheme>()
        .map_or_else(|| GuiSettings::load(&profile).theme, |s| s.choice);
    let mut row = div().flex().flex_wrap().gap_2();
    for (choice, id, label) in [
        (ThemePreference::System, "theme-system", "System"),
        (ThemePreference::Light, "theme-light", "Light"),
        (ThemePreference::Dark, "theme-dark", "Dark"),
    ] {
        let profile = profile.clone();
        row = row.child(
            form_button(id, cx)
                .debug_selector(move || id.into())
                .label(label)
                .selected(chosen == choice)
                .on_click(move |_, window, cx| {
                    if GuiSettings::update(&profile, |s| s.theme = choice)
                        .is_ok()
                    {
                        initialize(choice, window, cx);
                    } else {
                        if !cx.has_global::<PhoneTheme>() {
                            initialize(chosen, window, cx);
                        }
                        cx.global_mut::<PhoneTheme>().error = Some(
                            "Could not save the theme. Try again.".into(),
                        );
                        window.refresh();
                    }
                }),
        );
    }
    div().flex().flex_col().gap_2().child("Theme").child(row).children(
        cx.try_global::<PhoneTheme>()
            .and_then(|state| state.error.clone())
            .map(|error| div().text_color(cx.theme().danger).child(error)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Render, TestAppContext};

    struct Host;
    impl Render for Host {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut Context<Self>,
        ) -> impl IntoElement {
            div()
        }
    }

    fn luminance(color: gpui::Hsla) -> f32 {
        let rgb: gpui::Rgba = color.into();
        let linear = |value: f32| {
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(rgb.r)
            + 0.7152 * linear(rgb.g)
            + 0.0722 * linear(rgb.b)
    }

    #[gpui::test]
    fn phone_palettes_keep_small_text_readable(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let (_, cx) = cx.add_window_view(|_, _| Host);
        for choice in [ThemePreference::Light, ThemePreference::Dark] {
            cx.update(|window, cx| {
                initialize(choice, window, cx);
                let t = cx.theme();
                for (label, text, background) in [
                    ("body", t.foreground, t.background),
                    ("sidebar", t.sidebar_foreground, t.sidebar),
                    ("input", t.foreground, t.input),
                    ("hint", t.muted_foreground, t.background),
                    ("outgoing", t.primary_foreground, t.primary),
                    ("incoming", t.secondary_foreground, t.secondary),
                    ("choice", t.accent_foreground, t.accent),
                    ("error", t.danger, t.popover),
                    (
                        "danger button",
                        t.button_danger_foreground,
                        t.button_danger,
                    ),
                ] {
                    let a = luminance(text);
                    let b = luminance(background);
                    let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(
                        contrast >= 4.5,
                        "{choice:?} {label}: {contrast}"
                    );
                }
            });
        }
    }
}
