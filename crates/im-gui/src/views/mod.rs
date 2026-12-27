//! GPUI views. Only this module tree, `bridge.rs`, and `main.rs` use
//! GPUI types.
mod about;
mod appearance;
mod backup;
mod chat_menu;
mod comeback;
mod composer;
mod devices;
mod feed;
mod group_info;
mod header;
mod header_menu;
mod info;
mod limited;
mod member_menu;
mod new_chat;
mod onboarding;
mod phone_theme;
mod root;
mod search;
mod shell;
mod shell_keys;
mod sidebar;
mod sync_status;
mod theme;
mod toast;
mod tor;
mod verify;
pub mod windows;
pub use about::{title as about_title, version_text};
pub use chat_menu::OpenWindow;
pub use composer::{NativeComposerEvent, NativeComposerSnapshot};
pub use feed::PhoneMessageMenu;
pub use phone_theme::{initialize as apply_phone_theme, sync_phone_theme};
pub use root::Root;
pub use shell::bind_keys;
pub use shell_keys::{ShowAbout, ShowDevices, ShowEmoji};

use crate::bridge::Bridge;
use crate::model::members::NameHint;
use gpui::{
    anchored, deferred, div, prelude::FluentBuilder, px, AnyElement, App,
    Div, ElementId, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::button::Button;
use gpui_component::input::{Input, InputState};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use gpui_component::ActiveTheme;
use im_app::action::Action;
use im_app::view::ViewId;
use std::rc::Rc;

/// Performs an action in the view of one window.
pub(crate) fn perform_in(
    bridge: &Entity<Bridge>,
    view: ViewId,
    action: Action,
    cx: &mut App,
) {
    bridge.update(cx, |bridge, cx| {
        #[cfg(test)]
        bridge.performed.push(action_name(&action));
        bridge.session.perform_in(view, action);
        cx.notify();
    });
}

/// Performs an action that changes nothing on the screen, such as a
/// draft write, so that a key press does not redraw all views.
pub(crate) fn perform_quiet_in(
    bridge: &Entity<Bridge>,
    view: ViewId,
    action: Action,
    cx: &mut App,
) {
    bridge.update(cx, |bridge, _| bridge.session.perform_in(view, action));
}

/// What a menu item does.
pub(crate) type MenuRun = Rc<dyn Fn(&mut Window, &mut App)>;

/// An item of a popup menu: a label and what it does, or a line.
pub(crate) enum MenuEntry {
    Item(&'static str, MenuRun),
    /// An item in the danger color.
    Danger(&'static str, MenuRun),
    /// An item with a label that is made at run time.
    Named(String, MenuRun),
    /// An item that is off.
    Off(String),
    /// A line of text that does nothing, such as a header.
    Label(String),
    Separator,
}

/// A popup menu with keyboard control: Up, Down, Enter, and Esc.
/// The width of a text line of a popup menu, so that a long reason
/// wraps inside the menu.
const MENU_TEXT_WIDTH: f32 = 300.;

pub(crate) fn popup(
    entries: Vec<MenuEntry>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<PopupMenu> {
    let phone = crate::mobile::is_phone(cx);
    let height = (crate::mobile::content_bounds(window, cx).size.height
        - px(24.))
    .max(px(1.));
    PopupMenu::build(window, cx, move |mut menu, _, _| {
        if phone {
            menu = menu.scrollable(true).max_h(height);
        }
        for entry in entries {
            menu = match entry {
                MenuEntry::Item(label, run) => menu.item(
                    PopupMenuItem::new(label)
                        .on_click(move |_, window, cx| run(window, cx)),
                ),
                MenuEntry::Named(label, run) => menu.item(
                    PopupMenuItem::new(label)
                        .on_click(move |_, window, cx| run(window, cx)),
                ),
                MenuEntry::Off(label) => {
                    menu.item(PopupMenuItem::new(label).disabled(true))
                }
                MenuEntry::Danger(label, run) => menu.item(
                    PopupMenuItem::element(move |_, cx| {
                        div().text_color(cx.theme().danger).child(label)
                    })
                    .on_click(move |_, window, cx| run(window, cx)),
                ),
                // a reason can be long: it wraps in a fixed width, in
                // the muted color, and takes no click.
                MenuEntry::Label(text) => menu.item(
                    PopupMenuItem::element(move |_, cx| {
                        div()
                            .w(px(MENU_TEXT_WIDTH))
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .debug_selector(|| "menu-label".into())
                            .child(text.clone())
                    })
                    .disabled(true),
                ),
                MenuEntry::Separator => menu.separator(),
            };
        }
        menu
    })
}

/// The card of a sheet, with its title.
pub(crate) fn sheet(title: &str, cx: &App) -> Div {
    sheet_frame(cx).child(sheet_heading(title))
}

fn sheet_heading(title: &str) -> Div {
    div()
        .min_w_0()
        .text_lg()
        .font_weight(gpui::FontWeight::BOLD)
        .child(title.to_owned())
}

fn sheet_frame(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .w(px(440.))
        .max_w_full()
        .p_5()
        .flex()
        .flex_col()
        .gap_3()
        .rounded_lg()
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .shadow_lg()
        .when(crate::mobile::is_phone(cx), |card| card.p_3())
}

pub(crate) fn sheet_close(id: &'static str, cx: &App) -> Button {
    let button = Button::new(id)
        .debug_selector(move || id.into())
        .accessibility_label("Close");
    if crate::mobile::is_phone(cx) {
        button
            .size(theme::PHONE_CONTROL_SIZE)
            .p_0()
            .rounded(theme::PHONE_CONTROL_SIZE / 2.)
            .child(div().text_size(px(24.)).child("×"))
    } else {
        button.label("Close")
    }
}

/// On iOS the close control is in the title row.
pub(crate) fn sheet_with_close(
    title: &str,
    close: Button,
    cx: &App,
) -> (Div, Option<Button>) {
    if crate::mobile::is_phone(cx) {
        (sheet_frame(cx).child(sheet_title_row(title, close)), None)
    } else {
        (sheet(title, cx), Some(close))
    }
}

fn sheet_title_row(title: &str, close: Button) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .child(sheet_heading(title).flex_1())
        .child(close)
}

pub(super) const SETTINGS_MOTION: std::time::Duration =
    std::time::Duration::from_millis(180);
pub(super) const PHONE_PANEL_RADIUS: Pixels = px(28.);

fn phone_overlay_insets(cx: &App) -> (Pixels, Pixels) {
    let Some(mobile) = cx.try_global::<crate::mobile::Mobile>() else {
        return (px(0.), px(0.));
    };
    let insets = mobile.insets;
    let bottom = if insets.keyboard > insets.bottom {
        px(0.)
    } else {
        px(insets.bottom.max(0.))
    };
    (px(insets.top.max(0.)), bottom)
}

fn modal_backdrop(cx: &App) -> Div {
    let (top, bottom) = phone_overlay_insets(cx);
    div()
        .absolute()
        .inset_0()
        .top(-top)
        .bottom(-bottom)
        .bg(cx.theme().overlay)
}

pub(super) fn dismiss_form_outside(
    card: Div,
    id: &'static str,
    cx: &App,
    dismiss: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Div {
    if !crate::mobile::is_phone(cx) {
        return card;
    }
    div().child(
        card.max_w(gpui::relative(0.94))
            .mx_auto()
            .id(id)
            .on_mouse_down_out(dismiss),
    )
}

pub(super) fn settings_exit<T: 'static>(
    window: &Window,
    cx: &gpui::Context<T>,
    finish: impl FnOnce(&mut T, &mut Window, &mut gpui::Context<T>) + 'static,
) -> gpui::Task<()> {
    cx.spawn_in(window, async move |view, cx| {
        cx.background_executor().timer(SETTINGS_MOTION).await;
        let _ = cx.update(|window, cx| {
            let _ = view.update(cx, |view, cx| finish(view, window, cx));
        });
    })
}

/// A capped, animated sheet over the current phone screen.
fn phone_panel_layer(
    panel: impl InteractiveElement + Styled + IntoElement + 'static,
    closing: bool,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    use gpui::{relative, Animation, AnimationExt};

    let (top, bottom) = phone_overlay_insets(cx);
    let panel = panel
        .relative()
        .rounded(PHONE_PANEL_RADIUS)
        .max_w(relative(0.94))
        .max_h_full()
        .min_h_0()
        .occlude();
    let panel = if cx.reduce_motion() {
        panel.into_any_element()
    } else {
        panel
            .with_animation(
                if closing {
                    "phone-sheet-fall"
                } else {
                    "phone-sheet-rise"
                },
                Animation::new(SETTINGS_MOTION),
                move |panel, progress| {
                    let eased = 1. - (1. - progress).powi(3);
                    panel.opacity(if closing { 1. - eased } else { eased })
                },
            )
            .into_any_element()
    };
    div()
        .absolute()
        .inset_0()
        .top(-top)
        .bottom(-bottom)
        .pt(px(12.) + top)
        .pb(px(12.) + bottom)
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(cx.theme().overlay)
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    dismiss(window, cx);
                }),
        )
        .child(panel)
}

