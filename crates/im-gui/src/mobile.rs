//! Phone policy is opt-in, including in desktop UI tests.
use crate::model::mobile::Insets;
use gpui::{point, px, size, App, Bounds, Global, Pixels, Window};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mobile {
    pub insets: Insets,
}

impl Global for Mobile {}

/// The iOS host owns a visible native message editor.
pub struct NativeSettings;
impl Global for NativeSettings {}

pub struct NativeComposer;
impl Global for NativeComposer {}

pub fn native_composer(cx: &App) -> bool {
    cx.try_global::<NativeComposer>().is_some()
}

/// Queue native primary-action presentation after a GUI callback.
pub struct NativeMemberPresenter(pub std::rc::Rc<dyn Fn(u64)>);
impl Global for NativeMemberPresenter {}

pub fn native_member_menus(cx: &App) -> bool {
    cx.try_global::<NativeMemberPresenter>().is_some()
}

pub fn present_member_menu(token: u64, cx: &App) {
    if let Some(presenter) = cx.try_global::<NativeMemberPresenter>() {
        (presenter.0)(token);
    }
}

/// UIKit owns the real header controls and queues keyboard opening.
pub struct NativeHeaderPresenter(pub std::rc::Rc<dyn Fn(u64)>);
impl Global for NativeHeaderPresenter {}

pub fn native_header_menus(cx: &App) -> bool {
    cx.try_global::<NativeHeaderPresenter>().is_some()
}

pub fn present_header_menu(token: u64, cx: &App) {
    if let Some(presenter) = cx.try_global::<NativeHeaderPresenter>() {
        (presenter.0)(token);
    }
}

pub struct MenuFeedback(pub std::rc::Rc<dyn Fn()>);

impl Global for MenuFeedback {}

pub fn menu_feedback(cx: &App) {
    if !is_phone(cx) {
        return;
    }
    if let Some(feedback) = cx.try_global::<MenuFeedback>() {
        (feedback.0)();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSizes {
    pub body: Pixels,
    pub footnote: Pixels,
    pub subheadline: Pixels,
    pub headline: Pixels,
    pub accessibility: bool,
}

impl Global for TextSizes {}

pub(crate) fn native_menu_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Phone touch keeps logical focus without a keyboard indicator.
pub(crate) fn focus_visible(window: &Window, cx: &App) -> bool {
    !is_phone(cx) || window.last_input_was_keyboard()
}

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

pub fn notification_settings() {
    #[cfg(target_os = "ios")]
    unsafe {
        extern "C" {
            fn im_native_notification_settings();
        }
        im_native_notification_settings();
    }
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

pub fn theme_mode(mode: i32) {
    #[cfg(target_os = "ios")]
    unsafe {
        extern "C" {
            fn im_native_theme_mode(mode: i32);
        }
        im_native_theme_mode(mode);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = mode;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[gpui::test]
    fn phone_menu_feedback_invokes_provider_once(
        cx: &mut gpui::TestAppContext,
    ) {
        let pulses = Rc::new(Cell::new(0));
        let received = pulses.clone();
        cx.update(|cx| {
            cx.set_global(Mobile::default());
            cx.set_global(MenuFeedback(Rc::new(move || {
                received.set(received.get() + 1);
            })));
            menu_feedback(cx);
        });
        assert_eq!(pulses.get(), 1);
    }

    #[gpui::test]
    fn desktop_menu_feedback_does_not_invoke_provider(
        cx: &mut gpui::TestAppContext,
    ) {
        let pulses = Rc::new(Cell::new(0));
        let received = pulses.clone();
        cx.update(|cx| {
            cx.set_global(MenuFeedback(Rc::new(move || {
                received.set(received.get() + 1);
            })));
            menu_feedback(cx);
        });
        assert_eq!(pulses.get(), 0);
    }

    #[gpui::test]
    fn menu_feedback_without_provider_is_harmless(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            menu_feedback(cx);
            cx.set_global(Mobile::default());
            menu_feedback(cx);
        });
    }
}
