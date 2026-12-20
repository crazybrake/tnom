//! Source-bound native menus for the two iOS header buttons.

use super::{shell::Shell, PhoneMessageMenu};
use crate::model::chat_menu::{
    phone_chat_actions, phone_leave_block, ChatAction,
};
use gpui::{App, Bounds, Context, Pixels, Window};
use im_app::state::Phase;
use im_core::{client::ChatId, group::GroupKind};

#[derive(Clone, PartialEq)]
pub(super) struct HeaderMenuTarget {
    token: u64,
    slot: u32,
    chat: Option<ChatId>,
    title: String,
    bounds: Bounds<Pixels>,
    actions: u32,
    disabled: u32,
    kind: u32,
    leave_blocked: bool,
}

fn chat_action(code: u32) -> Option<ChatAction> {
    match code {
        2 => Some(ChatAction::Invite),
        3 => Some(ChatAction::InviteToServer),
        4 => Some(ChatAction::Rename),
        5 => Some(ChatAction::RenameGroup),
        6 => Some(ChatAction::ResetName),
        7 => Some(ChatAction::Leave),
        _ => None,
    }
}

impl Shell {
    pub(super) fn clear_header_menus(&mut self) {
        self.header_menus = Default::default();
    }

    fn header_menu_target(
        &self,
        slot: u32,
        window: &Window,
        cx: &App,
    ) -> Option<HeaderMenuTarget> {
        let state = &self.bridge().read(cx).session.state;
        if !crate::mobile::is_phone(cx)
            || !matches!(state.phase, Phase::Open)
            || self.bridge().read(cx).session.is_locking()
            || self
                .layers(window, cx)
                .iter()
                .any(|layer| *layer != crate::model::keys::Layer::Search)
            || self.phone_back_offset != gpui::px(0.)
            || self.phone_open_timer.is_some()
            || self.phone_chat_close.is_some()
            || self.phone_info_open.is_some()
            || self.phone_info_close.is_some()
        {
            return None;
        }
        let shown = self.layout(window, cx);
        let mut target = HeaderMenuTarget {
            token: 0,
            slot,
            chat: None,
            title: String::new(),
            bounds: Default::default(),
            actions: 0,
            disabled: 0,
            kind: 5,
            leave_blocked: false,
        };
        match slot {
            1 if shown.list => {
                target.bounds =
                    self.sidebar.read(cx).header_menu_bounds()?;
                target.title = "Chats".into();
                target.actions =
                    (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5);
                if !state.snapshot.gateways.iter().any(|g| g.can_create) {
                    target.disabled |= (1 << 1) | (1 << 2);
                }
                if state.group_creation_pending() {
                    target.disabled = target.actions;
                }
            }
            2 if shown.chat => {
                let chat = state.active_chat_of(self.view)?;
                let actions =
                    phone_chat_actions(chat, &state.snapshot.gateways);
                if actions.is_empty() {
                    return None;
                }
                target.bounds = self.header_menu_bounds.get()?;
                target.title = crate::model::chats::phone_chat_name(chat);
                target.chat = Some(chat.id.clone());
                target.kind =
                    if chat.kind == GroupKind::Group { 2 } else { 1 };
                target.actions = 1 << 1;
                for code in 2..=7 {
                    if chat_action(code)
                        .is_some_and(|action| actions.contains(&action))
                    {
                        target.actions |= 1 << code;
                    }
                }
                if state.action_pending() {
                    target.disabled = target.actions & !(1 << 1);
                }
                target.leave_blocked = phone_leave_block(chat).is_some();
                if target.leave_blocked || state.leave_pending(&chat.id) {
                    target.disabled |= 1 << 7;
                }
            }
            _ => return None,
        }
        let content = crate::mobile::content_bounds(window, cx);
        // Intersection can round an unchanged fractional f32 size.
        if target.bounds.size.width <= gpui::px(0.)
            || target.bounds.size.height <= gpui::px(0.)
            || target.bounds.origin.x < content.origin.x
            || target.bounds.origin.y < content.origin.y
            || target.bounds.right() > content.right()
            || target.bounds.bottom() > content.bottom()
        {
            return None;
        }
        Some(target)
    }