pub(super) fn phone_input_layer(
    card: Div,
    id: &'static str,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    if !crate::mobile::is_phone(cx) {
        return layer(card, cx);
    }
    let (_, bottom) = phone_overlay_insets(cx);
    phone_panel_layer(
        card.id(id).overflow_y_scroll().pb(px(12.) + bottom),
        false,
        dismiss,
        cx,
    )
}

/// Keeps the drag handle and title above the scrolling settings.
pub(super) fn settings_layer(
    title: &str,
    content: Div,
    closing: bool,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let (_, bottom) = phone_overlay_insets(cx);
    let dismiss = Rc::new(dismiss);
    let swipe = dismiss.clone();
    let grabber = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(24.))
        .debug_selector(|| "settings-grabber".into())
        .child(
            div()
                .w(px(36.))
                .h(px(4.))
                .rounded_full()
                .bg(cx.theme().border),
        )
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    window.on_mouse_event(
                        move |event: &gpui::TouchDragEvent,
                              phase,
                              window,
                              cx| {
                            if phase != gpui::DispatchPhase::Bubble
                                || !bounds.contains(&event.start_position)
                            {
                                return;
                            }
                            if event.phase == gpui::TouchPhase::Started {
                                window.prevent_default();
                            }
                            if event.phase == gpui::TouchPhase::Ended {
                                let shift =
                                    event.position - event.start_position;
                                if shift.y >= px(36.)
                                    && shift.y > shift.x.abs()
                                {
                                    swipe(window, cx);
                                }
                            }
                        },
                    );
                },
            )
            .absolute()
            .inset_0(),
        );
    let panel = sheet_frame(cx)
        .pt_0()
        .pb(px(12.) + bottom)
        .debug_selector(|| "settings-sheet".into())
        .child(grabber)
        .child(sheet_heading(title).flex_none())
        .child(
            div()
                .id("settings-scroll")
                .debug_selector(|| "settings-scroll".into())
                .min_h_0()
                .overflow_y_scroll()
                .child(content.flex_none()),
        );
    phone_panel_layer(
        panel,
        closing,
        move |window, cx| dismiss(window, cx),
        cx,
    )
}

