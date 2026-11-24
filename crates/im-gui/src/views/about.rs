//! The About window: the product name, the version, and the build.
use super::{buttons, layer, nothing, sheet};
use gpui::{
    div, ClipboardItem, Context, InteractiveElement, IntoElement,
    ParentElement, Render, Styled, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::ActiveTheme;
use im_core::brand::{DISPLAY_NAME, FULL_NAME};

/// "Version X.Y.Z (build HASH)".
pub fn version_text() -> String {
    format!(
        "Version {} (build {})",
        env!("CARGO_PKG_VERSION"),
        env!("IM_BUILD")
    )
}

/// The title of the window and of the menu item.
pub fn title() -> String {
    format!("About {DISPLAY_NAME}")
}

pub(crate) struct AboutSheet {
    open: bool,
}

impl AboutSheet {
    pub(crate) fn new() -> Self {
        Self { open: false }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn show(&mut self, cx: &mut Context<Self>) {
        self.open = true;
        cx.notify();
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(version_text()));
    }
}

impl Render for AboutSheet {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if !self.open {
            return nothing().into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let card =
            sheet(&title(), cx)
                .debug_selector(|| "about-sheet".into())
                .child(
                    div()
                        .debug_selector(|| "about-full-name".into())
                        .child(FULL_NAME),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .debug_selector(|| "about-version".into())
                        .child(version_text()),
                )
                .child(
                    buttons()
                        .child(
                            Button::new("about-copy")
                                .debug_selector(|| "about-copy".into())
                                .label("Copy")
                                .on_click(cx.listener(
                                    |this, _, _, cx| this.copy(cx),
                                )),
                        )
                        .child(
                            Button::new("about-close")
                                .debug_selector(|| "about-close".into())
                                .primary()
                                .label("Close")
                                .on_click(cx.listener(
                                    |this, _, _, cx| this.close(cx),
                                )),
                        ),
                );
        layer(card, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[test]
    fn the_version_text_names_the_version_and_the_build() {
        let text = version_text();
        let rest = text.strip_prefix("Version ").expect("prefix");
        let (version, build) = rest.split_once(" (build ").expect("build");
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        let build = build.strip_suffix(')').expect("close");
        assert!(!build.is_empty());
        assert!(!build.contains(char::is_whitespace));
    }

    #[test]
    fn the_title_uses_the_product_name() {
        assert_eq!(title(), format!("About {DISPLAY_NAME}"));
    }

    #[gpui::test]
    fn the_about_sheet_shows_the_version_and_closes(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let (sheet, cx) = cx.add_window_view(|_, _| AboutSheet::new());
        assert!(cx.debug_bounds("about-sheet").is_none());
        sheet.update(cx, |s, cx| s.show(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("about-sheet").is_some());
        assert!(cx.debug_bounds("about-version").is_some());
        assert!(cx.debug_bounds("about-full-name").is_some());
        let at = cx.debug_bounds("about-copy").expect("copy").center();
        cx.simulate_click(at, Default::default());
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        assert_eq!(copied, Some(version_text()));
        let at = cx.debug_bounds("about-close").expect("close").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(!sheet.read_with(cx, |s, _| s.is_open()));
        assert!(cx.debug_bounds("about-sheet").is_none());
    }
}
