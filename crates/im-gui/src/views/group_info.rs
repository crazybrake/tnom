//! The group part of the info panel: members and their menu, then the
//! sections that the own rights allow. The rules are in
//! `model::members`; this file draws them and performs the actions.
use super::info::InfoPanel;
use super::name_input;
use super::theme;
use super::{
    buttons, deferred_window_layer, field_row, form_button, form_input,
    perform_in, phone_input_layer, popup, sheet, window_layer, MenuEntry,
};
use crate::model::chat_menu::{group_invite_block, group_title_block};
use crate::model::members::{
    access_block, chat_balance, chat_registered, member_header,
    member_menu, member_rows, request_rows, role_label, row, sections,
    MemberAction, MemberRow, RequestRow,
};
use gpui::{
    anchored, canvas, deferred, div, point, prelude::FluentBuilder, px,
    AnyElement, Bounds, Context, DismissEvent, Div, Entity, FocusHandle,
    Focusable, InteractiveElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point,
    StatefulInteractiveElement, Styled, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::checkbox::Checkbox;
use gpui_component::menu::PopupMenu;
use gpui_component::{ActiveTheme, Disableable, Sizable};
use im_app::action::Action;
use im_app::commands::{
    LINK_DAYS, LINK_USES, MAX_LINK_DAYS, MAX_LINK_USES,
};
use im_app::state::restored_goes;
use im_app::text::clean_text;
use im_app::time::day;
use im_core::client::{AccessProblem, ChatView, GroupProblem};
use im_core::group::extension::{MAX_OWN_NAME, MAX_TITLE};
use im_core::group::{GroupKind, InviteKind};
use im_core::group::{MemberId, Rights, Role};

/// The fixed rule of a link, in the link form.
const LINK_RULE: &str = "Each join needs approval by an owner or admin";

/// The rights of the admin role that an owner can change.
pub(super) const ADMIN_RIGHTS: [(u8, &str); 6] = [
    (Rights::SEND, "Send messages"),
    (Rights::INVITE, "Invite and answer requests"),
    (Rights::REMOVE, "Remove members"),
    (Rights::DELETE, "Delete messages of others"),
    (Rights::GRANT, "Change roles"),
    (Rights::EDIT, "Edit the group title"),
];
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The state of the group part of one info panel.
pub(crate) struct GroupUi {
    menu: Option<(MemberId, Entity<PopupMenu>, Point<Pixels>)>,
    pub(crate) native_member: Option<super::member_menu::MemberTarget>,
    pub(crate) painted_members: Rc<RefCell<Vec<(MemberId, gpui::Hitbox)>>>,
    pub(crate) cursor: Option<usize>,
    alias_for: Option<MemberId>,
    remove: Option<MemberId>,
    /// The member who gets the owner role after a confirmation.
    transfer: Option<MemberId>,
    /// The member of the member sheet.
    pub(crate) sheet_member: Option<MemberId>,
    member_focus: Option<FocusHandle>,
    pub(crate) focus: FocusHandle,
    /// The member row at the cursor writes its place here at each frame.
    cursor_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl GroupUi {
    pub(crate) fn new(focus: FocusHandle) -> Self {
        Self {
            menu: None,
            native_member: None,
            painted_members: Rc::default(),
            cursor: None,
            alias_for: None,
            remove: None,
            transfer: None,
            sheet_member: None,
            member_focus: None,
            focus,
            cursor_bounds: Rc::default(),
        }
    }
}

impl InfoPanel {
    fn group_chat<'a>(&self, cx: &'a gpui::App) -> Option<&'a ChatView> {
        let state = &self.bridge().read(cx).session.state;
        state.active_chat_of(self.view())
    }

    fn rows(&self, cx: &gpui::App) -> Vec<MemberRow> {
        self.group_chat(cx).map(member_rows).unwrap_or_default()
    }

    fn knows(&self, member: &MemberId, cx: &gpui::App) -> bool {
        self.group_chat(cx).is_some_and(|chat| {
            chat.members.iter().any(|m| &m.id == member)
        })
    }

    /// The member of the open menu.
    #[cfg(test)]
    pub(crate) fn member_menu_of(&self) -> Option<MemberId> {
        self.group.menu.as_ref().map(|(id, _, _)| id.clone())
    }

    /// True while a sheet or a menu of the group part is open.
    pub(crate) fn has_dialog(&self) -> bool {
        self.group.menu.is_some()
            || self.group.alias_for.is_some()
            || self.group.remove.is_some()
            || self.group.transfer.is_some()
            || self.group.sheet_member.is_some()
            || self.link_open
            || self.invite_open
            || self.title_open
            || self.leave_open
            || self.rename_open
    }

    pub(crate) fn is_group(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx).is_some_and(|chat| {
            chat.kind == im_core::group::GroupKind::Group
        })
    }

    /// Esc: the top sheet or menu of the group part closes.
    pub(crate) fn close_dialog(&mut self, cx: &mut Context<Self>) {
        if self.group.remove.is_some() {
            self.end_removal(cx);
        }
        if self.group.menu.take().is_none()
            && self.group.alias_for.take().is_none()
            && self.group.remove.take().is_none()
            && self.group.transfer.take().is_none()
            && self.group.sheet_member.take().is_none()
            && !std::mem::take(&mut self.link_open)
            && !std::mem::take(&mut self.invite_open)
            && !std::mem::take(&mut self.title_open)
            && !std::mem::take(&mut self.rename_open)
        {
            self.leave_open = false;
        }
        self.refocus = true;
        cx.notify();
    }

    pub(crate) fn native_member_identity(
        &self,
        token: u64,
    ) -> Option<MemberId> {
        self.group
            .native_member
            .as_ref()
            .filter(|t| t.snapshot.token == token)
            .map(|t| t.member.clone())
    }

    pub(crate) fn has_native_member_token(&self, token: u64) -> bool {
        self.group
            .native_member
            .as_ref()
            .is_some_and(|t| t.snapshot.token == token)
    }

    pub(crate) fn native_member_snapshot(
        &self,
        token: u64,
        _window: &Window,
        cx: &gpui::App,
    ) -> Option<super::PhoneMessageMenu> {
        let target = self.group.native_member.as_ref()?;
        if target.snapshot.token != token
            || !target
                .valid(&self.bridge().read(cx).session.state, self.view())
            || !self.group.painted_members.borrow().iter().any(
                |(id, h)| {
                    *id == target.member
                        && h.bounds.intersect(&h.content_mask.bounds)
                            == target.snapshot.bounds
                },
            )
        {
            return None;
        }
        Some(target.snapshot.clone())
    }

    pub(crate) fn native_member_prepare(
        &mut self,
        at: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<super::PhoneMessageMenu> {
        let (member, bounds) = self
            .group
            .painted_members
            .borrow()
            .iter()
            .find(|(_, hit)| hit.is_hovered_at(at, window))
            .map(|(id, h)| {
                (id.clone(), h.bounds.intersect(&h.content_mask.bounds))
            })?;
        let target = super::member_menu::MemberTarget::new(
            &self.bridge().read(cx).session.state,
            self.view(),
            member,
            bounds,
        )?;
        let snapshot = target.snapshot.clone();
        self.group.native_member = Some(target);
        Some(snapshot)
    }

    pub(crate) fn native_member_action(
        &mut self,
        token: u64,
        action: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.has_native_member_token(token) {
            return false;
        }
        if action == 0 {
            self.group.native_member = None;
            return true;
        }
        let target = self.group.native_member.as_ref().unwrap();
        let Some(action) = target.action(
            action,
            &self.bridge().read(cx).session.state,
            self.view(),
        ) else {
            return false;
        };
        let target = self.group.native_member.take().unwrap();
        self.choose_member(target.member, action, window, cx);
        true
    }

    pub(crate) fn open_member_menu(
        &mut self,
        member: MemberId,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::native_member_menus(cx) {
            let bounds = self
                .group
                .painted_members
                .borrow()
                .iter()
                .find(|(id, _)| *id == member)
                .map(|(_, h)| h.bounds.intersect(&h.content_mask.bounds));
            if let Some(bounds) = bounds {
                if let Some(target) = super::member_menu::MemberTarget::new(
                    &self.bridge().read(cx).session.state,
                    self.view(),
                    member,
                    bounds,
                ) {
                    let token = target.snapshot.token;
                    self.group.native_member = Some(target);
                    crate::mobile::present_member_menu(token, cx);
                }
            }
            return;
        }
        let Some(chat) = self.group_chat(cx) else {
            return;
        };
        let rows = member_rows(chat);
        let Some(row) = rows.iter().find(|r| r.id == member) else {
            return;
        };
        let actions = member_menu(chat, row);
        if actions.is_empty() {
            return;
        }
        let balance = chat_balance(
            &self.bridge().read(cx).session.state.snapshot.gateways,
            chat,
        );
        let registered = chat_registered(
            &self.bridge().read(cx).session.state.snapshot.gateways,
            chat,
        );
        let blocks: Vec<_> = actions
            .iter()
            .map(|action| access_block(row, *action, balance, registered))
            .collect();
        let panel = cx.weak_entity();
        let entries = actions
            .into_iter()
            .zip(blocks)
            .map(|(action, block)| {
                if let Some(reason) = block {
                    return MenuEntry::Label(format!(
                        "{} ({reason})",
                        action.label()
                    ));
                }
                let (panel, member) = (panel.clone(), member.clone());
                MenuEntry::Item(
                    action.label(),
                    Rc::new(move |window, cx| {
                        let member = member.clone();
                        let _ = panel.update(cx, |info, cx| {
                            info.choose_member(member, action, window, cx)
                        });
                    }),
                )
            })
            .collect();
        let menu = popup(entries, window, cx);
        self.keep(cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.group.menu = None;
            this.refocus = true;
            cx.notify();
        }));
        menu.focus_handle(cx).focus(window, cx);
        self.group.menu = Some((member, menu, at));
        cx.notify();
    }

    /// Runs a menu item. A member that is gone now gets nothing.
    pub(crate) fn choose_member(
        &mut self,
        member: MemberId,
        action: MemberAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.group.menu = None;
        if !self.knows(&member, cx) {
            cx.notify();
            return;
        }
        let (bridge, view) = (self.bridge().clone(), self.view());
        match action {
            MemberAction::Verify => {
                self.group.sheet_member = None;
                perform_in(
                    &bridge,
                    view,
                    Action::ShowVerifyMember(member),
                    cx,
                );
            }
            MemberAction::Role(Role::Owner) => {
                self.group.transfer = Some(member)
            }
            MemberAction::Role(role) => perform_in(
                &bridge,
                view,
                Action::SetRoleOf(member, role),
                cx,
            ),
            MemberAction::Remove => self.group.remove = Some(member),
            MemberAction::AskAccess => {
                perform_in(&bridge, view, Action::AskAccessOf(member), cx)
            }
            MemberAction::OfferAccess => perform_in(
                &bridge,
                view,
                Action::OfferAccessOf(member),
                cx,
            ),
            MemberAction::RemoveAlias => perform_in(
                &bridge,
                view,
                Action::AliasOf(member, None),
                cx,
            ),
            MemberAction::More => {
                let alias = self
                    .group_chat(cx)
                    .and_then(|c| {
                        c.members.iter().find(|m| m.id == member)
                    })
                    .and_then(|m| m.alias.clone())
                    .unwrap_or_default();
                self.alias.update(cx, |field, cx| {
                    field.set_value(alias, window, cx)
                });
                self.group.sheet_member = Some(member);
                if crate::mobile::is_phone(cx) {
                    let focus = cx.focus_handle();
                    focus.focus(window, cx);
                    self.group.member_focus = Some(focus);
                    let editable =
                        self.group_chat(cx).is_some_and(|chat| {
                            chat.members.iter().any(|m| {
                                self.group.sheet_member.as_ref()
                                    == Some(&m.id)
                                    && !m.own
                            })
                        });
                    if editable {
                        self.alias.update(cx, |field, cx| {
                            field.focus(window, cx)
                        });
                        window.request_virtual_keyboard();
                    }
                }
            }
            MemberAction::SetAlias => {
                let alias = self
                    .group_chat(cx)
                    .and_then(|c| {
                        c.members.iter().find(|m| m.id == member)
                    })
                    .and_then(|m| m.alias.clone())
                    .unwrap_or_default();
                self.alias.update(cx, |field, cx| {
                    field.set_value(alias, window, cx);
                    field.focus(window, cx);
                });
                self.group.alias_for = Some(member);
                if crate::mobile::is_phone(cx) {
                    window.request_virtual_keyboard();
                }
            }
        }
        cx.notify();
    }

    /// The Set button of the member sheet; an empty field removes the
    /// alias.
    pub(crate) fn submit_sheet_alias(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.group.sheet_member.clone() else {
            return;
        };
        if !self.knows(&member, cx) {
            return;
        }
        let text = self.alias.read(cx).value().trim().to_owned();
        let alias = (!text.is_empty()).then_some(text);
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::AliasOf(member, alias), cx);
        cx.notify();
    }

    fn dismiss_member_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.group.sheet_member.is_none()
            || self.group.menu.is_some()
            || self.group.alias_for.is_some()
            || self.group.remove.is_some()
            || self.group.transfer.is_some()
        {
            return false;
        }
        window.dismiss_virtual_keyboard();
        self.group.sheet_member = None;
        self.refocus = true;
        cx.notify();
        true
    }

    /// The member sheet: names, alias, role, verification, and remove.
    fn member_sheet(
        &self,
        member: &MemberId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let chat = self.group_chat(cx)?;
        let found = chat.members.iter().find(|m| &m.id == member)?;
        let actions = member_menu(chat, &row(found));
        let muted = cx.theme().muted_foreground;
        let small =
            |text: String| div().text_sm().text_color(muted).child(text);
        let header = member_header(found);
        let close = super::sheet_close("member-close", cx).on_click(
            cx.listener(|this, _, window, cx| {
                if crate::mobile::is_phone(cx) {
                    window.dismiss_virtual_keyboard();
                }
                this.group.sheet_member = None;
                this.refocus = true;
                cx.notify();
            }),
        );
        let phone = crate::mobile::is_phone(cx);
        let (card, close) = if phone {
            (sheet(&header[0], cx), None)
        } else {
            super::sheet_with_close(&header[0], close, cx)
        };
        let mut card = card
            .debug_selector(|| "member-sheet".into())
            .children(header[1..].iter().cloned().map(small))
            .when(!found.own, |card| {
                card.child(small("Alias, only on this device".into()))
                    .child(field_row(
                        name_input(&self.alias, MAX_OWN_NAME, cx),
                        form_button("sheet-alias", cx)
                            .debug_selector(|| "sheet-alias".into())
                            .label("Set")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_sheet_alias(cx)
                            })),
                    ))
            });
        let mut role =
            div().flex().flex_wrap().items_center().gap_2().child(
                div()
                    .flex_1()
                    .child(format!("Role: {}", role_label(found.role))),
            );
        let mut verify = div().flex().items_center().gap_2().child(
            div().flex_1().child(if found.verified {
                "Verified"
            } else {
                "Not verified"
            }),
        );
        let mut remove = None;
        for action in actions {
            let id = member.clone();
            let pick = cx.listener(move |this, _, window, cx| {
                this.choose_member(id.clone(), action, window, cx)
            });
            let button =
                form_button(action.label(), cx).label(action.label());
            match action {
                MemberAction::Role(_) => {
                    role = role.child(button.small().on_click(pick))
                }
                MemberAction::Verify => {
                    verify = verify.child(button.on_click(pick))
                }
                MemberAction::Remove => {
                    remove = Some(
                        button
                            .danger()
                            .label("Remove from group")
                            .on_click(pick),
                    )
                }
                _ => {}
            }
        }
        card =
            card.child(role).when(!found.own, |card| card.child(verify));
        let mut end = buttons(cx);
        if let Some(remove) = remove {
            end = end.child(remove);
        }
        card = card.child(end.children(close));
        if phone {
            card = card
                .when_some(self.group.member_focus.as_ref(), |card, f| {
                    card.track_focus(f)
                })
                .on_key_down(cx.listener(
                    |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape"
                            && this.dismiss_member_sheet(window, cx)
                        {
                            cx.stop_propagation();
                        }
                    },
                ));
            card = super::dismiss_form_outside(
                card,
                "member-card",
                cx,
                cx.listener(|this, _, window, cx| {
                    this.dismiss_member_sheet(window, cx);
                }),
            );
        }
        Some(window_layer(card, window, cx))
    }

    pub(crate) fn confirm_remove(
        &mut self,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(member) = self.group.remove.take() {
            if yes && self.knows(&member, cx) {
                let (bridge, view) = (self.bridge().clone(), self.view());
                let action = Action::RemoveMember(member.clone());
                perform_in(&bridge, view, action, cx);
                if self.removal_question(&member, cx).is_some() {
                    // nobody left: the sheet asks one more time
                    perform_in(&bridge, view, Action::DismissNotice, cx);
                    self.group.remove = Some(member);
                } else {
                    // the member goes, and its sheet with it.
                    self.group.sheet_member = None;
                }
            } else {
                self.end_removal(cx);
            }
        }
        self.refocus = true;
        cx.notify();
    }

    /// The question of a removal that waits for its second press.
    fn removal_question(
        &self,
        member: &MemberId,
        cx: &gpui::App,
    ) -> Option<String> {
        let state = &self.bridge().read(cx).session.state;
        let (asked, text) = state.removal_question(self.view())?;
        (asked == *member).then_some(text)
    }

    /// Ends the question, so that the next removal asks again.
    fn end_removal(&mut self, cx: &mut Context<Self>) {
        let (bridge, view) = (self.bridge().clone(), self.view());
        let state = &bridge.read(cx).session.state;
        if state.removal_question(view).is_some() {
            for action in [Action::ClosePanel, Action::DismissNotice] {
                perform_in(&bridge, view, action, cx);
            }
        }
    }

    /// The text of the owner transfer confirmation.
    pub(crate) fn transfer_text(&self, cx: &gpui::App) -> String {
        let name = self
            .group
            .transfer
            .as_ref()
            .and_then(|id| self.rows(cx).into_iter().find(|r| &r.id == id))
            .map(|row| row.title)
            .unwrap_or_default();
        format!(
            "{name} becomes the owner of the group. You become an admin, \
             and only the new owner can give the role back."
        )
    }

    pub(crate) fn confirm_transfer(
        &mut self,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(member) = self.group.transfer.take() {
            if yes && self.knows(&member, cx) {
                let (bridge, view) = (self.bridge().clone(), self.view());
                let action = Action::SetRoleOf(member, Role::Owner);
                perform_in(&bridge, view, action, cx);
            }
        }
        self.refocus = true;
        cx.notify();
    }

    /// Sets the alias of the member; an empty field removes it.
    pub(crate) fn submit_alias(&mut self, cx: &mut Context<Self>) {
        let Some(member) = self.group.alias_for.take() else {
            return;
        };
        let text = self.alias.read(cx).value().trim().to_owned();
        let alias = (!text.is_empty()).then_some(text);
        if self.knows(&member, cx) {
            let (bridge, view) = (self.bridge().clone(), self.view());
            perform_in(&bridge, view, Action::AliasOf(member, alias), cx);
        }
        self.refocus = true;
        cx.notify();
    }

    fn can_invite(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx)
            .is_some_and(|chat| group_invite_block(chat).is_none())
    }

    pub(crate) fn open_group_invite(&mut self, cx: &mut Context<Self>) {
        if self.can_invite(cx) {
            self.invite_open = true;
            cx.notify();
        }
    }

    fn close_group_invite(&mut self, cx: &mut Context<Self>) {
        self.invite_open = false;
        self.refocus = true;
        cx.notify();
    }

    /// A one-time code; the invitation sheet shows it with a QR code.
    pub(crate) fn invite(&mut self, cx: &mut Context<Self>) {
        if self.invite_open {
            self.close_group_invite(cx);
            if !self.can_invite(cx) {
                return;
            }
        }
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Invite, cx);
    }

    pub(crate) fn open_link_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.invite_open && !self.can_invite(cx) {
            self.close_group_invite(cx);
            return;
        }
        let (uses, days) = (LINK_USES.to_string(), LINK_DAYS.to_string());
        self.link_uses.update(cx, |field, cx| {
            field.set_value(uses, window, cx);
            field.focus(window, cx);
        });
        self.link_days
            .update(cx, |field, cx| field.set_value(days, window, cx));
        self.link_error = None;
        self.link_open = true;
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    /// The same limits as `/link`: 1 to 1000 uses, 1 to 30 days.
    pub(crate) fn submit_link(&mut self, cx: &mut Context<Self>) {
        if self.invite_open && !self.can_invite(cx) {
            self.link_open = false;
            self.close_group_invite(cx);
            return;
        }
        let number =
            |field: &Entity<gpui_component::input::InputState>| {
                field.read(cx).value().trim().parse::<u32>().ok()
            };
        let (uses, days) =
            (number(&self.link_uses), number(&self.link_days));
        let uses = uses.filter(|n| (1..=MAX_LINK_USES).contains(n));
        let days = days.filter(|n| (1..=MAX_LINK_DAYS).contains(n));
        let (Some(uses), Some(days)) = (uses, days) else {
            self.link_error = Some("Uses: 1 to 1000; days: 1 to 30");
            cx.notify();
            return;
        };
        self.link_open = false;
        self.invite_open = false;
        self.refocus = true;
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Link { uses, days }, cx);
        cx.notify();
    }

    // The core numbers the rows from 1, in the order of the snapshot.
    pub(crate) fn revoke_row(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Revoke(index + 1), cx);
    }

    pub(crate) fn approve_row(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Approve(index + 1), cx);
    }

    pub(crate) fn reject_row(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Reject(index + 1), cx);
    }

    fn invite_options(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap(theme::tokens().space[1])
            .child(
                form_button("invite-once", cx)
                    .debug_selector(|| "invite-once".into())
                    .label("One-time code")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.invite(cx)),
                    ),
            )
            .child(
                form_button("invite-link", cx)
                    .debug_selector(|| "invite-link".into())
                    .label("Link...")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_link_form(window, cx)
                    })),
            )
    }

    fn invite_part(&self, panel: Div, cx: &mut Context<Self>) -> Div {
        let Some(chat) = self.group_chat(cx) else {
            return panel;
        };
        let shown = sections(chat);
        if shown.no_access {
            let muted = cx.theme().muted_foreground;
            return panel.child(
                div()
                    .debug_selector(|| "invite-no-access".into())
                    .text_sm()
                    .text_color(muted)
                    .child(AccessProblem::NoAccess.description()),
            );
        }
        if !shown.invite {
            return panel;
        }
        let invites: Vec<(usize, String)> = chat
            .invites
            .iter()
            .enumerate()
            .map(|(index, invite)| {
                let kind = match invite.kind {
                    InviteKind::Once => "one-time code",
                    InviteKind::Link => "link",
                };
                let approval =
                    if invite.approval { ", approval" } else { "" };
                let text = format!(
                    "{kind}, {} uses left, until {}{approval}",
                    invite.uses_left,
                    day(invite.expires_at)
                );
                (index, text)
            })
            .collect();
        let requests: Vec<(usize, RequestRow)> =
            request_rows(chat).into_iter().enumerate().collect();
        let t = theme::tokens();
        let muted = cx.theme().muted_foreground;
        let label =
            |text: String| div().text_sm().text_color(muted).child(text);
        let mut panel = panel;
        if !crate::mobile::is_phone(cx) {
            panel = panel
                .child(label("Invite".into()))
                .child(self.invite_options(cx));
        }
        if !invites.is_empty() {
            panel = panel
                .child(label(format!("Invitations ({})", invites.len())));
            for (index, text) in invites {
                panel = panel.child(
                    div()
                        .debug_selector(move || format!("invite-{index}"))
                        .flex()
                        .items_center()
                        .gap(t.space[1])
                        .child(
                            div().flex_1().min_w_0().text_sm().child(text),
                        )
                        .child(
                            div()
                                .flex_none()
                                .debug_selector(move || {
                                    format!("revoke-{index}")
                                })
                                .child(
                                    form_button(("revoke", index), cx)
                                        .ghost()
                                        .label("Revoke")
                                        .on_click(cx.listener(
                                            move |this, _, _, cx| {
                                                this.revoke_row(index, cx)
                                            },
                                        )),
                                ),
                        ),
                );
            }
        }
        if !requests.is_empty() && self.decides(cx) {
            panel = panel
                .child(label(format!("Requests ({})", requests.len())));
            for (index, row) in requests {
                panel = panel.child(
                    div()
                        .debug_selector(move || format!("request-{index}"))
                        .flex()
                        .items_center()
                        .gap(t.space[1])
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(row.name))
                                .children(row.note.map(|note| {
                                    div()
                                        .text_sm()
                                        .text_color(muted)
                                        .child(note)
                                }))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(muted)
                                        .child(row.code),
                                ),
                        )
                        .child(
                            form_button(("approve", index), cx)
                                .primary()
                                .label("Approve")
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.approve_row(index, cx)
                                    },
                                )),
                        )
                        .child(
                            form_button(("reject", index), cx)
                                .ghost()
                                .label("Reject")
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.reject_row(index, cx)
                                    },
                                )),
                        ),
                );
            }
        }
        panel
    }

    pub(crate) fn open_group_title(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.group_chat(cx) else {
            return;
        };
        if group_title_block(chat).is_some()
            || (crate::mobile::is_phone(cx)
                && chat.role != Some(Role::Owner))
        {
            return;
        }
        let title = clean_text(&chat.title);
        self.title.update(cx, |field, cx| {
            field.set_value(title, window, cx);
            field.focus(window, cx);
        });
        self.title_open = true;
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    fn close_group_title(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        self.title_open = false;
        self.refocus = true;
        cx.notify();
    }

    /// Sets the group title for all members.
    pub(crate) fn submit_title(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if (self.title_open || crate::mobile::is_phone(cx))
            && self.group_chat(cx).is_none_or(|chat| {
                group_title_block(chat).is_some()
                    || (crate::mobile::is_phone(cx)
                        && chat.role != Some(Role::Owner))
            })
        {
            self.close_group_title(window, cx);
            return;
        }
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return;
        }
        if self.title_open {
            self.close_group_title(window, cx);
        }
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Title(title), cx);
    }

    /// Adds or takes away one right of the admin role.
    pub(crate) fn set_admin_right(
        &mut self,
        right: u8,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        // each change sends a full mask from the snapshot; a second one
        // before the next snapshot would undo the first.
        let generation = self.bridge().read(cx).session.state.generation();
        if self.rights_at == Some(generation) {
            return;
        }
        self.rights_at = Some(generation);
        let (bridge, view) = (self.bridge().clone(), self.view());
        perform_in(&bridge, view, Action::Rights(vec![(on, right)]), cx);
    }

    /// An owner, or an admin with `invite`, decides the requests.
    pub(crate) fn decides(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx).is_some_and(im_app::state::approver)
    }

    pub(crate) fn ask_leave(&mut self, cx: &mut Context<Self>) {
        self.leave_open = true;
        cx.notify();
    }

    pub(crate) fn confirm_leave(
        &mut self,
        yes: bool,
        cx: &mut Context<Self>,
    ) {
        let open = std::mem::take(&mut self.leave_open);
        if open && yes {
            let (bridge, view) = (self.bridge().clone(), self.view());
            perform_in(
                &bridge,
                view,
                Action::Leave { confirmed: true },
                cx,
            );
        }
        self.refocus = true;
        cx.notify();
    }

    fn direct(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx)
            .is_some_and(|chat| chat.kind == GroupKind::Direct)
    }

    fn restored(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx).is_some_and(|chat| chat.restored)
    }

    fn owner_must_transfer(&self, cx: &gpui::App) -> bool {
        self.group_chat(cx).is_some_and(|chat| {
            crate::model::chat_menu::phone_leave_block(chat).is_some()
        })
    }

    pub(crate) fn leave_button(&self, cx: &mut Context<Self>) -> Div {
        let phone = crate::mobile::is_phone(cx);
        let blocked = phone && self.owner_must_transfer(cx);
        let leaving = self.group_chat(cx).is_some_and(|chat| {
            self.bridge().read(cx).session.state.leave_pending(&chat.id)
        });
        let (id, label) = match (self.direct(cx), phone) {
            _ if self.restored(cx) => {
                ("delete-chat", "Delete from this device")
            }
            (true, true) => ("delete-chat", "Delete chat"),
            (true, false) => ("delete-chat", "Delete the chat"),
            (false, true) => ("leave", "Leave group"),
            (false, false) => ("leave", "Leave the group"),
        };
        div()
            .pt(theme::tokens().space[2])
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .when(blocked, |row| {
                row.child(
                    div()
                        .debug_selector(|| "leave-owner-reason".into())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(GroupProblem::OwnerMustStay.description()),
                )
            })
            .child(
                form_button(id, cx)
                    .danger()
                    .label(if leaving { "Leaving…" } else { label })
                    .disabled(leaving || blocked)
                    .debug_selector(move || id.into())
                    .on_click(
                        cx.listener(|this, _, _, cx| this.ask_leave(cx)),
                    ),
            )
    }

    /// The title of the leave confirmation.
    pub(crate) fn leave_title(&self, cx: &gpui::App) -> &'static str {
        if self.restored(cx) {
            "Delete the old messages?"
        } else if self.direct(cx) {
            "Delete the chat?"
        } else {
            "Leave the group?"
        }
    }

    /// The text of the leave confirmation; an owner gets a hint first.
    pub(crate) fn leave_text(&self, cx: &gpui::App) -> String {
        if self.restored(cx) {
            let chat = self.group_chat(cx);
            return chat
                .map_or(im_app::state::RESTORED_GOES, restored_goes)
                .to_owned();
        }
        let note = {
            let state = &self.bridge().read(cx).session.state;
            im_app::onboard::all_devices_note(&state.snapshot.devices)
        };
        if self.direct(cx) {
            return format!(
                "The chat and its history go from this device. The \
                 other person sees that you left, and cannot write to \
                 you in this chat again.{note}"
            );
        }
        let mut text = String::from(
            "You stop getting the messages of this group. To come back, \
             you need a new invitation.",
        );
        text.push_str(note);
        if self.owner_must_transfer(cx) {
            text.push_str(
                " Give the owner role to another member first, so that \
                 the group keeps an owner.",
            );
        }
        text
    }

    pub(super) fn admin_part(
        &self,
        panel: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(chat) = self.group_chat(cx) else {
            return panel;
        };
        let shown = sections(chat);
        let current = chat.admin_rights;
        let mut panel = panel;
        if shown.admin_rights {
            let muted = cx.theme().muted_foreground;
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .debug_selector(|| "admin-rights".into())
                    .child("Rights of the admin role"),
            );
            for (right, name) in ADMIN_RIGHTS {
                panel = panel.child(
                    Checkbox::new(("admin-right", right as usize))
                        .label(name)
                        .checked(current.has(right))
                        .on_click(cx.listener(
                            move |this, checked: &bool, _, cx| {
                                this.set_admin_right(right, *checked, cx)
                            },
                        )),
                );
            }
        }
        panel
    }

    // Up and Down move in the members; Enter and Shift-F10 open the
    // menu of the member at the cursor, under its row.
    fn member_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.rows(cx).len();
        if count == 0 {
            return;
        }
        let stroke = &event.keystroke;
        let at = self.group.cursor;
        match (stroke.key.as_str(), stroke.modifiers.shift) {
            ("up", false) => {
                self.group.cursor =
                    Some(at.map_or(0, |at| at.saturating_sub(1)));
            }
            ("down", false) => {
                self.group.cursor =
                    Some(at.map_or(0, |at| (at + 1).min(count - 1)));
            }
            ("enter", false) | ("f10", true) => {
                let rows = self.rows(cx);
                let Some(row) = at.and_then(|at| rows.get(at)) else {
                    return;
                };
                let place = self
                    .group
                    .cursor_bounds
                    .get()
                    .map_or(point(px(16.), px(120.)), |b| b.bottom_left());
                self.open_member_menu(row.id.clone(), place, window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The members section, the group sheets, and the member menu.
    pub(crate) fn group_part(
        &mut self,
        panel: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.group.painted_members.borrow_mut().clear();
        let rows = self.rows(cx);
        let t = theme::text_tokens(cx);
        let theme = cx.theme();
        let (muted, ring) = (theme.muted_foreground, theme.ring);
        let phone = crate::mobile::is_phone(cx);
        let focused = !phone && self.group.focus.is_focused(window);
        let mut list = div()
            .id("members")
            .tab_stop(true)
            .track_focus(&self.group.focus)
            .flex()
            .flex_col()
            .gap_1()
            .on_key_down(cx.listener(
                |this, event: &KeyDownEvent, window, cx| {
                    this.member_key(event, window, cx)
                },
            ));
        for (index, row) in rows.iter().enumerate() {
            let at_cursor = focused && self.group.cursor == Some(index);
            let id = row.id.clone();
            let right_click = id.clone();
            let mut line = div()
                .id(("member", index))
                .debug_selector(|| format!("member-{index}"))
                .relative()
                .flex()
                .items_center()
                .gap(t.space[1])
                .px(t.space[1])
                .py(t.space[0])
                .rounded(t.radius_small)
                .child(theme::avatar(&row.title, &row.id.0 .0, px(28.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        .gap_x_1()
                        .child(
                            div()
                                .min_w_0()
                                .max_w_full()
                                .text_size(t.text_body)
                                .child(row.title.clone()),
                        )
                        .when_some(row.hint.clone(), |line, hint| {
                            line.child(super::name_hint(
                                &hint,
                                t.text_body,
                                cx,
                            ))
                        }),
                )
                .child(
                    div()
                        .text_size(t.text_small)
                        .text_color(muted)
                        .child(role_label(row.role)),
                )
                .when(row.verified, |line| line.child("✓"))
                .when(!phone, |line| {
                    line.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.group.cursor = Some(index);
                            cx.notify();
                        }),
                    )
                })
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(
                        move |this, event: &MouseDownEvent, window, cx| {
                            this.open_member_menu(
                                right_click.clone(),
                                event.position,
                                window,
                                cx,
                            )
                        },
                    ),
                );
            if phone {
                let member = id.clone();
                line = line.on_click(cx.listener(
                    move |this, _, window, cx| {
                        if crate::mobile::native_member_menus(cx) {
                            this.open_member_menu(
                                member.clone(),
                                window.mouse_position(),
                                window,
                                cx,
                            );
                        } else {
                            this.choose_member(
                                member.clone(),
                                MemberAction::More,
                                window,
                                cx,
                            );
                        }
                    },
                ));
                if !row.own
                    && !self.has_dialog()
                    && !crate::mobile::native_member_menus(cx)
                {
                    let info = cx.weak_entity();
                    line = line.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                let mask = window.content_mask().bounds;
                                window.on_mouse_event(
                                    move |event: &gpui::LongPressEvent, phase, window, cx| {
                                        if phase.bubble()
                                            && event.phase == gpui::TouchPhase::Started
                                            && bounds.contains(&event.position)
                                            && mask.contains(&event.position)
                                            && !window.default_prevented()
                                        {
                                            window.prevent_default();
                                            cx.stop_propagation();
                                            window.dismiss_virtual_keyboard();
                                            let _ = info.update(cx, |info, cx| {
                                                info.open_member_menu(
                                                    id.clone(), event.position, window, cx,
                                                );
                                            });
                                        }
                                    },
                                );
                            },
                        )
                        .absolute()
                        .inset_0(),
                    );
                }
            }
            if phone {
                let (painted, member) =
                    (self.group.painted_members.clone(), row.id.clone());
                line = line.child(
                    canvas(
                        |bounds, window, _| {
                            window.insert_hitbox(
                                bounds,
                                gpui::HitboxBehavior::Normal,
                            )
                        },
                        move |_, hitbox, _, _| {
                            painted
                                .borrow_mut()
                                .push((member.clone(), hitbox));
                        },
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            if at_cursor {
                let place = self.group.cursor_bounds.clone();
                line = line.border_2().border_color(ring).child(
                    canvas(
                        move |b, _, _| place.set(Some(b)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            list = list.child(line);
        }
        let count = rows.len();
        let panel = panel
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .debug_selector(|| "members-title".into())
                    .child(format!("Members ({count})")),
            )
            .child(list);
        let panel = self.invite_part(panel, cx);
        let mut panel = if phone {
            panel
        } else {
            self.admin_part(panel, cx).child(self.leave_button(cx))
        };
        if let Some((_, menu, at)) = &self.group.menu {
            if phone {
                panel = panel.child(super::phone_context_layer(
                    menu.clone(),
                    window,
                    cx,
                ));
            } else {
                let menu = anchored()
                    .position(*at)
                    .snap_to_window()
                    .child(menu.clone());
                panel = panel.child(deferred(menu));
            }
        }

        panel
    }

    /// Asks before a member goes. In a group with no proof the first
    /// press removes nobody: the reason and a second button follow.
    fn remove_sheet(
        &self,
        member: &MemberId,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().muted_foreground;
        let no = form_button("remove-cancel", cx)
            .debug_selector(|| "remove-cancel".into())
            .label("Cancel")
            .on_click(cx.listener(|this, _, _, cx| {
                this.confirm_remove(false, cx)
            }));
        let question = self.removal_question(member, cx);
        let (text, yes) = if let Some(question) = question {
            let text = div()
                .debug_selector(|| "remove-question".into())
                .child(question);
            let yes = form_button("remove-anyway", cx)
                .debug_selector(|| "remove-anyway".into())
                .label(im_app::recovery::REMOVE_ANYWAY)
                .on_click(cx.listener(
                    |this, event: &gpui::ClickEvent, _, cx| {
                        // a double click is one answer
                        if event.click_count() < 2 {
                            this.confirm_remove(true, cx)
                        }
                    },
                ));
            (text, yes)
        } else {
            let rows = self.rows(cx);
            let row = rows.into_iter().find(|row| row.id == *member);
            let name = row.map(|row| row.title).unwrap_or_default();
            let text = div().text_color(muted).child(format!(
                "{name} leaves the group for each member."
            ));
            let yes = form_button("remove-yes", cx)
                .debug_selector(|| "remove-yes".into())
                .label("Remove")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.confirm_remove(true, cx)
                }));
            (text, yes)
        };
        sheet("Remove the member?", cx)
            .child(text.text_sm())
            .child(buttons(cx).child(no).child(yes.danger()))
    }

    /// The sheets of the group part, at the window level, so that they
    /// show in the visible part and cover the whole window.
    pub(crate) fn group_sheets(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut sheets = Vec::new();
        if self.invite_open && !self.link_open {
            let mut card = sheet("Invite to group", cx)
                .debug_selector(|| "group-invite-sheet".into());
            if self.can_invite(cx) {
                card = card.child(self.invite_options(cx));
            } else if let Some(reason) =
                self.group_chat(cx).and_then(group_invite_block)
            {
                card = card.child(reason);
            }
            if !crate::mobile::is_phone(cx) {
                let close = super::sheet_close("group-invite-close", cx)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_group_invite(cx)
                    }));
                card = card.child(buttons(cx).child(close));
            }
            let dismiss = cx.listener(|this, _, _, cx| {
                this.close_group_invite(cx);
            });
            let overlay = phone_input_layer(
                card,
                "group-invite-scroll",
                move |window, cx| dismiss(&(), window, cx),
                cx,
            );
            sheets.push(deferred_window_layer(overlay, window, cx));
        }
        if self.title_open {
            let card = sheet("Rename", cx)
                .debug_selector(|| "group-title-sheet".into())
                .child("For all members")
                .child(name_input(&self.title, MAX_TITLE, cx))
                .child(
                    buttons(cx)
                        .when(!crate::mobile::is_phone(cx), |row| {
                            row.child(
                                form_button("group-title-cancel", cx)
                                    .label("Cancel")
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.close_group_title(
                                                window, cx,
                                            )
                                        },
                                    )),
                            )
                        })
                        .child(
                            form_button("group-title-save", cx)
                                .debug_selector(|| {
                                    "group-title-save".into()
                                })
                                .primary()
                                .label("Rename")
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.submit_title(window, cx)
                                    },
                                )),
                        ),
                );
            let card = super::dismiss_form_outside(
                card,
                "rename-group-form",
                cx,
                cx.listener(|this, _, window, cx| {
                    this.close_group_title(window, cx);
                }),
            );
            sheets.push(window_layer(card, window, cx));
        }
        // the member sheet first: its remove and owner sheets show over
        // it.
        // a member that is gone takes its sheet with it, so that no
        // invisible sheet holds the keys.
        if let Some(member) = self.group.sheet_member.clone() {
            match self.member_sheet(&member, window, cx) {
                Some(card) => sheets.push(card),
                None => self.group.sheet_member = None,
            }
        }
        if self.group.transfer.is_some() {
            let card = sheet("Give the owner role?", cx)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.transfer_text(cx)),
                )
                .child(
                    buttons(cx)
                        .child(
                            form_button("transfer-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.confirm_transfer(false, cx)
                                    },
                                )),
                        )
                        .child(
                            form_button("transfer-yes", cx)
                                .danger()
                                .label("Make Owner")
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.confirm_transfer(true, cx)
                                    },
                                )),
                        ),
                );
            sheets.push(window_layer(card, window, cx));
        }
        if self.leave_open {
            let card = sheet(self.leave_title(cx), cx)
                .debug_selector(|| "leave-sheet".into())
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.leave_text(cx)),
                )
                .child(
                    buttons(cx)
                        .child(
                            form_button("leave-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.confirm_leave(false, cx)
                                    },
                                )),
                        )
                        .child(
                            form_button("leave-yes", cx)
                                .debug_selector(|| "leave-yes".into())
                                .danger()
                                .label(if self.direct(cx) {
                                    "Delete"
                                } else {
                                    "Leave"
                                })
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.confirm_leave(true, cx)
                                    },
                                )),
                        ),
                );
            sheets.push(window_layer(card, window, cx));
        }
        if self.link_open {
            let mut card = sheet("Invitation link", cx)
                .child(div().text_sm().child("Uses (1 to 1000)"))
                .child(form_input(&self.link_uses, cx))
                .child(div().text_sm().child("Days (1 to 30)"))
                .child(form_input(&self.link_days, cx))
                .child(
                    div()
                        .debug_selector(|| "link-rule".into())
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(LINK_RULE),
                );
            if let Some(error) = self.link_error {
                card = card.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error),
                );
            }
            card = card.child(
                buttons(cx)
                    .when(!crate::mobile::is_phone(cx), |row| {
                        row.child(
                            form_button("link-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.link_open = false;
                                        cx.notify();
                                    },
                                )),
                        )
                    })
                    .child(
                        form_button("link-create", cx)
                            .primary()
                            .label("Create")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_link(cx)
                            })),
                    ),
            );
            let card = super::dismiss_form_outside(
                card,
                "group-link-form",
                cx,
                cx.listener(|this, _, window, cx| {
                    window.dismiss_virtual_keyboard();
                    this.link_open = false;
                    cx.notify();
                }),
            );
            sheets.push(window_layer(card, window, cx));
        }

        if self.group.alias_for.is_some() {
            let card = sheet("Alias", cx)
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Only on this device. Empty removes it."),
                )
                .child(field_row(
                    name_input(&self.alias, MAX_OWN_NAME, cx),
                    form_button("alias-set", cx)
                        .primary()
                        .label("Set")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.submit_alias(cx)
                        })),
                ))
                .when(!crate::mobile::is_phone(cx), |card| {
                    card.child(
                        buttons(cx).child(
                            form_button("alias-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.group.alias_for = None;
                                        cx.notify();
                                    },
                                )),
                        ),
                    )
                });
            let card = super::dismiss_form_outside(
                card,
                "member-alias-form",
                cx,
                cx.listener(|this, _, window, cx| {
                    window.dismiss_virtual_keyboard();
                    this.group.alias_for = None;
                    cx.notify();
                }),
            );
            sheets.push(window_layer(card, window, cx));
        }
        if let Some(member) = self.group.remove.clone() {
            let card = self.remove_sheet(&member, cx);
            sheets.push(window_layer(card, window, cx));
        }
        sheets
    }
}