    pub(super) fn header_menu_snapshot(
        &mut self,
        slot: u32,
        window: &Window,
        cx: &App,
    ) -> Option<PhoneMessageMenu> {
        let index =
            slot.checked_sub(1).filter(|index| *index < 2)? as usize;
        let Some(mut target) = self.header_menu_target(slot, window, cx)
        else {
            self.header_menus[index] = None;
            return None;
        };
        if let Some(previous) = &self.header_menus[index] {
            target.token = previous.token;
        }
        if self.header_menus[index].as_ref() != Some(&target) {
            target.token = crate::mobile::native_menu_token();
        }
        let menu = PhoneMessageMenu {
            token: target.token,
            bounds: target.bounds,
            text: target.title.clone(),
            can_delete: false,
            chat_actions: target.actions,
            disabled_actions: target.disabled,
            kind: target.kind,
            leave_blocked: target.leave_blocked,
        };
        self.header_menus[index] = Some(target);
        Some(menu)
    }

    pub(super) fn take_settings_source(
        &mut self,
        token: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.header_menus[0].as_ref().is_some_and(|t| t.token == token)
        {
            return false;
        }
        let Some(current) = self.header_menu_snapshot(1, window, cx)
        else {
            return false;
        };
        if current.token != token
            || current.disabled_actions & (1 << 5) != 0
        {
            return false;
        }
        self.header_menus[0] = None;
        window.dismiss_virtual_keyboard();
        true
    }

    pub(super) fn header_menu_action(
        &mut self,
        token: u64,
        code: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(target) = self
            .header_menus
            .iter()
            .flatten()
            .find(|target| target.token == token)
            .cloned()
        else {
            return false;
        };
        let index = (target.slot - 1) as usize;
        if code == 0 {
            self.header_menus[index] = None;
            return true;
        }
        let Some(current) =
            self.header_menu_snapshot(target.slot, window, cx)
        else {
            return false;
        };
        if current.token != token
            || code > 7
            || current.chat_actions & (1 << code) == 0
            || current.disabled_actions & (1 << code) != 0
        {
            return false;
        }
        self.header_menus[index] = None;
        window.dismiss_virtual_keyboard();
        if target.slot == 1 {
            return self.new_chat.update(cx, |form, cx| {
                form.header_menu_action(code, window, cx)
            });
        }
        let Some(chat) = target.chat else {
            return false;
        };
        if code == 1 {
            self.open_chat(chat, window, cx);
            self.show_info(window, cx);
        } else if let Some(action) = chat_action(code) {
            self.run_chat_action(action, chat, window, cx);
        } else {
            return false;
        }
        true
    }

