//! The chat menu of a window: at `⋯`, at a right click in the list, and
//! at Shift-F10. The items come from `model::chat_menu`.
use super::shell::Shell;
use super::theme;
use super::{perform_in, popup, MenuEntry, MenuRun};
use crate::model::chat_menu::{chat_menu, ChatAction, MenuItem};
use crate::model::layout::{Info, INFO_WIDTH};
use gpui::{
    anchored, deferred, point, px, Anchor, AnyElement, App, Context,
    DismissEvent, Focusable, Global, IntoElement, ParentElement, Pixels,
    Point, Window,
};
use im_app::action::Action;
use im_core::client::ChatId;
use std::rc::Rc;

/// Opens a chat in its own window. `main.rs` sets it, so that the views
/// do not need the window code.
type OpenFn = dyn Fn(ChatId, &mut App);

pub struct OpenWindow(pub Rc<OpenFn>);

impl Global for OpenWindow {}

impl Shell {
    /// The `⋯` button: the menu of the open chat, under the button.
    pub(crate) fn more(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.bridge().read(cx).session.state;
        let Some(chat) = state.view_in(self.view).active.clone() else {
            return;
        };
        // the right edge of the menu meets the right edge of the chat
        // column, which ends before the info column when it shows.
        let mut right = f32::from(window.viewport_size().width);
        if self.layout(window, cx).info == Info::Column {
            right -= INFO_WIDTH;
        }
        let at =
            point(px(right - 8.), theme::tokens().header_height - px(4.));
        self.open_chat_menu(chat, at, Anchor::TopRight, window, cx);
    }

    pub(crate) fn open_chat_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
        anchor: Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.bridge().read(cx).session.state;
        let Some(found) =
            state.snapshot.chats.iter().find(|c| c.id == chat)
        else {
            return;
        };
        let shell = cx.weak_entity();
        let entries = chat_menu(found, self.secondary)
            .into_iter()
            .map(|item| {
                let (action, danger) = match item {
                    MenuItem::Separator => return MenuEntry::Separator,
                    MenuItem::Action(action) => (action, false),
                    MenuItem::Danger(action) => (action, true),
                };
                let (shell, chat) = (shell.clone(), chat.clone());
                let run: MenuRun = Rc::new(move |window, cx| {
                    let chat = chat.clone();
                    let _ = shell.update(cx, |shell, cx| {
                        shell.run_chat_action(action, chat, window, cx)
                    });
                });
                let label = action.label_for(found);
                if danger {
                    MenuEntry::Danger(label, run)
                } else {
                    MenuEntry::Item(label, run)
                }
            })
            .collect();
        let menu = popup(entries, window, cx);
        self.subscriptions.push(
            cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                this.close_chat_menu(cx)
            }),
        );
        menu.focus_handle(cx).focus(window, cx);
        self.menu = Some((menu, position, anchor));
        self.menu_chat = Some(chat);
        cx.notify();
    }

    pub(crate) fn close_chat_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.menu_chat = None;
        cx.notify();
    }

    pub(crate) fn run_chat_action(
        &mut self,
        action: ChatAction,
        chat: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_chat_menu(cx);
        if action == ChatAction::OpenInNewWindow {
            let hook = cx.try_global::<OpenWindow>().map(|h| h.0.clone());
            if let Some(open) = hook {
                open(chat, cx);
            }
            return;
        }
        // the other actions act on the open chat of this window, so the
        // chat of the menu opens first. a chat that shows in another
        // window does not open here: then nothing happens.
        self.open_chat(chat.clone(), window, cx);
        let state = &self.bridge().read(cx).session.state;
        if state.view_in(self.view).active.as_ref() != Some(&chat) {
            return;
        }
        match action {
            ChatAction::OpenInNewWindow => {}
            ChatAction::Rename => {
                self.show_info(window, cx);
                self.info
                    .update(cx, |info, cx| info.ask_rename(window, cx));
            }
            ChatAction::ResetName => {
                let (bridge, view) = (self.bridge().clone(), self.view);
                perform_in(
                    &bridge,
                    view,
                    Action::Rename(String::new()),
                    cx,
                );
            }
            ChatAction::Leave => {
                self.show_info(window, cx);
                self.info.update(cx, |info, cx| info.ask_leave(cx));
            }
        }
    }

    pub(super) fn chat_menu_element(&self) -> Option<AnyElement> {
        let (menu, position, anchor) = self.menu.as_ref()?;
        let menu = anchored()
            .position(*position)
            .anchor(*anchor)
            .snap_to_window()
            .child(menu.clone());
        Some(deferred(menu).into_any_element())
    }
}
