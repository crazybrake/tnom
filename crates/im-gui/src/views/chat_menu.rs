//! The chat menu of a window: at `⋯`, at a right click in the list, and
//! at Shift-F10. The items come from `model::chat_menu`.
use super::shell::Shell;
use super::{popup, MenuEntry};
use crate::model::chat_menu::{chat_menu, ChatAction, MenuItem};
use gpui::{
    anchored, deferred, point, px, AnyElement, App, Context, DismissEvent,
    Focusable, Global, IntoElement, ParentElement, Pixels, Point, Window,
};
use im_core::client::ChatId;
use std::rc::Rc;

/// Opens a chat in its own window. `main.rs` sets it, so that the views
/// do not need the window code.
pub struct OpenWindow(pub Rc<dyn Fn(ChatId, &mut App)>);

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
        let width = f32::from(window.viewport_size().width);
        let at = point(px((width - 240.).max(8.)), px(52.));
        self.open_chat_menu(chat, at, window, cx);
    }

    pub(crate) fn open_chat_menu(
        &mut self,
        chat: ChatId,
        position: Point<Pixels>,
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
            .map(|item| match item {
                MenuItem::Separator => MenuEntry::Separator,
                MenuItem::Action(action) => {
                    let (shell, chat) = (shell.clone(), chat.clone());
                    MenuEntry::Item(
                        action.label(),
                        Rc::new(move |window, cx| {
                            let chat = chat.clone();
                            let _ = shell.update(cx, |shell, cx| {
                                shell.run_chat_action(
                                    action, chat, window, cx,
                                )
                            });
                        }),
                    )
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
        self.menu = Some((menu, position));
        self.menu_chat = Some(chat);
        cx.notify();
    }

    pub(crate) fn close_chat_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.menu_chat = None;
        cx.notify();
    }

    fn run_chat_action(
        &mut self,
        action: ChatAction,
        chat: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_chat_menu(cx);
        match action {
            ChatAction::OpenInNewWindow => {
                let hook =
                    cx.try_global::<OpenWindow>().map(|h| h.0.clone());
                if let Some(open) = hook {
                    open(chat, cx);
                }
            }
            ChatAction::Info => {
                self.open_chat(chat, window, cx);
                self.show_info(window, cx);
            }
        }
    }

    pub(super) fn chat_menu_element(&self) -> Option<AnyElement> {
        let (menu, position) = self.menu.as_ref()?;
        let menu = anchored().position(*position).child(menu.clone());
        Some(deferred(menu).into_any_element())
    }
}