    pub(super) fn present_header_menu(
        &mut self,
        slot: u32,
        window: &Window,
        cx: &App,
    ) {
        if let Some(menu) = self.header_menu_snapshot(slot, window, cx) {
            crate::mobile::present_header_menu(menu.token, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::bridge::Bridge;
    use crate::model::fixtures::{chat, gateway, group, state};
    use crate::views::shell::Shell;
    use gpui::{
        px, size, AppContext, Entity, TestAppContext, VisualTestContext,
    };
    use im_app::{
        action::Action, state::Panel, view::ViewId, worker::Event,
    };
    use im_core::group::{Rights, Role};

    fn scene(
        cx: &mut TestAppContext,
        team: bool,
    ) -> (Entity<Bridge>, Entity<Shell>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_reduce_motion(true);
        });
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut selected = if team {
                group("a", "Team", Rights::ALL)
            } else {
                chat("a", "Ann")
            };
            if team {
                selected.role = Some(Role::Owner);
            }
            b.session.state = state(vec![selected, chat("b", "Bob")]);
            b.session.state.snapshot.gateways = vec![gateway(1, "One")];
            b.session.state.dispatch(Action::SelectChat("a".into()));
            b
        });
        let (shell, cx) = cx.add_window_view(|window, cx| {
            Shell::new(bridge.clone(), ViewId::MAIN, false, window, cx)
        });
        cx.simulate_resize(size(px(390.), px(700.)));
        cx.run_until_parked();
        (bridge, shell, cx)
    }

    #[gpui::test]
    fn native_settings_source_is_consumed_without_opening_a_gpui_panel(
        cx: &mut TestAppContext,
    ) {
        let (bridge, shell, cx) = scene(cx, false);
        shell.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        let menu = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(1, w, cx).unwrap()
        });
        assert!(shell.update_in(cx, |s, w, cx| s
            .take_settings_source(menu.token, w, cx)));
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::None
        )));
        assert!(!shell.update_in(cx, |s, w, cx| s
            .take_settings_source(menu.token, w, cx)));
    }

    #[gpui::test]
    fn native_header_menu_accepts_contained_fractional_bounds(
        cx: &mut TestAppContext,
    ) {
        let (_, shell, cx) = scene(cx, false);
        shell.update_in(cx, |shell, window, cx| {
            for y in [84.333_336, 94.666_664, 109.333_336] {
                let bounds = gpui::Bounds::new(
                    gpui::point(px(310.), px(y)),
                    size(px(44.), px(44.)),
                );
                shell.header_menu_bounds.set(Some(bounds));
                let menu =
                    shell.header_menu_snapshot(2, window, cx).expect(
                        "fully contained fractional trigger is visible",
                    );
                assert_eq!(menu.bounds, bounds);
                assert_ne!(menu.chat_actions & (1 << 1), 0);
            }
            let clipped = gpui::Bounds::new(
                gpui::point(px(370.), px(109.333_336)),
                size(px(44.), px(44.)),
            );
            shell.header_menu_bounds.set(Some(clipped));
            assert!(shell.header_menu_snapshot(2, window, cx).is_none());
        });
    }

    #[gpui::test]
    fn native_header_menu_keeps_token_until_source_changes(
        cx: &mut TestAppContext,
    ) {
        let (bridge, shell, cx) = scene(cx, false);
        let first = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(2, w, cx).unwrap()
        });
        let second = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(2, w, cx).unwrap()
        });
        assert_eq!(first.token, second.token);
        assert!(first.bounds.size.width >= px(44.));
        assert!(shell
            .update_in(cx, |s, w, cx| s.header_menu_snapshot(1, w, cx))
            .is_none());
        bridge.update(cx, |b, cx| {
            b.session.state.dispatch(Action::SelectChat("b".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!shell.update_in(cx, |s, w, cx| s.header_menu_action(
            first.token,
            1,
            w,
            cx
        )));
        let changed = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(2, w, cx).unwrap()
        });
        assert_ne!(first.token, changed.token);
        cx.simulate_resize(size(px(320.), px(700.)));
        cx.run_until_parked();
        assert!(!shell.update_in(cx, |s, w, cx| s.header_menu_action(
            changed.token,
            1,
            w,
            cx
        )));
    }

    #[gpui::test]
    fn native_header_menu_rechecks_group_permissions(
        cx: &mut TestAppContext,
    ) {
        let (bridge, shell, cx) = scene(cx, true);
        let first = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(2, w, cx).unwrap()
        });
        assert_ne!(first.chat_actions & (1 << 2), 0);
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            snapshot.chats[0].rights = Rights(0);
            snapshot.chats[0].role = Some(Role::Member);
            b.session.state.apply(Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!shell.update_in(cx, |s, w, cx| s.header_menu_action(
            first.token,
            2,
            w,
            cx
        )));
        let current = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(2, w, cx).unwrap()
        });
        assert_eq!(current.chat_actions & (1 << 2), 0);
        assert!(!shell.update_in(cx, |s, w, cx| s.header_menu_action(
            current.token,
            2,
            w,
            cx
        )));
    }

    #[gpui::test]
    fn native_list_menu_stays_available_during_search(
        cx: &mut TestAppContext,
    ) {
        let (_, shell, cx) = scene(cx, false);
        shell.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        shell.update_in(cx, |s, w, cx| {
            s.sidebar.update(cx, |list, cx| list.show_search(w, cx));
        });
        cx.run_until_parked();
        assert!(shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(1, w, cx).is_some()
        }));
    }

    #[gpui::test]
    fn native_list_menu_routes_settings_and_consumes_token(
        cx: &mut TestAppContext,
    ) {
        let (bridge, shell, cx) = scene(cx, false);
        shell.update(cx, |s, cx| s.back(cx));
        cx.run_until_parked();
        let menu = shell.update_in(cx, |s, w, cx| {
            s.header_menu_snapshot(1, w, cx).unwrap()
        });
        assert_eq!(menu.kind, 5);
        assert!(shell.update_in(cx, |s, w, cx| s
            .header_menu_action(menu.token, 5, w, cx)));
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Devices
        )));
        assert!(!shell.update_in(cx, |s, w, cx| s
            .header_menu_action(menu.token, 5, w, cx)));
        assert!(shell
            .update_in(cx, |s, w, cx| s.header_menu_snapshot(1, w, cx))
            .is_none());
    }
}
