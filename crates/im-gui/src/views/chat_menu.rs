//! The chat menu of a window: at `⋯`, at a right click in the list, and
//! at Shift-F10. The items come from `model::chat_menu`.
use super::shell::Shell;
use super::theme;
use super::{perform_in, popup, MenuEntry, MenuRun};
use crate::model::chat_menu::{
    chat_menu, phone_chat_actions, phone_leave_block, phone_offer_peer,
    ChatAction, MenuItem,
};
use crate::model::layout::{Info, INFO_WIDTH};
use gpui::prelude::FluentBuilder;
use gpui::{
    anchored, deferred, div, point, px, Anchor, AnyElement, App,
    AppContext, Context, DismissEvent, Focusable, Global,
    InteractiveElement, IntoElement, ParentElement, Pixels, Point, Styled,
    Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::Disableable;
use im_app::action::Action;
use im_core::client::ChatId;
use std::rc::Rc;

/// Opens a chat in its own window. `main.rs` sets it, so that the views
/// do not need the window code.
type OpenFn = dyn Fn(ChatId, &mut App);

pub struct OpenWindow(pub Rc<OpenFn>);

impl Global for OpenWindow {}

impl Shell {
    pub(super) fn native_chat_allowed(
        &self,
        window: &Window,
        cx: &App,
    ) -> bool {
        crate::mobile::is_phone(cx)
            && !self.covered(cx)
            && self.layout(window, cx).list
            && !self.layout(window, cx).chat
            && self.layers(window, cx).iter().all(|l| {
                *l == crate::model::keys::Layer::Search
                    && self.sidebar.read(cx).search_open
            })
            && self.phone_back_offset == px(0.)
            && self.phone_open_timer.is_none()
            && self.phone_chat_close.is_none()
            && self.phone_info_close.is_none()
            && self.phone_info_open.is_none()
    }

    pub(super) fn native_chat_prepare(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<super::PhoneMessageMenu> {
        if !self.native_chat_allowed(window, cx) {
            return None;
        }
        let (id, bounds) =
            self.sidebar.update(cx, |s, _| s.native_row(at, window))?;
        let state = &self.bridge().read(cx).session.state;
        let chat = state.snapshot.chats.iter().find(|c| c.id == id)?;
        let token = crate::mobile::native_menu_token();
        let mut actions = 1 << 1;
        for action in phone_chat_actions(chat, &state.snapshot.gateways) {
            let code = match action {
                ChatAction::Invite => 2,
                ChatAction::InviteToServer => 3,
                ChatAction::Rename => 4,
                ChatAction::RenameGroup => 5,
                ChatAction::ResetName => 6,
                ChatAction::Leave => 7,
                ChatAction::OpenInNewWindow => continue,
            };
            actions |= 1 << code;
        }
        let blocked = phone_leave_block(chat).is_some();
        let mut disabled =
            if state.action_pending() { actions & !(1 << 1) } else { 0 };
        if blocked || state.leave_pending(&id) {
            disabled |= 1 << 7;
        }
        let text = crate::model::chats::phone_chat_name(chat);
        let kind = if chat.kind == im_core::group::GroupKind::Group {
            2
        } else {
            1
        };
        self.native_chat = Some((token, id, text.clone(), bounds));
        Some(super::PhoneMessageMenu {
            token,
            bounds,
            text,
            can_delete: false,
            chat_actions: actions,
            disabled_actions: disabled,
            kind,
            leave_blocked: blocked,
        })
    }

    pub(super) fn native_chat_action(
        &mut self,
        token: u64,
        action: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((current, id, label, bounds)) = self.native_chat.clone()
        else {
            return false;
        };
        if token != current {
            return false;
        }
        if action == Some(0) {
            self.native_chat = None;
            return true;
        }
        if !self.native_chat_allowed(window, cx)
            || self.sidebar.read(cx).native_row_bounds(&id, window)
                != Some(bounds)
        {
            return false;
        }
        let state = &self.bridge().read(cx).session.state;
        let Some(chat) = state.snapshot.chats.iter().find(|c| {
            c.id == id && crate::model::chats::phone_chat_name(c) == label
        }) else {
            return false;
        };
        let Some(code) = action else {
            return true;
        };
        let selected = match code {
            1 => None,
            2 => Some(ChatAction::Invite),
            3 => Some(ChatAction::InviteToServer),
            4 => Some(ChatAction::Rename),
            5 => Some(ChatAction::RenameGroup),
            6 => Some(ChatAction::ResetName),
            7 => Some(ChatAction::Leave),
            _ => return false,
        };
        if let Some(selected) = selected {
            if state.action_pending()
                || !phone_chat_actions(chat, &state.snapshot.gateways)
                    .contains(&selected)
                || (selected == ChatAction::Leave
                    && (state.leave_pending(&id)
                        || phone_leave_block(chat).is_some()))
            {
                return false;
            }
        }
        self.native_chat = None;
        if let Some(selected) = selected {
            self.run_chat_action(selected, id, window, cx);
        } else {
            self.open_chat(id, window, cx);
            self.show_info(window, cx);
        }
        true
    }

    /// The `⋯` button: the menu of the open chat, under the button.
    pub(crate) fn more(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::native_header_menus(cx) {
            self.present_header_menu(2, window, cx);
            return;
        }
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
        let at = point(
            px(right - 8.),
            theme::text_tokens(cx).header_height - px(4.),
        );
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
        if crate::mobile::is_phone(cx) {
            if !phone_chat_actions(found, &state.snapshot.gateways)
                .is_empty()
            {
                self.sidebar.update(cx, |s, cx| s.close_swipe(cx));
                window.dismiss_virtual_keyboard();
                window.blur(cx);
                self.phone_chat_actions_close = None;
                self.sidebar.update(cx, |s, cx| {
                    s.set_menu_target(Some(chat.clone()), cx)
                });
                self.phone_chat_actions_chat = Some(chat);
                cx.notify();
            }
            return;
        }
        let shell = cx.weak_entity();
        let items = chat_menu(found, self.secondary);
        let mut entries = Vec::new();
        for item in items {
            let (action, danger) = match item {
                MenuItem::Separator => {
                    entries.push(MenuEntry::Separator);
                    continue;
                }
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
            entries.push(if danger {
                MenuEntry::Danger(label, run)
            } else {
                MenuEntry::Item(label, run)
            });
        }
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
        self.sidebar.update(cx, |s, cx| s.set_menu_target(None, cx));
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
        if action == ChatAction::Leave && crate::mobile::is_phone(cx) {
            let state = &self.bridge().read(cx).session.state;
            if state.leave_pending(&chat)
                || state
                    .snapshot
                    .chats
                    .iter()
                    .find(|c| c.id == chat)
                    .is_some_and(|c| phone_leave_block(c).is_some())
            {
                return;
            }
        }
        if crate::mobile::is_phone(cx) {
            self.run_phone_chat_action(action, chat, window, cx);
            return;
        }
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
            ChatAction::Invite => {
                if !crate::mobile::is_phone(cx) {
                    self.show_info(window, cx);
                }
                self.info
                    .update(cx, |info, cx| info.open_group_invite(cx));
            }
            ChatAction::RenameGroup => {
                if !crate::mobile::is_phone(cx) {
                    self.show_info(window, cx);
                }
                self.info.update(cx, |info, cx| {
                    info.open_group_title(window, cx);
                });
            }
            ChatAction::InviteToServer => {
                let Some(found) = state.active_chat_of(self.view) else {
                    return;
                };
                let peer =
                    phone_offer_peer(found, &state.snapshot.gateways);
                if let Some(peer) = peer.cloned() {
                    perform_in(
                        self.bridge(),
                        self.view,
                        Action::OfferAccessOf(peer),
                        cx,
                    );
                }
            }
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

    fn run_phone_chat_action(
        &mut self,
        action: ChatAction,
        chat: ChatId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bridge().read(cx).session.state.action_pending() {
            return;
        }
        self.action_forms_watch = None;
        if let Some((view, _, _)) = self.action_forms.take() {
            self.bridge()
                .update(cx, |b, _| b.session.state.remove_view(view));
        }
        let view = self.bridge().update(cx, |b, _| {
            b.session.state.add_action_view(chat.clone())
        });
        let Some(view) = view else {
            return;
        };
        let bridge = self.bridge().clone();
        let info = cx.new(|cx| {
            super::info::InfoPanel::new(bridge.clone(), view, window, cx)
        });
        let codes = cx.new(|cx| {
            super::new_chat::NewChat::new(bridge.clone(), view, window, cx)
        });
        info.update(cx, |i, cx| i.sync(window, cx));
        self.action_forms = Some((view, info.clone(), codes));
        match action {
            ChatAction::Rename => {
                info.update(cx, |i, cx| i.ask_rename(window, cx))
            }
            ChatAction::RenameGroup => {
                info.update(cx, |i, cx| i.open_group_title(window, cx))
            }
            ChatAction::Invite => {
                info.update(cx, |i, cx| i.open_group_invite(cx))
            }
            ChatAction::Leave => info.update(cx, |i, cx| i.ask_leave(cx)),
            ChatAction::InviteToServer => {
                let peer = bridge
                    .read(cx)
                    .session
                    .state
                    .active_chat_of(view)
                    .and_then(|c| {
                        phone_offer_peer(
                            c,
                            &bridge
                                .read(cx)
                                .session
                                .state
                                .snapshot
                                .gateways,
                        )
                    })
                    .cloned();
                if let Some(peer) = peer {
                    perform_in(
                        &bridge,
                        view,
                        Action::OfferAccessOf(peer),
                        cx,
                    );
                }
            }
            ChatAction::ResetName => perform_in(
                &bridge,
                view,
                Action::Rename(String::new()),
                cx,
            ),
            ChatAction::OpenInNewWindow => {}
        }
        if info.read(cx).has_dialog() {
            self.action_forms_watch = Some(cx.observe_in(
                &info,
                window,
                |this, info, window, cx| {
                    if !info.read(cx).has_dialog() {
                        this.action_forms_watch = None;
                        window.dismiss_virtual_keyboard();
                        this.focus_default(window, cx);
                    }
                    cx.notify();
                },
            ));
        }
        cx.notify();
    }

    pub(super) fn dismiss_phone_chat_actions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sidebar.update(cx, |s, cx| s.set_menu_target(None, cx));
        if self.phone_chat_actions_close.is_some() {
            return;
        }
        if cx.reduce_motion() {
            self.phone_chat_actions_chat = None;
            self.focus_default(window, cx);
        } else {
            self.phone_chat_actions_close = Some(super::settings_exit(
                window,
                cx,
                |this, window, cx| {
                    this.phone_chat_actions_close = None;
                    this.phone_chat_actions_chat = None;
                    this.focus_default(window, cx);
                    cx.notify();
                },
            ));
        }
        cx.notify();
    }

    pub(super) fn phone_chat_actions_element(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        let chat = self.phone_chat_actions_chat.as_ref()?;
        let snapshot = &self.bridge().read(cx).session.state.snapshot;
        let found =
            snapshot.chats.iter().find(|found| &found.id == chat)?;
        let info_chat = chat.clone();
        let mut buttons = div().flex().flex_col().gap_2().child(
            super::form_button("chat-action-info", cx)
                .debug_selector(|| "chat-action-info".into())
                .w_full()
                .label("Info")
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.phone_chat_actions_close.is_none() {
                        this.sidebar.update(cx, |s, cx| {
                            s.set_menu_target(None, cx)
                        });
                        this.phone_chat_actions_chat = None;
                        this.open_chat(info_chat.clone(), window, cx);
                        this.show_info(window, cx);
                    }
                })),
        );
        for action in phone_chat_actions(found, &snapshot.gateways) {
            let id = match action {
                ChatAction::Invite => "chat-action-invite",
                ChatAction::Rename => "chat-action-rename",
                ChatAction::Leave => "chat-action-leave",
                ChatAction::RenameGroup => "chat-action-rename-group",
                ChatAction::InviteToServer => {
                    "chat-action-invite-to-server"
                }
                _ => continue,
            };
            let blocked = if action == ChatAction::Leave {
                phone_leave_block(found)
            } else {
                None
            };
            let leaving = action == ChatAction::Leave
                && self
                    .bridge()
                    .read(cx)
                    .session
                    .state
                    .leave_pending(&found.id);
            if let Some(reason) = blocked {
                buttons = buttons.child(
                    div()
                        .text_sm()
                        .text_color(theme::muted_text(cx))
                        .debug_selector(|| {
                            "chat-action-leave-reason".into()
                        })
                        .child(reason),
                );
            }
            let label = if leaving {
                "Leaving…"
            } else {
                match action {
                    ChatAction::Leave
                        if found.kind
                            == im_core::group::GroupKind::Group =>
                    {
                        "Leave group"
                    }
                    ChatAction::Leave => "Delete chat",
                    _ => action.label_for(found),
                }
            };
            let chat = chat.clone();
            buttons = buttons.child(
                super::form_button(id, cx)
                    .debug_selector(move || id.into())
                    .w_full()
                    .when(action == ChatAction::Leave, |button| {
                        button.danger()
                    })
                    .label(label)
                    .disabled(
                        leaving
                            || blocked.is_some()
                            || self
                                .bridge()
                                .read(cx)
                                .session
                                .state
                                .action_pending(),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.phone_chat_actions_close.is_none() {
                            this.sidebar.update(cx, |s, cx| {
                                s.set_menu_target(None, cx)
                            });
                            this.phone_chat_actions_chat = None;
                            this.run_chat_action(
                                action,
                                chat.clone(),
                                window,
                                cx,
                            );
                        }
                    })),
            );
        }
        let dismiss = cx.listener(|this, _, window, cx| {
            this.dismiss_phone_chat_actions(window, cx);
        });
        Some(super::settings_layer(
            &crate::model::chats::phone_chat_name(found),
            buttons,
            self.phone_chat_actions_close.is_some(),
            move |window, cx| dismiss(&(), window, cx),
            cx,
        ))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Bridge;
    use crate::model::fixtures::{chat, group, state};
    use gpui::{
        size, AppContext, Entity, TestAppContext, VisualTestContext,
    };
    use im_app::view::ViewId;
    use im_core::client::{ChatView, Setup};
    use im_core::group::Rights;

    fn phone<'a>(
        cx: &'a mut TestAppContext,
        dir: &tempfile::TempDir,
        chat: ChatView,
    ) -> (Entity<Shell>, Entity<Bridge>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            super::super::shell::bind_keys(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let id = chat.id.clone();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state = state(vec![chat]);
        bridge.session.perform(Action::SelectChat(id));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (shell, cx) = cx.add_window_view(move |window, cx| {
            Shell::new(shared, ViewId::MAIN, false, window, cx)
        });
        cx.simulate_resize(size(px(390.), px(844.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.run_until_parked();
        (shell, bridge, cx)
    }

    fn select_action(action: &'static str, cx: &mut VisualTestContext) {
        let at = cx.debug_bounds("chat-more").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        let at = cx.debug_bounds(action).unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
    }

    fn performed(
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        bridge.read_with(cx, |bridge, _| bridge.performed.clone())
    }

    fn phone_list<'a>(
        cx: &'a mut TestAppContext,
        dir: &tempfile::TempDir,
    ) -> (Entity<Shell>, Entity<Bridge>, &'a mut VisualTestContext) {
        let (shell, bridge, cx) = phone(cx, dir, chat("a", "Ann"));
        bridge.update(cx, |bridge, cx| {
            let mut snapshot = bridge.session.state.snapshot.clone();
            snapshot.chats.push(chat("b", "Bob"));
            bridge
                .session
                .state
                .apply(im_app::worker::Event::Update(snapshot, true));
            cx.notify();
        });
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| s.open_list(window, cx));
        });
        cx.run_until_parked();
        (shell, bridge, cx)
    }

    #[gpui::test]
    fn native_chat_menu_targets_row_without_selecting_it(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        let token = cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                let menu = s.native_chat_prepare(at, window, cx).unwrap();
                assert_eq!(menu.text, "Bob");
                assert_ne!(menu.chat_actions & (1 << 4), 0);
                menu.token
            })
        });
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                assert!(s.native_chat_action(token, Some(4), window, cx));
                assert!(s.action_forms.is_some());
            });
        });
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
    }

    #[gpui::test]
    fn native_chat_menu_delete_waits_for_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                let menu = s.native_chat_prepare(at, window, cx).unwrap();
                assert!(s.native_chat_action(
                    menu.token,
                    Some(7),
                    window,
                    cx
                ));
                assert!(s
                    .action_forms
                    .as_ref()
                    .is_some_and(|(_, i, _)| i.read(cx).has_dialog()));
                assert!(!s.native_chat_action(
                    menu.token,
                    Some(7),
                    window,
                    cx
                ));
            });
        });
        assert!(performed(&bridge, cx).is_empty());
    }

    #[gpui::test]
    fn native_chat_menu_rejects_removed_rows_and_clears_stale_token(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        let token = cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                s.native_chat_prepare(at, window, cx).unwrap().token
            })
        });
        bridge.update(cx, |b, _| {
            b.session.state.snapshot.chats.retain(|c| c.id != "b");
        });
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                assert!(!s.native_chat_action(token, None, window, cx));
                assert!(s.native_chat_action(token, Some(0), window, cx));
                assert!(!s.native_chat_action(token, Some(4), window, cx));
            });
        });
    }

    #[gpui::test]
    fn native_chat_menu_release_does_not_open_chat_but_next_tap_does(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(41),
            phase: gpui::TouchPhase::Started,
            position: at,
            ..Default::default()
        });
        let token = cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                s.native_chat_prepare(at, window, cx).unwrap().token
            })
        });
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(41),
            phase: gpui::TouchPhase::Ended,
            position: at,
            ..Default::default()
        });
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                s.native_chat_action(token, Some(0), window, cx);
            });
        });
        for phase in [gpui::TouchPhase::Started, gpui::TouchPhase::Ended] {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(42),
                phase,
                position: at,
                ..Default::default()
            });
        }
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("b".into())
        );
    }

    #[gpui::test]
    fn native_chat_menu_invalidates_when_source_row_moves(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        let token = cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                s.native_chat_prepare(at, window, cx).unwrap().token
            })
        });
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.chats[1].messages.push(
                crate::model::fixtures::message("new", "recent", false),
            );
            let snapshot = b.session.state.snapshot.clone();
            b.session
                .state
                .apply(im_app::worker::Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                assert!(!s.native_chat_action(token, None, window, cx));
            });
        });
    }

    fn hold_row(cx: &mut VisualTestContext, moved: bool) {
        hold_row_at(cx, 1, moved);
    }

    fn hold_row_at(cx: &mut VisualTestContext, row: usize, moved: bool) {
        let at = cx
            .debug_bounds(["chat-row-0", "chat-row-1"][row])
            .unwrap()
            .center();
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase: gpui::TouchPhase::Started,
            position: at,
            ..Default::default()
        });
        if moved {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(1),
                phase: gpui::TouchPhase::Moved,
                position: at - gpui::point(px(0.), px(40.)),
                ..Default::default()
            });
        }
        cx.executor().advance_clock(
            gpui::GestureTuning::default().long_press_duration
                + std::time::Duration::from_millis(1),
        );
        cx.run_until_parked();
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase: gpui::TouchPhase::Ended,
            position: at,
            ..Default::default()
        });
        cx.executor().advance_clock(super::super::sidebar::HOLD_FEEDBACK);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn phone_hold_feedback_precedes_the_menu(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, _, cx) = phone_list(cx, &dir);
        let at = cx.debug_bounds("chat-row-1").unwrap().center();
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase: gpui::TouchPhase::Started,
            position: at,
            ..Default::default()
        });
        cx.executor().advance_clock(
            gpui::GestureTuning::default().long_press_duration
                + std::time::Duration::from_millis(1),
        );
        cx.run_until_parked();
        assert!(shell.read_with(cx, |s, cx| s
            .sidebar
            .read(cx)
            .menu_target
            .as_deref()
            == Some("b")));
        assert!(cx.debug_bounds("chat-action-info").is_none());
        cx.executor().advance_clock(std::time::Duration::from_millis(120));
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-info").is_some());
    }

    #[gpui::test]
    fn phone_swipe_reveals_trash_before_delete_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let start = cx.debug_bounds("chat-row-1").unwrap().center();
        for (phase, shift) in [
            (gpui::TouchPhase::Started, 0.),
            (gpui::TouchPhase::Moved, -40.),
        ] {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(1),
                phase,
                position: start + point(px(shift), px(0.)),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-trash-1").is_some());
        assert!(cx.debug_bounds("leave-sheet").is_none());
        cx.simulate_event(gpui::TouchEvent {
            id: gpui::TouchId(1),
            phase: gpui::TouchPhase::Ended,
            position: start - point(px(85.), px(0.)),
            ..Default::default()
        });
        cx.run_until_parked();
        let trash = cx.debug_bounds("chat-trash-1").unwrap().center();
        cx.simulate_click(trash, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(performed(&bridge, cx).is_empty());
        assert!(shell.read_with(cx, |s, _| s.narrow
            == crate::model::layout::Narrow::List));
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_none());
    }

    #[gpui::test]
    fn phone_group_swipe_keeps_owner_guard_and_requires_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Team", Rights::ALL);
        team.role = Some(im_core::group::Role::Owner);
        team.members.push(crate::model::fixtures::member(1, "Peer"));
        let (shell, bridge, cx) = phone(cx, &dir, team);
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| s.open_list(window, cx))
        });
        cx.run_until_parked();
        let start = cx.debug_bounds("chat-row-0").unwrap().center();
        let swipe = |cx: &mut VisualTestContext| {
            for (phase, dx) in [
                (gpui::TouchPhase::Started, 0.),
                (gpui::TouchPhase::Moved, -72.),
                (gpui::TouchPhase::Ended, -72.),
            ] {
                cx.simulate_event(gpui::TouchEvent {
                    id: gpui::TouchId(1),
                    phase,
                    position: start + point(px(dx), px(0.)),
                    ..Default::default()
                });
            }
            cx.run_until_parked();
        };
        swipe(cx);
        let at = cx.debug_bounds("chat-trash-0").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_none());
        assert!(performed(&bridge, cx).is_empty());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-trash-0").is_none());
    }

    #[gpui::test]
    fn phone_member_swipe_requires_leave_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Team", Rights::ALL);
        team.role = Some(im_core::group::Role::Member);
        let (shell, bridge, cx) = phone(cx, &dir, team);
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| s.open_list(window, cx))
        });
        cx.run_until_parked();
        let start = cx.debug_bounds("chat-row-0").unwrap().center();
        for (phase, dx) in [
            (gpui::TouchPhase::Started, 0.),
            (gpui::TouchPhase::Moved, -72.),
            (gpui::TouchPhase::Ended, -72.),
        ] {
            cx.simulate_event(gpui::TouchEvent {
                id: gpui::TouchId(1),
                phase,
                position: start + point(px(dx), px(0.)),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        let at = cx.debug_bounds("chat-trash-0").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(performed(&bridge, cx).is_empty());
        let confirm = cx.debug_bounds("leave-yes").unwrap().center();
        cx.simulate_click(confirm, Default::default());
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["Leave"]);
    }

    #[gpui::test]
    fn phone_swipe_keeps_its_owner_when_release_is_outside(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, _, cx) = phone_list(cx, &dir);
        let bounds = cx.debug_bounds("chat-row-1").unwrap();
        let start = bounds.center();
        for (touch_phase, position, dx) in [
            (gpui::TouchPhase::Started, start, -40.),
            (gpui::TouchPhase::Ended, point(px(-20.), px(-20.)), 0.),
        ] {
            cx.simulate_event(gpui::ScrollEvent {
                position,
                delta: gpui::ScrollDelta::Pixels(point(px(dx), px(0.))),
                touch_phase,
                ..Default::default()
            });
            cx.run_until_parked();
        }
        assert_eq!(
            cx.debug_bounds("chat-row-1").unwrap().left(),
            bounds.left() - px(72.)
        );
        cx.simulate_event(gpui::ScrollEvent {
            position: point(px(-20.), px(-20.)),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(shell
            .read_with(cx, |s, cx| { s.sidebar.read(cx).swipe_open() }));
        cx.simulate_event(gpui::ScrollEvent {
            position: start,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
            touch_phase: gpui::TouchPhase::Started,
            ..Default::default()
        });
        cx.run_until_parked();
        assert!(
            !shell.read_with(cx, |s, cx| s.sidebar.read(cx).swipe_open())
        );
    }

    #[gpui::test]
    fn phone_chat_row_hold_opens_actions_without_opening_chat(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let pulses = Rc::new(std::cell::Cell::new(0));
        let received = pulses.clone();
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::MenuFeedback(Rc::new(
                move || received.set(received.get() + 1),
            )))
        });
        hold_row(cx, false);
        assert_eq!(pulses.get(), 1);
        assert!(shell.read_with(cx, |s, cx| s
            .sidebar
            .read(cx)
            .menu_target
            .as_deref()
            == Some("b")));

        assert!(cx.debug_bounds("chat-action-rename").is_some());
        assert!(cx.debug_bounds("chat-action-leave").is_some());
        let popup = cx.debug_bounds("settings-sheet").unwrap();
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!((popup.center().x - viewport.width / 2.).abs() <= px(1.));
        assert!((popup.center().y - viewport.height / 2.).abs() <= px(1.));
        assert!(shell.read_with(cx, |s, _| s.narrow
            == crate::model::layout::Narrow::List));
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
        let rename = cx.debug_bounds("chat-action-rename").unwrap();
        cx.simulate_click(rename.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("rename-sheet").is_some());
        assert!(shell.read_with(cx, |s, cx| s
            .sidebar
            .read(cx)
            .menu_target
            .is_none()));
        assert!(cx.debug_bounds("info-back").is_none());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("rename-sheet").is_none());
        assert!(shell.read_with(cx, |s, _| s.narrow
            == crate::model::layout::Narrow::List));

        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
    }

    #[gpui::test]
    fn phone_chat_row_hold_does_not_retarget_under_a_sheet(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, _, cx) = phone_list(cx, &dir);
        hold_row(cx, false);
        assert_eq!(
            shell.read_with(cx, |s, _| {
                s.phone_chat_actions_chat.clone()
            }),
            Some("b".into())
        );
        hold_row_at(cx, 0, false);
        // Releasing outside can dismiss the sheet, but cannot open A.
        assert_ne!(
            shell.read_with(cx, |s, _| {
                s.phone_chat_actions_chat.clone()
            }),
            Some("a".into())
        );
        assert!(shell.read_with(cx, |s, _| s.narrow
            == crate::model::layout::Narrow::List));
    }

    #[gpui::test]
    fn phone_chat_row_menu_info_targets_its_row(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (_, bridge, cx) = phone_list(cx, &dir);
        hold_row(cx, false);
        let info = cx.debug_bounds("chat-action-info").unwrap();
        cx.simulate_click(info.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("b".into())
        );
        assert!(cx.debug_bounds("info-back").is_some());
    }

    #[gpui::test]
    fn phone_chat_list_keyboard_opens_and_closes_actions(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, _, cx) = phone_list(cx, &dir);
        cx.update(|window, cx| {
            let sidebar = shell.read(cx).sidebar.clone();
            sidebar.update(cx, |s, cx| {
                s.move_cursor(super::super::sidebar::Cursor::Last, cx);
                s.focus.focus(window, cx);
            });
        });
        cx.simulate_keystrokes("shift-f10");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-rename").is_some());
        assert_eq!(
            shell.read_with(cx, |s, _| {
                s.phone_chat_actions_chat.clone()
            }),
            Some("b".into())
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-rename").is_none());
    }

    #[gpui::test]
    fn phone_chat_row_drag_does_not_open_actions(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (_, _, cx) = phone_list(cx, &dir);
        let pulses = Rc::new(std::cell::Cell::new(0));
        let received = pulses.clone();
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::MenuFeedback(Rc::new(
                move || received.set(received.get() + 1),
            )))
        });
        hold_row(cx, true);
        assert_eq!(pulses.get(), 0);
        assert!(cx.debug_bounds("chat-action-info").is_none());
    }

    #[gpui::test]
    fn phone_chat_row_hold_delete_needs_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_, bridge, cx) = phone_list(cx, &dir);
        hold_row(cx, false);
        let delete = cx.debug_bounds("chat-action-leave").unwrap();
        cx.simulate_click(delete.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(!performed(&bridge, cx).iter().any(|s| s == "Leave"));
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
    }

    #[gpui::test]
    fn phone_chat_menu_explains_why_an_owner_cannot_leave(
        cx: &mut TestAppContext,
    ) {
        use crate::model::fixtures::member;
        use im_core::group::Role;
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Team", Rights::ALL);
        team.role = Some(Role::Owner);
        let mut own = member(1, "Me");
        own.own = true;
        team.members = vec![own, member(2, "Peer")];
        let (_, bridge, cx) = phone(cx, &dir, team);
        select_action("chat-action-leave", cx);
        assert!(cx.debug_bounds("chat-action-leave-reason").is_some());
        assert!(cx.debug_bounds("leave-sheet").is_none());
        assert!(!performed(&bridge, cx).iter().any(|s| s == "Leave"));
    }

    #[gpui::test]
    fn phone_chat_menu_does_not_repeat_a_pending_leave(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_, bridge, cx) = phone(cx, &dir, chat("d", "Deb"));
        bridge.update(cx, |b, cx| {
            b.session.state.dispatch(Action::Leave { confirmed: true });
            cx.notify();
        });
        cx.run_until_parked();
        select_action("chat-action-leave", cx);
        assert!(cx.debug_bounds("leave-sheet").is_none());
        assert!(!performed(&bridge, cx).iter().any(|s| s == "Leave"));
    }

    #[gpui::test]
    fn phone_escape_closes_chat_actions_without_header_focus(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let team = group("g", "Team", Rights::ALL);
        let (shell, _, cx) = phone(cx, &dir, team);
        let at = cx.debug_bounds("chat-more").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-info").is_some());

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-info").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
        cx.update(|window, cx| {
            assert!(!shell.read(cx).header_focus.is_focused(window));
        });
    }

    #[gpui::test]
    fn phone_group_actions_start_with_chat_info(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let team = group("g", "Team", Rights::ALL);
        let (shell, _, cx) = phone(cx, &dir, team);
        let more = cx.debug_bounds("chat-more").unwrap().center();
        cx.simulate_click(more, Default::default());
        cx.run_until_parked();
        let info = cx.debug_bounds("chat-action-info").unwrap();
        let invite = cx.debug_bounds("chat-action-invite").unwrap();
        assert!(info.top() < invite.top());
        cx.simulate_click(info.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("chat-action-info").is_none());
        assert!(shell.read_with(cx, |shell, cx| shell.info.read(cx).open));
    }

    #[gpui::test]
    fn phone_group_invite_waits_for_a_choice(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let team = group("g", "Team", Rights::ALL);
        let (_, bridge, cx) = phone(cx, &dir, team);
        select_action("chat-action-invite", cx);
        assert!(cx.debug_bounds("group-invite-sheet").is_some());
        assert!(cx.debug_bounds("group-invite-close").is_none());
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
        assert!(performed(&bridge, cx).is_empty());
        let outside =
            cx.debug_bounds("chat-info-header").unwrap().center();
        cx.simulate_click(outside, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("group-invite-sheet").is_none());
        assert!(cx.debug_bounds("info-over").is_none());
        select_action("chat-action-invite", cx);
        let link = cx.debug_bounds("invite-link").unwrap().center();
        cx.simulate_click(link, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-rule").is_some());
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(performed(&bridge, cx).is_empty());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        let once = cx.debug_bounds("invite-once").unwrap().center();
        cx.simulate_click(once, Default::default());
        assert_eq!(performed(&bridge, cx), ["Invite"]);
    }

    #[gpui::test]
    fn phone_group_settings_hold_admin_rights_and_name_controls(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Team", Rights::ALL);
        team.role = Some(im_core::group::Role::Owner);
        let (shell, bridge, cx) = phone(cx, &dir, team);
        select_action("chat-action-info", cx);
        assert!(cx.debug_bounds("name-field").is_none());
        assert!(cx.debug_bounds("admin-rights").is_none());
        let at = cx.debug_bounds("chat-settings").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("name-field").is_none());
        assert!(cx.debug_bounds("admin-rights").is_some());

        let at =
            cx.debug_bounds("settings-rename-group").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("group-title-sheet").is_some());
        cx.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.phone_back(window, cx, true, 0.);
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("group-title-sheet").is_none());
        assert!(cx.debug_bounds("chat-appearance").is_some());

        let at =
            cx.debug_bounds("settings-rename-group").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            let title = shell.read(cx).info.read(cx).title.clone();
            title.update(cx, |title, cx| {
                title.set_value("New title", window, cx)
            });
        });
        let at = cx.debug_bounds("group-title-save").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["Title New title"]);
        assert!(cx.debug_bounds("chat-appearance").is_some());
    }

    #[gpui::test]
    fn phone_group_rename_submits_the_public_title(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Local name", Rights::ALL);
        team.role = Some(im_core::group::Role::Owner);
        team.title = "Public title".into();
        let (shell, bridge, cx) = phone(cx, &dir, team);
        select_action("chat-action-rename", cx);
        assert!(cx.debug_bounds("group-title-sheet").is_some());
        bridge.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(cx.debug_bounds("group-title-sheet").is_some());
        assert!(cx.debug_bounds("info-over").is_none());
        assert!(cx.debug_bounds("message-feed").is_some());
        cx.update(|window, cx| {
            let title = shell
                .read(cx)
                .action_forms
                .as_ref()
                .unwrap()
                .1
                .read(cx)
                .title
                .clone();
            title.update(cx, |title, cx| {
                assert_eq!(title.value().as_str(), "Public title");
                title.set_value("New title", window, cx);
            });
        });
        let rename = cx.debug_bounds("group-title-save").unwrap().center();
        cx.simulate_click(rename, Default::default());
        assert_eq!(performed(&bridge, cx), ["Title New title"]);
    }

    #[gpui::test]
    fn phone_admin_renames_locally_and_cannot_edit_shared_title(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut team = group("g", "Local", Rights::ALL);
        team.role = Some(im_core::group::Role::Admin);
        let (shell, bridge, cx) = phone(cx, &dir, team);
        select_action("chat-action-rename", cx);
        assert!(cx.debug_bounds("chat-action-rename-group").is_none());
        assert!(cx.debug_bounds("rename-sheet").is_some());
        cx.update(|window, cx| {
            let info =
                shell.read(cx).action_forms.as_ref().unwrap().1.clone();
            info.update(cx, |i, cx| {
                i.open_group_title(window, cx);
                assert!(!i.title_open);
                i.rename_field
                    .update(cx, |f, cx| f.set_value("Mine", window, cx));
                i.submit_rename(cx);
            });
        });
        assert_eq!(performed(&bridge, cx), ["Rename Mine"]);
    }

    #[gpui::test]
    fn closed_action_context_does_not_take_focus_from_new_group(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        hold_row(cx, false);
        let rename =
            cx.debug_bounds("chat-action-rename").unwrap().center();
        cx.simulate_click(rename, Default::default());
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            shell
                .read(cx)
                .new_chat
                .clone()
                .update(cx, |n, cx| n.new_group(window, cx))
        });
        cx.run_until_parked();
        bridge.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        cx.update(|window, cx| {
            let title = shell.read(cx).new_chat.read(cx).title.clone();
            assert!(title.read(cx).focus_handle(cx).is_focused(window));
        });
    }

    #[gpui::test]
    fn phone_context_invitation_result_stays_over_the_list(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (shell, bridge, cx) = phone_list(cx, &dir);
        let mut team = group("g", "Team", Rights::ALL);
        team.role = Some(im_core::group::Role::Owner);
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.chats.push(team);
            cx.notify();
        });
        cx.update(|window, cx| {
            shell.update(cx, |s, cx| {
                s.run_chat_action(
                    ChatAction::Invite,
                    "g".into(),
                    window,
                    cx,
                )
            })
        });
        cx.run_until_parked();
        let invite = cx.debug_bounds("invite-once").unwrap().center();
        cx.simulate_click(invite, Default::default());
        cx.run_until_parked();
        bridge.update(cx, |b, cx| {
            let shot = b.session.state.snapshot.clone();
            b.session.state.apply(im_app::worker::Event::Invitation(
                zeroize::Zeroizing::new(format!(
                    "tnom:{}",
                    "A".repeat(557)
                )),
                shot,
            ));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("invite-copy").is_some());
        assert!(shell.read_with(cx, |s, _| s.narrow
            == crate::model::layout::Narrow::List));
        assert_eq!(
            bridge.read_with(cx, |b, _| b
                .session
                .state
                .view_in(ViewId::MAIN)
                .active
                .clone()),
            Some("a".into())
        );
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("invite-copy").is_none());
    }

    #[gpui::test]
    fn phone_removed_group_leave_keeps_confirmation(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut removed = group("g", "Old group", 0);
        removed.setup = Setup::Expired;
        removed.role = None;
        let (_, bridge, cx) = phone(cx, &dir, removed);
        select_action("chat-action-leave", cx);
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(performed(&bridge, cx).is_empty());
        let yes = cx.debug_bounds("leave-yes").unwrap().center();
        cx.simulate_click(yes, Default::default());
        cx.run_until_parked();
        assert!(performed(&bridge, cx).iter().any(|s| s == "Leave"));
        assert!(bridge
            .read_with(cx, |b, _| { b.session.state.leave_pending("g") }));
    }

    #[gpui::test]
    fn phone_info_confirms_deletion_of_an_expired_chat(
        cx: &mut TestAppContext,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut expired = chat("d", "Deb");
        expired.setup = Setup::Expired;
        let (_, bridge, cx) = phone(cx, &dir, expired);
        assert!(cx.debug_bounds("chat-more").is_some());
        assert!(cx.debug_bounds("delete-chat").is_none());
        let header = cx.debug_bounds("chat-info-header").unwrap().center();
        cx.simulate_click(header, Default::default());
        cx.run_until_parked();
        let delete = cx.debug_bounds("delete-chat").unwrap().center();
        cx.simulate_click(delete, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
        assert!(performed(&bridge, cx).is_empty());
    }
}