/// Puts a sheet card on a dimmed layer over the whole window. A click
/// on the layer does nothing, so that a sheet closes only by a button.
pub(crate) fn layer(card: Div, cx: &App) -> Div {
    if crate::mobile::is_phone(cx) {
        let (_, bottom) = phone_overlay_insets(cx);
        return phone_panel_layer(
            card.id("mobile-sheet-scroll")
                .overflow_y_scroll()
                .pb(px(12.) + bottom),
            false,
            |_, _| {},
            cx,
        );
    }
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(modal_backdrop(cx))
        .child(if crate::mobile::is_phone(cx) {
            div()
                .id("mobile-sheet-scroll")
                .w_full()
                .h_full()
                .overflow_y_scroll()
                .child(card)
                .into_any_element()
        } else {
            card.into_any_element()
        })
}

/// A sheet card on a dimmed layer over the whole window, drawn after
/// the other elements, for a sheet of a scrolled or narrow panel.
pub(crate) fn window_layer(
    card: Div,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    deferred_window_layer(layer(card, cx), window, cx)
}

/// Phone context menus share the centered modal placement.
pub(super) fn phone_context_layer(
    menu: impl IntoElement,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let cover = div()
        .absolute()
        .inset_0()
        .p_3()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .bg(cx.theme().overlay)
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .child(
            div()
                .id("phone-context-menu-scroll")
                .max_w_full()
                .max_h_full()
                .debug_selector(|| "phone-context-menu".into())
                .overflow_hidden()
                .child(menu),
        );
    deferred_window_layer(cover, window, cx)
}

pub(super) fn deferred_window_layer(
    overlay: Div,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let bounds = crate::mobile::content_bounds(window, cx);
    let size = bounds.size;
    let cover =
        div().relative().w(size.width).h(size.height).child(overlay);
    deferred(anchored().position(bounds.origin).child(cover))
        .with_priority(1)
        .into_any_element()
}

/// A field with the button that applies it, on one row. The field
/// shrinks in a narrow panel; the button keeps its width.
pub(crate) fn field_row(
    field: impl IntoElement,
    button: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(theme::tokens().space[1])
        .child(div().flex_1().min_w_0().child(field))
        .child(div().flex_none().child(button))
}

/// A row of buttons at the end of a sheet.
pub(crate) fn buttons(cx: &App) -> Div {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .pt_2()
        .when(crate::mobile::is_phone(cx), |row| row.flex_wrap())
}

