//! The sizes, the extra colors, and the icons of all views. Views take
//! these values from here and from `ActiveTheme` only.
use crate::model::avatar::{color_index, initials, COLORS};
use gpui::{div, hsla, px, App, Div, Hsla, ParentElement, Pixels, Styled};
use gpui_component::{ActiveTheme, Icon as Glyph};

pub(super) const PHONE_CONTROL_SIZE: Pixels = px(44.);
pub(super) const PHONE_CONTROL_RADIUS: Pixels = px(22.);

pub struct Tokens {
    /// Spacing steps: 4, 8, 12, 16, 24 pt.
    pub space: [Pixels; 5],
    pub radius_small: Pixels,
    pub radius_bubble: Pixels,
    pub header_height: Pixels,
    pub row_height: Pixels,
    pub avatar_list: Pixels,
    pub avatar_header: Pixels,
    pub text_small: Pixels,
    pub text_body: Pixels,
    /// The sender name in a group bubble: a little under the text.
    pub text_sender: Pixels,
    pub text_title: Pixels,
    pub bubble_width: Pixels,
}

static TOKENS: Tokens = Tokens {
    space: [px(4.), px(8.), px(12.), px(16.), px(24.)],
    radius_small: px(6.),
    radius_bubble: px(14.),
    header_height: px(52.),
    row_height: px(64.),
    avatar_list: px(44.),
    avatar_header: px(34.),
    text_small: px(12.),
    text_body: px(if cfg!(target_os = "ios") { 16. } else { 14. }),
    text_sender: px(if cfg!(target_os = "ios") { 15. } else { 13. }),
    text_title: px(if cfg!(target_os = "ios") { 17. } else { 15. }),
    bubble_width: px(520.),
};

pub fn tokens() -> &'static Tokens {
    &TOKENS
}

pub fn bubble_out(cx: &App) -> Hsla {
    cx.theme().primary
}

pub fn bubble_in(cx: &App) -> Hsla {
    cx.theme().secondary
}

/// The open chat in the list: a strong accent with white text, so that
/// it stands out from the other rows in light and dark mode.
pub fn selected(cx: &App) -> (Hsla, Hsla) {
    let dark = cx.theme().mode.is_dark();
    let lightness = if dark { 0.42 } else { 0.48 };
    (hsla(0.59, 0.68, lightness, 1.0), gpui::white())
}

pub fn muted_text(cx: &App) -> Hsla {
    cx.theme().muted_foreground
}

// eight hues, the same lightness, so that white letters stay readable.
const HUES: [f32; COLORS] =
    [0.0, 0.08, 0.15, 0.33, 0.48, 0.58, 0.72, 0.86];

pub fn avatar_color(key: &[u8]) -> Hsla {
    hsla(HUES[color_index(key)], 0.55, 0.5, 1.0)
}

/// A circle with the initials of `title`, in the color of `key`.
pub fn avatar(title: &str, key: &[u8], size: Pixels) -> Div {
    avatar_with_color(title, size, avatar_color(key))
}

pub(super) fn chat_avatar(
    title: &str,
    id: &str,
    size: Pixels,
    appearance: &im_core::client::Appearance,
    cx: &App,
) -> Div {
    let chosen = crate::mobile::is_phone(cx)
        .then(|| {
            appearance.effective(
                Some(id),
                im_core::client::AppearanceField::Circle,
            )
        })
        .flatten();
    let fill = chosen.map_or_else(
        || avatar_color(id.as_bytes()),
        |rgb| gpui::rgb(rgb).into(),
    );
    avatar_with_color(title, size, fill)
}

fn avatar_with_color(title: &str, size: Pixels, color: Hsla) -> Div {
    div()
        .size(size)
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(color)
        .text_color(gpui::white())
        .text_size(size * 0.4)
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(initials(title))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search,
    Ellipsis,
    Back,
    ArrowDown,
    Plus,
    Check,
    CheckCheck,
    Clock,
}

fn bytes(name: Icon) -> &'static [u8] {
    match name {
        Icon::Search => include_bytes!("../../assets/icons/search.svg"),
        Icon::Ellipsis => {
            include_bytes!("../../assets/icons/ellipsis.svg")
        }
        Icon::Back => {
            include_bytes!("../../assets/icons/chevron-left.svg")
        }
        Icon::ArrowDown => {
            include_bytes!("../../assets/icons/arrow-down.svg")
        }
        Icon::Plus => include_bytes!("../../assets/icons/plus.svg"),
        Icon::Check => include_bytes!("../../assets/icons/check.svg"),
        Icon::CheckCheck => {
            include_bytes!("../../assets/icons/check-check.svg")
        }
        Icon::Clock => include_bytes!("../../assets/icons/clock.svg"),
    }
}

/// A Lucide icon in the current text color, at the text size. The
/// caller can set another size with `Styled::size`.
pub fn icon(name: Icon) -> Glyph {
    Glyph::default().data(bytes(name))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_sender_name_is_a_little_smaller_than_the_text() {
        let t = super::tokens();
        assert!(t.text_sender < t.text_body);
        assert!(t.text_sender > t.text_small);
    }
}
