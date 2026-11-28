//! Phone policy is opt-in, including in desktop UI tests.
use crate::model::mobile::Insets;
use gpui::{point, px, size, App, Bounds, Global, Pixels, Window};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mobile {
    pub insets: Insets,
}

impl Global for Mobile {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSizes {
    pub body: Pixels,
    pub footnote: Pixels,
    pub subheadline: Pixels,
    pub headline: Pixels,
    pub accessibility: bool,
}

impl Global for TextSizes {}

pub fn is_phone(cx: &App) -> bool {
    cx.try_global::<Mobile>().is_some()
}

pub fn content_bounds(window: &Window, cx: &App) -> Bounds<Pixels> {
    let viewport = window.viewport_size();
    let insets = cx
        .try_global::<Mobile>()
        .map_or(Insets::default(), |mobile| mobile.insets);
    let [x, y, width, height] = insets
        .content(f32::from(viewport.width), f32::from(viewport.height));
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

pub fn password_input(secure: bool) {
    #[cfg(target_os = "ios")]
    unsafe {
        extern "C" {
            fn im_native_password_input(secure: bool);
        }
        im_native_password_input(secure);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = secure;
}