pub(crate) fn form_button(id: impl Into<ElementId>, cx: &App) -> Button {
    Button::new(id).when(crate::mobile::is_phone(cx), |button| {
        let height = theme::phone_control_height(cx);
        button
            .min_w(theme::PHONE_CONTROL_SIZE)
            .min_h(height)
            .rounded(height * 0.5)
    })
}

pub(crate) fn form_input(input: &Entity<InputState>, cx: &App) -> Input {
    Input::new(input).when(crate::mobile::is_phone(cx), |input| {
        phone_input_style(input, cx)
    })
}

/// The space from the baseline of a text to the bottom of its line. The
/// toolkit gives no baseline of a text to the layout, so `items_baseline`
/// puts the bottoms of two sizes on one line, and not the letters.
fn under_baseline(size: gpui::Pixels, cx: &App) -> gpui::Pixels {
    let system = cx.text_system();
    let font =
        system.resolve_font(&gpui::font(cx.theme().font_family.clone()));
    // the toolkit rounds the height of a line in the same way
    let line = gpui::phi().to_pixels(size.into(), size).round();
    (line - system.ascent(font, size) + system.descent(font, size)) * 0.5
}

/// The text after a shown name. An own name is smaller and grey, so
/// that a person does not take it for the shown name; "you" has the
/// color of a link, so that no own name can look like it.
/// `beside`: the text size of the shown name.
pub(crate) fn name_hint(
    hint: &NameHint,
    beside: gpui::Pixels,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let t = theme::text_tokens(cx);
    let (text, color) = match hint {
        NameHint::You => ("(you)".to_owned(), theme.link),
        // the sign is first: it stays when the name goes on
        NameHint::Own { name, clash: true } => {
            (format!("⚠ {name}"), theme.warning)
        }
        NameHint::Own { name, clash: false } => {
            (name.clone(), theme.muted_foreground)
        }
    };
    div()
        .min_w_0()
        .max_w_full()
        .pb(under_baseline(beside, cx) - under_baseline(t.text_small, cx))
        .text_size(t.text_small)
        .font_weight(gpui::FontWeight::NORMAL)
        .text_color(color)
        .child(text)
}

/// The input of a name, a title, or a note: a paste is cut at `max`.
pub(crate) fn name_input(
    input: &Entity<InputState>,
    max: usize,
    cx: &App,
) -> Input {
    limited::cut_paste(form_input(input, cx), input, max)
}

fn phone_input_style<T: Styled>(input: T, cx: &App) -> T {
    let height = theme::phone_control_height(cx);
    input.min_h(height).rounded(height * 0.5)
}

/// An empty element that takes no place.
pub(crate) fn nothing() -> impl IntoElement {
    div().absolute()
}

#[cfg(test)]
fn direct_name(word: &str, new: &im_core::client::NewDirect) -> String {
    match &new.note {
        Some(note) => format!("{word} {} note {note}", new.name),
        None => format!("{word} {}", new.name),
    }
}

