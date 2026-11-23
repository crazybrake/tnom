//! GPUI views. Only this module tree, `bridge.rs`, and `main.rs` use
//! GPUI types.
mod about;
mod chat_menu;
mod composer;
mod devices;
mod feed;
mod group_info;
mod header;
mod info;
mod new_chat;
mod onboarding;
mod root;
mod search;
mod shell;
mod shell_keys;
mod sidebar;
mod theme;
mod toast;
mod verify;
pub mod windows;
pub use about::{title as about_title, version_text};
pub use chat_menu::OpenWindow;
pub use root::Root;
pub use shell::bind_keys;
pub use shell_keys::{ShowAbout, ShowDevices, ShowEmoji};

use crate::bridge::Bridge;
use gpui::{
    anchored, deferred, div, prelude::FluentBuilder, px, AnyElement, App,
    Div, Entity, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::button::Button;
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
    PopupMenu::build(window, cx, move |mut menu, _, _| {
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

/// A phone settings panel is capped below the top of the safe area.
/// Its title and close control stay outside the scrolling body.
pub(crate) fn settings_layer(
    title: &str,
    content: Div,
    close: Button,
    closing: bool,
    cx: &App,
) -> Div {
    use gpui::{relative, Animation, AnimationExt};

    let panel = sheet_frame(cx)
        .relative()
        .debug_selector(|| "settings-bottom-sheet".into())
        .max_h_full()
        .min_h_0()
        .child(sheet_title_row(title, close))
        .child(
            content.id("settings-scroll").min_h_0().overflow_y_scroll(),
        );
    let panel = if cx.reduce_motion() {
        panel.into_any_element()
    } else {
        panel
            .with_animation(
                if closing { "settings-fall" } else { "settings-rise" },
                Animation::new(SETTINGS_MOTION),
                move |panel, progress| {
                    let eased = 1. - (1. - progress).powi(3);
                    panel.top(relative(if closing {
                        eased
                    } else {
                        1. - eased
                    }))
                },
            )
            .into_any_element()
    };
    div()
        .absolute()
        .inset_0()
        .pt_6()
        .flex()
        .items_end()
        .justify_center()
        .overflow_hidden()
        .bg(cx.theme().overlay)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(panel)
}

/// Puts a sheet card on a dimmed layer over the whole window. A click
/// on the layer does nothing, so that a sheet closes only by a button.
pub(crate) fn layer(card: Div, cx: &App) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().overlay)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
    let bounds = crate::mobile::content_bounds(window, cx);
    let size = bounds.size;
    let cover = div()
        .relative()
        .w(size.width)
        .h(size.height)
        .child(layer(card, cx));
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
pub(crate) fn buttons() -> Div {
    div().flex().justify_end().gap_2().pt_2()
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
        Action::Send(text) => format!("Send {}", text.as_str()),
        Action::CancelCodeSend => "CancelCodeSend".into(),
        _ => "other".into(),
    }
}