#[cfg(test)]
mod tests {
    use super::super::info::InfoPanel;
    use crate::bridge::Bridge;
    use crate::model::fixtures::{group, request};
    use crate::model::members::MemberAction;
    use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
    use im_app::action::Action;
    use im_app::view::ViewId;
    use im_app::worker::Event;
    use im_core::client::{ChatView, MemberView, Snapshot};
    use im_core::group::{MemberId, Rights, Role};
    use im_wire::Fixed;

    fn id(n: u8) -> MemberId {
        MemberId(Fixed([n; 32]))
    }

    fn member(n: u8, name: &str, role: Role, own: bool) -> MemberView {
        MemberView {
            id: id(n),
            name: name.into(),
            own_name: None,
            alias: None,
            name_clash: false,
            role,
            verified: false,
            own,
            code: "1111".into(),
            devices: 1,
            access: true,
        }
    }

    fn team(members: Vec<MemberView>) -> ChatView {
        let mut chat = group("g", "Team", Rights::ALL);
        chat.role = Some(Role::Owner);
        chat.members = members;
        chat
    }

    fn three() -> Vec<MemberView> {
        vec![
            member(1, "me", Role::Owner, true),
            member(2, "amy", Role::Admin, false),
            member(3, "zed", Role::Member, false),
        ]
    }