#[cfg(test)]
fn action_name(action: &Action) -> String {
    match action {
        Action::CreateGroupOn(id, title) => {
            format!("CreateGroupOn {id} {title}")
        }
        Action::ContactOn(id, new) => {
            direct_name(&format!("ContactOn {id}"), new)
        }
        Action::ContactAccessOn(id, new) => {
            direct_name(&format!("ContactAccessOn {id}"), new)
        }
        Action::OpenSaved => "OpenSaved".into(),
        Action::Contact(new) => direct_name("Contact", new),
        Action::ContactAccess(new) => direct_name("ContactAccess", new),
        Action::Join(code, None) => format!("Join {}", code.as_str()),
        Action::Join(code, Some(note)) => {
            format!("Join {} note {note}", code.as_str())
        }
        Action::JoinAsk(code, _) => format!("JoinAsk {}", code.as_str()),
        Action::ShowVerify(None) => "ShowVerify".into(),
        Action::ConfirmVerify => "ConfirmVerify".into(),
        Action::Rename(name) => format!("Rename {name}"),
        Action::CreateGroup(title) => format!("CreateGroup {title}"),
        Action::Search(query) => format!("Search {query}"),
        Action::SearchNext => "SearchNext".into(),
        Action::SearchPrevious => "SearchPrevious".into(),
        Action::ClosePanel => "ClosePanel".into(),
        Action::Status => "Status".into(),
        Action::DeleteMessage(id) => format!("DeleteMessage {id}"),
        Action::ShowVerifyMember(_) => "ShowVerifyMember".into(),
        Action::SetRoleOf(_, role) => format!(
            "SetRoleOf {}",
            crate::model::members::role_label(*role)
        ),
        Action::RemoveMember(_) => "RemoveMember".into(),
        Action::AliasOf(_, alias) => {
            format!("AliasOf {}", alias.as_deref().unwrap_or(""))
        }
        Action::Invite => "Invite".into(),
        Action::ShowDevices => "ShowDevices".into(),
        Action::StartLink => "StartLink".into(),
        Action::LinkPassword(_) => "LinkPassword".into(),
        Action::ConfirmLink(yes) => format!("ConfirmLink {yes}"),
        Action::AskHistory => "AskHistory".into(),
        Action::BackupLater => "BackupLater".into(),
        Action::JoinDevice { code, name } => {
            format!("JoinDevice {} {name}", code.as_str())
        }
        Action::Link { uses, days } => {
            format!("Link {uses} {days}")
        }
        Action::Revoke(n) => format!("Revoke {n}"),
        Action::Approve(n) => format!("Approve {n}"),
        Action::Reject(n) => format!("Reject {n}"),
        Action::Title(title) => format!("Title {title}"),
        Action::Rights(changes) => format!("Rights {changes:?}"),
        Action::Leave { .. } => "Leave".into(),
        Action::DeleteHere => "DeleteHere".into(),
        Action::DeleteHereOf(_) => "DeleteHere".into(),
        Action::CancelDeleteHere => "CancelDeleteHere".into(),
        Action::SetName(name) => {
            format!("SetName {}", name.as_deref().unwrap_or(""))
        }
        Action::SetCodeWarning(on) => format!("SetCodeWarning {on}"),
        Action::SetBridges(bridges) => format!("SetBridges {bridges:?}"),
        Action::AddBridge(line) => format!("AddBridge {line}"),
        Action::DropSnowflake => "DropSnowflake".into(),
        Action::TorStaysOn => "TorStaysOn".into(),
        Action::LoadAppearance => "LoadAppearance".into(),
        Action::SetAppearance(..) => "SetAppearance".into(),
        Action::Send(text) | Action::PreviewSend(text) => {
            format!("Send {}", text.as_str())
        }
        Action::CancelCodeSend => "CancelCodeSend".into(),
        _ => "other".into(),
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    use gpui::{size, Render, TestAppContext};

    struct Panels;
    impl Render for Panels {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().relative().child(layer(
                sheet("Verify", cx)
                    .debug_selector(|| "test-centered-panel".into())
                    .child(div().h(px(40.)).child("Compare the code")),
                cx,
            ))
        }
    }

    struct ContextPanel {
        menu: Option<Entity<PopupMenu>>,
    }
    impl Render for ContextPanel {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            div().size_full().relative().children(
                self.menu.as_ref().map(|menu| {
                    phone_context_layer(menu.clone(), window, cx)
                }),
            )
        }
    }

    #[gpui::test]
    fn phone_context_menu_arrows_reveal_the_last_item(
        cx: &mut TestAppContext,
    ) {
        use gpui::Focusable;
        use std::cell::Cell;
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let (panel, cx) =
            cx.add_window_view(|_, _| ContextPanel { menu: None });
        cx.simulate_resize(size(px(390.), px(180.)));
        let clicked = Rc::new(Cell::new(None));
        cx.update(|window, cx| {
            let entries = (0..20)
                .map(|n| {
                    let clicked = clicked.clone();
                    MenuEntry::Named(
                        format!("Item {n}"),
                        Rc::new(move |_, _| clicked.set(Some(n))),
                    )
                })
                .collect();
            let menu = popup(entries, window, cx);
            menu.focus_handle(cx).focus(window, cx);
            panel.update(cx, |panel, cx| {
                panel.menu = Some(menu);
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        let menu = cx.debug_bounds("phone-context-menu").unwrap();
        cx.simulate_click(
            gpui::point(menu.center().x, menu.bottom() - px(16.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert_eq!(
            clicked.get(),
            Some(19),
            "the last keyboard-selected item must be visible to click"
        );
    }

    #[gpui::test]
    fn phone_sheets_center_in_portrait_landscape_and_keyboard_space(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let (_, cx) = cx.add_window_view(|_, _| Panels);
        for (w, h) in [(390., 700.), (750., 300.), (750., 145.)] {
            cx.simulate_resize(size(px(w), px(h)));
            cx.run_until_parked();
            let panel = cx.debug_bounds("test-centered-panel").unwrap();
            assert!((panel.center().x - px(w / 2.)).abs() <= px(1.));
            assert!(
                (panel.center().y - px(h / 2.)).abs() <= px(1.),
                "panel is not centered: {panel:?}"
            );
            assert!(panel.top() >= px(0.) && panel.bottom() <= px(h));
        }
    }
}