    fn snapshot(chat: ChatView) -> Snapshot {
        Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: vec![chat],
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }
    }

    fn info(
        cx: &mut TestAppContext,
    ) -> (Entity<InfoPanel>, Entity<Bridge>, &mut VisualTestContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        std::mem::forget(dir);
        bridge.session.state.apply(Event::Ready(snapshot(team(three()))));
        bridge.session.perform(Action::SelectChat("g".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(320.), gpui::px(900.)));
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        (info, bridge, cx)
    }

    fn performed(
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        bridge.read_with(cx, |b, _| b.performed.clone())
    }

    fn choose(
        info: &Entity<InfoPanel>,
        member: MemberId,
        action: MemberAction,
        cx: &mut VisualTestContext,
    ) {
        cx.update(|window, cx| {
            info.update(cx, |info, cx| {
                info.choose_member(member, action, window, cx)
            })
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    fn native_member_menu_does_not_revive_after_returning_to_chat(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(
                std::rc::Rc::new(|_| {}),
            ));
        });
        let (info, bridge, cx) = info(cx);
        let at = cx.debug_bounds("member-1").unwrap().center();
        let token = cx.update(|window, cx| {
            info.update(cx, |i, cx| {
                i.open_member_menu(id(2), at, window, cx);
                i.group.native_member.as_ref().unwrap().snapshot.token
            })
        });
        bridge.update(cx, |b, cx| {
            let mut other = team(three());
            other.id = "other".into();
            b.session.state.snapshot.chats.push(other);
            b.session.perform(Action::SelectChat("other".into()));
            cx.notify();
        });
        cx.run_until_parked();
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::SelectChat("g".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(
            !info.read_with(cx, |i, _| i.has_native_member_token(token))
        );
    }

    #[gpui::test]
    fn native_member_menu_keyboard_uses_selected_identity(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(
                std::rc::Rc::new(|_| {}),
            ));
        });
        let (info, _, cx) = info(cx);
        cx.update(|window, cx| {
            let focus = info.read(cx).group.focus.clone();
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("down down enter");
        assert_eq!(
            info.read_with(cx, |i, _| i
                .group
                .native_member
                .as_ref()
                .map(|t| t.member.clone())),
            Some(id(2))
        );
    }

    #[gpui::test]
    fn native_member_menu_info_keeps_remove_confirmation(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            cx.set_global(crate::mobile::Mobile::default());
            cx.set_global(crate::mobile::NativeMemberPresenter(
                std::rc::Rc::new(|_| {}),
            ));
        });
        let (info, bridge, cx) = info(cx);
        let at = cx.debug_bounds("member-1").unwrap().center();
        cx.update(|window, cx| {
            info.update(cx, |i, cx| {
                i.open_member_menu(id(2), at, window, cx);
                assert!(i.group.menu.is_none());
                let token =
                    i.group.native_member.as_ref().unwrap().snapshot.token;
                assert!(i.native_member_action(token, 8, window, cx));
                assert_eq!(i.group.remove, Some(id(2)));
            })
        });
        assert!(!performed(&bridge, cx)
            .iter()
            .any(|a| a.starts_with("Remove")));
    }

    #[gpui::test]
    fn the_member_list_shows_each_member(cx: &mut TestAppContext) {
        let (_info, _bridge, cx) = info(cx);
        for n in 0..3 {
            let selector: &'static str =
                Box::leak(format!("member-{n}").into_boxed_str());
            assert!(cx.debug_bounds(selector).is_some(), "row {n}");
        }
    }

    #[gpui::test]
    fn phone_tap_on_a_member_opens_their_sheet(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (info, _, cx) = info(cx);
        let at = cx.debug_bounds("member-1").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_some());
        assert!(info.read_with(cx, |info, _| info.group.cursor.is_none()));
    }

    #[gpui::test]
    fn phone_member_card_closes_on_outside_tap_without_close_button(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (info, _, cx) = info(cx);
        choose(&info, id(2), MemberAction::More, cx);
        assert!(cx.debug_bounds("member-close").is_none());
        assert!(cx.debug_bounds("member-sheet").is_some());
        cx.simulate_click(
            gpui::point(gpui::px(4.), gpui::px(4.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_none());
        assert!(info.read_with(cx, |info, _| {
            info.group.sheet_member.is_none() && info.open
        }));
    }

    #[gpui::test]
    fn phone_member_card_closes_with_escape(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (info, _, cx) = info(cx);
        choose(&info, id(2), MemberAction::More, cx);
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_none());
        assert!(info.read_with(cx, |info, _| info.open));
    }

    #[gpui::test]
    fn phone_member_card_stays_under_remove_confirmation(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (info, bridge, cx) = info(cx);
        choose(&info, id(2), MemberAction::More, cx);
        choose(&info, id(2), MemberAction::Remove, cx);
        cx.simulate_click(
            gpui::point(gpui::px(4.), gpui::px(4.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(info.read_with(cx, |info, _| {
            info.group.sheet_member == Some(id(2))
                && info.group.remove == Some(id(2))
        }));
        assert!(performed(&bridge, cx).is_empty());
        info.update(cx, |info, cx| info.confirm_remove(false, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("member-sheet").is_some());
    }

    #[gpui::test]
    fn phone_hold_on_a_member_opens_their_actions(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let (info, _, cx) = info(cx);
        let at = cx.debug_bounds("member-1").unwrap().center();
        cx.simulate_event(gpui::LongPressEvent {
            position: at,
            start_position: at,
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(
            info.read_with(cx, |info, _| info.member_menu_of()),
            Some(id(2))
        );
        assert!(cx.debug_bounds("member-sheet").is_none());
        let popup = cx.debug_bounds("phone-context-menu").unwrap();
        let viewport = cx.update(|window, _| window.viewport_size());
        assert!(
            (popup.center().x - viewport.width / 2.).abs() <= gpui::px(1.)
        );
        assert!(
            (popup.center().y - viewport.height / 2.).abs()
                <= gpui::px(1.)
        );
    }

    #[gpui::test]
    fn a_right_click_on_a_member_opens_its_menu(cx: &mut TestAppContext) {
        let (info, _bridge, cx) = info(cx);
        let at = cx.debug_bounds("member-1").expect("row").center();
        cx.simulate_mouse_down(
            at,
            gpui::MouseButton::Right,
            Default::default(),
        );
        cx.run_until_parked();
        let open = info.read_with(cx, |i, _| i.member_menu_of());
        assert_eq!(open, Some(id(2)));
    }

    #[gpui::test]
    fn make_admin_performs_set_role_of(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(3), MemberAction::Role(Role::Admin), cx);
        assert_eq!(performed(&bridge, cx), ["SetRoleOf admin"]);
    }

    #[gpui::test]
    fn remove_waits_for_the_confirmation(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(3), MemberAction::Remove, cx);
        assert!(performed(&bridge, cx).is_empty());
        info.update(cx, |info, cx| info.confirm_remove(true, cx));
        assert_eq!(performed(&bridge, cx), ["RemoveMember"]);
    }

    #[gpui::test]
    fn a_removal_in_an_unproved_group_asks_first(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        let mut shot = snapshot(team(three()));
        shot.chats[0].unproved = Some("Dave".into());
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(shot.clone(), true));
            cx.notify();
        });
        let click = |cx: &mut VisualTestContext, name, count| {
            let at = cx.debug_bounds(name).expect(name).center();
            for press in [true, false] {
                let (button, modifiers) =
                    (gpui::MouseButton::Left, Default::default());
                if press {
                    cx.simulate_event(gpui::MouseDownEvent {
                        position: at,
                        modifiers,
                        button,
                        click_count: count,
                        first_mouse: false,
                    });
                } else {
                    cx.simulate_event(gpui::MouseUpEvent {
                        position: at,
                        modifiers,
                        button,
                        click_count: count,
                    });
                }
            }
            cx.run_until_parked();
        };
        let pending = |cx: &mut VisualTestContext| {
            bridge.read_with(cx, |b, _| b.session.state.action_pending())
        };
        choose(&info, id(3), MemberAction::Remove, cx);
        click(cx, "remove-yes", 1);
        // the question stays with its own button; nobody left
        assert!(cx.debug_bounds("remove-question").is_some());
        assert!(!pending(cx));
        // the second press of a double click is no answer
        click(cx, "remove-anyway", 2);
        assert!(cx.debug_bounds("remove-question").is_some());
        assert!(!pending(cx));
        // a cancel ends the question for each later removal
        click(cx, "remove-cancel", 1);
        assert!(cx.debug_bounds("remove-question").is_none());
        choose(&info, id(3), MemberAction::Remove, cx);
        assert!(cx.debug_bounds("remove-yes").is_some());
        click(cx, "remove-yes", 1);
        info.update(cx, |info, cx| info.close_dialog(cx));
        assert!(bridge.read_with(cx, |b, _| {
            b.session.state.removal_question(ViewId::MAIN).is_none()
        }));
        // a news of the worker between the presses changes nothing
        choose(&info, id(3), MemberAction::Remove, cx);
        click(cx, "remove-yes", 1);
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(shot, true));
            cx.notify();
        });
        cx.run_until_parked();
        click(cx, "remove-anyway", 1);
        assert!(cx.debug_bounds("remove-question").is_none());
        assert!(pending(cx));
    }

    #[gpui::test]
    fn phone_member_forms_accept_input_immediately(
        cx: &mut TestAppContext,
    ) {
        for action in [MemberAction::More, MemberAction::SetAlias] {
            let (info, _, cx) = info(cx);
            cx.update(|_, cx| {
                cx.set_global(crate::mobile::Mobile::default());
            });
            choose(&info, id(2), action, cx);
            cx.simulate_input("New alias");
            cx.run_until_parked();
            assert_eq!(
                info.read_with(cx, |i, cx| i
                    .alias
                    .read(cx)
                    .value()
                    .to_string()),
                "New alias",
                "{action:?} must focus its input field"
            );
        }
    }

    #[gpui::test]
    fn set_alias_performs_alias_of(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(2), MemberAction::SetAlias, cx);
        cx.update(|window, cx| {
            info.update(cx, |info, cx| {
                info.alias
                    .update(cx, |f, cx| f.set_value("Amy B", window, cx));
                info.submit_alias(cx);
            })
        });
        assert_eq!(performed(&bridge, cx), ["AliasOf Amy B"]);
    }

    #[gpui::test]
    fn an_empty_alias_removes_it(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(2), MemberAction::SetAlias, cx);
        cx.update(|window, cx| {
            info.update(cx, |info, cx| {
                info.alias
                    .update(cx, |f, cx| f.set_value("  ", window, cx));
                info.submit_alias(cx);
            })
        });
        assert_eq!(performed(&bridge, cx), ["AliasOf "]);
    }

    #[gpui::test]
    fn a_menu_of_a_gone_member_does_nothing(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        let mut members = three();
        members.remove(2);
        bridge.update(cx, |b, cx| {
            b.session
                .state
                .apply(Event::Update(snapshot(team(members)), true));
            cx.notify();
        });
        cx.run_until_parked();
        choose(&info, id(3), MemberAction::Role(Role::Admin), cx);
        assert!(performed(&bridge, cx).is_empty());
    }

    #[gpui::test]
    fn keys_move_in_the_members_and_open_a_menu(cx: &mut TestAppContext) {
        let (info, _bridge, cx) = info(cx);
        cx.update(|window, cx| {
            let focus = info.read(cx).group.focus.clone();
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("down down enter");
        cx.run_until_parked();
        let open = info.read_with(cx, |i, _| i.member_menu_of());
        assert_eq!(open, Some(id(2)), "the second row is amy");
    }

    fn with_lists(
        cx: &mut TestAppContext,
    ) -> (Entity<InfoPanel>, Entity<Bridge>, &mut VisualTestContext) {
        use im_core::client::InviteView;
        use im_core::group::InviteKind;
        let (info, bridge, cx) = info(cx);
        let mut chat = team(three());
        chat.requests = vec![request("ann"), request("bob")];
        let invite = |kind| InviteView {
            kind,
            uses_left: 3,
            expires_at: 1_900_000_000,
            approval: false,
        };
        chat.invites =
            vec![invite(InviteKind::Once), invite(InviteKind::Link)];
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(snapshot(chat), true));
            cx.notify();
        });
        cx.run_until_parked();
        (info, bridge, cx)
    }

    #[gpui::test]
    fn only_an_approver_decides_requests(cx: &mut TestAppContext) {
        let (info, bridge, cx) = with_lists(cx);
        assert!(info.read_with(cx, |i, cx| i.decides(cx)));
        assert!(cx.debug_bounds("request-0").is_some());
        let mut chat = team(three());
        chat.role = Some(Role::Member);
        chat.rights = Rights(Rights::SEND | Rights::INVITE);
        chat.requests = vec![request("ann")];
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(snapshot(chat), true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!info.read_with(cx, |i, cx| i.decides(cx)));
        assert!(cx.debug_bounds("request-0").is_none());
    }

    #[gpui::test]
    fn the_link_form_states_the_approval_rule(cx: &mut TestAppContext) {
        let (info, _bridge, cx) = info(cx);
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.open_link_form(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("link-rule").is_some());
        assert!(cx.debug_bounds("link-approval").is_none());
    }

    #[gpui::test]
    fn invite_performs_invite(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        info.update(cx, |info, cx| info.invite(cx));
        assert_eq!(performed(&bridge, cx), ["Invite"]);
    }

    #[gpui::test]
    fn the_link_form_performs_link(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        let fill = |uses: &'static str, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                info.update(cx, |info, cx| {
                    info.open_link_form(window, cx);
                    info.link_uses
                        .update(cx, |f, cx| f.set_value(uses, window, cx));
                    info.link_days
                        .update(cx, |f, cx| f.set_value("7", window, cx));
                    info.submit_link(cx);
                })
            });
        };
        fill("x", cx);
        assert!(performed(&bridge, cx).is_empty());
        assert!(info
            .read_with(cx, |i, _| i.link_open && i.link_error.is_some()));
        fill("5", cx);
        assert_eq!(performed(&bridge, cx), ["Link 5 7"]);
        assert!(info.read_with(cx, |i, _| !i.link_open));
    }

    #[gpui::test]
    fn revoke_sends_the_place_of_the_row(cx: &mut TestAppContext) {
        let (info, bridge, cx) = with_lists(cx);
        info.update(cx, |info, cx| info.revoke_row(1, cx));
        assert_eq!(performed(&bridge, cx), ["Revoke 2"]);
    }

    #[gpui::test]
    fn approve_and_reject_send_the_place_of_the_row(
        cx: &mut TestAppContext,
    ) {
        let (info, bridge, cx) = with_lists(cx);
        info.update(cx, |info, cx| info.approve_row(0, cx));
        info.update(cx, |info, cx| info.reject_row(1, cx));
        assert_eq!(performed(&bridge, cx), ["Approve 1", "Reject 2"]);
    }

    #[gpui::test]
    fn the_lists_show_with_their_rows(cx: &mut TestAppContext) {
        let (_info, _bridge, cx) = with_lists(cx);
        for name in ["invite-0", "invite-1", "request-0", "request-1"] {
            assert!(cx.debug_bounds(name).is_some(), "{name}");
        }
    }

    #[gpui::test]
    fn the_title_field_performs_title(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        cx.update(|window, cx| {
            info.update(cx, |info, cx| {
                info.title
                    .update(cx, |f, cx| f.set_value("Team B", window, cx));
                info.submit_title(window, cx);
            })
        });
        assert_eq!(performed(&bridge, cx), ["Title Team B"]);
    }

    #[gpui::test]
    fn enter_saves_the_group_title(cx: &mut TestAppContext) {
        use gpui::Focusable;
        let (info, bridge, cx) = info(cx);
        cx.update(|window, cx| {
            let field = info.read(cx).title.clone();
            field.update(cx, |f, cx| f.set_value("Team B", window, cx));
            field.focus_handle(cx).focus(window, cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["Title Team B"]);
    }

    #[gpui::test]
    fn a_check_box_changes_one_admin_right(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        info.update(cx, |info, cx| {
            info.set_admin_right(Rights::INVITE, false, cx)
        });
        let expected = format!("Rights [(false, {})]", Rights::INVITE);
        assert_eq!(performed(&bridge, cx), [expected]);
    }

    #[gpui::test]
    fn leave_waits_for_the_confirmation(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        info.update(cx, |info, cx| info.ask_leave(cx));
        assert!(performed(&bridge, cx).is_empty());
        info.update(cx, |info, cx| info.confirm_leave(true, cx));
        assert_eq!(performed(&bridge, cx), ["Leave"]);
    }

    #[gpui::test]
    fn many_devices_name_all_in_the_leave_text(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        let one = info.read_with(cx, |info, cx| info.leave_text(cx));
        assert!(!one.contains("all your devices"), "{one}");
        let mut shot = snapshot(team(three()));
        shot.devices = ["Laptop", "Phone"]
            .map(|name| im_core::client::DeviceView {
                name: name.into(),
                this: name == "Laptop",
                primary: name == "Laptop",
                leaf: im_core::group::MemberId(im_wire::Fixed([0; 32])),
                added_at: 0,
            })
            .to_vec();
        cx.update(|_, cx| {
            bridge.update(cx, |b, _| {
                b.session.state.apply(Event::Update(shot, true))
            })
        });
        let text = info.read_with(cx, |info, cx| info.leave_text(cx));
        assert!(text.contains("on all your devices"), "{text}");
    }

    #[gpui::test]
    fn a_restored_chat_asks_about_its_old_messages(
        cx: &mut TestAppContext,
    ) {
        let (info, bridge, cx) = info(cx);
        cx.update(|_, cx| {
            bridge.update(cx, |b, _| {
                b.session.state.snapshot.chats[0].restored = true
            })
        });
        let (title, text) = info.read_with(cx, |info, cx| {
            (info.leave_title(cx), info.leave_text(cx))
        });
        assert_eq!(title, "Delete the old messages?");
        assert_eq!(text, im_app::state::RESTORED_GOES);
    }

    #[gpui::test]
    fn an_owner_sees_the_leave_hint(cx: &mut TestAppContext) {
        let (info, _bridge, cx) = info(cx);
        let text = info.read_with(cx, |info, cx| info.leave_text(cx));
        assert!(
            text.contains("Give the owner role to another member first"),
            "{text}"
        );
    }

    #[gpui::test]
    fn phone_explains_when_the_owner_cannot_leave(
        cx: &mut TestAppContext,
    ) {
        let (info, bridge, cx) = info(cx);
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::Mobile::default());
            info.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-owner-reason").is_some());
        let leave = cx.debug_bounds("leave").expect("leave button");
        cx.simulate_click(leave.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_none());

        bridge.update(cx, |bridge, cx| {
            let last = team(vec![member(1, "me", Role::Owner, true)]);
            bridge
                .session
                .state
                .apply(Event::Update(snapshot(last), true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-owner-reason").is_none());
        let leave = cx.debug_bounds("leave").expect("leave button");
        cx.simulate_click(leave.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("leave-sheet").is_some());
    }

    #[gpui::test]
    fn remove_alias_performs_alias_of_none(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(2), MemberAction::RemoveAlias, cx);
        assert_eq!(performed(&bridge, cx), ["AliasOf "]);
    }

    #[gpui::test]
    fn the_revoke_button_fits_a_narrow_panel(cx: &mut TestAppContext) {
        let (_info, _bridge, cx) = with_lists(cx);
        let button = cx.debug_bounds("revoke-0").expect("revoke button");
        assert!(button.right() <= gpui::px(320.), "{button:?}");
    }

    #[gpui::test]
    fn the_info_panel_scrolls(cx: &mut TestAppContext) {
        let (_info, _bridge, cx) = with_lists(cx);
        cx.simulate_resize(gpui::size(gpui::px(320.), gpui::px(300.)));
        cx.run_until_parked();
        let before =
            cx.debug_bounds("members-title").expect("title").top();
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(gpui::px(100.), gpui::px(150.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(
                gpui::px(0.),
                gpui::px(-200.),
            )),
            modifiers: Default::default(),
            touch_phase: Default::default(),
            source: Default::default(),
        });
        cx.run_until_parked();
        let after = cx.debug_bounds("members-title").expect("title").top();
        assert!(after < before, "before {before:?}, after {after:?}");
    }

    #[gpui::test]
    fn make_owner_waits_for_the_confirmation(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        choose(&info, id(3), MemberAction::Role(Role::Owner), cx);
        assert!(performed(&bridge, cx).is_empty());
        let text = info.read_with(cx, |info, cx| info.transfer_text(cx));
        assert!(text.contains("You become an admin"), "{text}");
        info.update(cx, |info, cx| info.confirm_transfer(true, cx));
        assert_eq!(performed(&bridge, cx), ["SetRoleOf owner"]);
    }

    #[gpui::test]
    fn a_second_right_change_waits_for_the_first(cx: &mut TestAppContext) {
        let (info, bridge, cx) = info(cx);
        info.update(cx, |info, cx| {
            info.set_admin_right(Rights::REMOVE, false, cx);
            info.set_admin_right(Rights::GRANT, false, cx);
        });
        assert_eq!(
            performed(&bridge, cx).len(),
            1,
            "one change at a time"
        );
        bridge.update(cx, |b, cx| {
            b.session
                .state
                .apply(Event::Update(snapshot(team(three())), true));
            cx.notify();
        });
        cx.run_until_parked();
        info.update(cx, |info, cx| {
            info.set_admin_right(Rights::GRANT, false, cx)
        });
        assert_eq!(
            performed(&bridge, cx).len(),
            2,
            "a new snapshot frees it"
        );
    }

    #[gpui::test]
    fn the_leave_sheet_shows_in_the_visible_part(cx: &mut TestAppContext) {
        let (info, _bridge, cx) = with_lists(cx);
        cx.simulate_resize(gpui::size(gpui::px(320.), gpui::px(300.)));
        cx.run_until_parked();
        info.update(cx, |info, cx| info.ask_leave(cx));
        cx.run_until_parked();
        let card =
            cx.debug_bounds("leave-sheet").expect("the sheet shows");
        assert!(
            card.top() >= gpui::px(0.) && card.bottom() <= gpui::px(300.),
            "{card:?}"
        );
    }
}
