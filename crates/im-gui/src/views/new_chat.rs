//! The chat list's plus menu, its forms, and the generated invitation.
//! Codes stay in zeroized memory here.
mod servers;
use super::limited::{limited, MAX_FIELD};
use super::name_input;
use super::onboarding::Fields;
use super::{
    buttons, form_button, form_input, layer, nothing, perform_in,
    phone_input_layer, popup, sheet, MenuEntry,
};
use crate::bridge::Bridge;
use crate::model::members::{
    access_invitation, contact_label, AccessInvitation,
};

use crate::model::qr::QrModules;
use gpui::{
    anchored, canvas, deferred, div, fill, point, prelude::FluentBuilder,
    px, size, Anchor, AnyElement, App, AppContext, Bounds, ClipboardItem,
    Context, DismissEvent, Entity, Focusable, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::menu::PopupMenu;
use gpui_component::{ActiveTheme, Disableable, Selectable};
use im_app::action::Action;
use im_app::commands::invitation_code;
use im_app::state::Panel;
use im_app::text::preview_line;
use im_app::text::typed_problem;
use im_app::view::ViewId;
use im_core::client::{
    preview_code, AccessProblem, CodePreview, NewDirect,
};
use im_core::group::extension::{valid_note, MAX_TITLE};
use im_core::group::valid_title;
use std::rc::Rc;
use zeroize::Zeroizing;

const MODULE: f32 = 4.;
// `p_5` of `sheet` in views/mod.rs.
const SHEET_PADDING: f32 = 20.;
const BAD_TITLE: &str = "Use a title of 1 to 64 bytes without line breaks";
const CREATE_GROUP_HINT: &str = "Choose a server and a title. \
    Invite people after creation.";

struct ShownCode {
    code: Zeroizing<String>,
    qr: Rc<QrModules>,
    gives_access: bool,
    server: String,
}

pub struct NewChat {
    bridge: Entity<Bridge>,
    view: ViewId,
    /// The place of the open New menu, under the plus of the list.
    pub(crate) menu_at: Option<Point<Pixels>>,
    popup: Option<Entity<PopupMenu>>,
    phone_actions_open: bool,
    phone_actions_close: Option<gpui::Task<()>>,
    phone_paste_problem: Option<&'static str>,
    /// True while the "Enter a code" sheet is open.
    pub(crate) joining: bool,
    phone_join_code: Option<Zeroizing<String>>,
    pub(crate) field: Entity<InputState>,
    /// The note for the approver of a group; empty each time.
    pub(crate) note: Entity<InputState>,
    /// True while the "New group" sheet is open.
    pub(crate) naming: bool,
    pub(crate) native_creation: Option<u64>,
    pub(crate) native_invitation: Option<u64>,
    pub(crate) native_invitation_access: bool,
    pub(crate) title: Entity<InputState>,
    title_error: Option<&'static str>,
    server: Option<im_core::client::GatewayId>,
    group_pending: bool,
    choosing_server: bool,
    /// True while the "New chat" sheet is open.
    pub(crate) chatting: bool,
    /// The local name of the new chat; empty each time.
    pub(crate) chat_name: Entity<InputState>,
    /// The note for the receiver of the code; empty each time.
    pub(crate) chat_note: Entity<InputState>,
    shown_code: Option<ShownCode>,
    copied: bool,
    /// Server access is selected in the invitation form.
    with_access: bool,
    _subscriptions: Vec<Subscription>,
}

impl NewChat {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            limited(MAX_FIELD, window, cx)
                .masked(true)
                .placeholder(format!("{}...", im_wire::envelope::PREFIX))
        });
        let title = cx.new(|cx| {
            limited(MAX_TITLE, window, cx).placeholder("Group title")
        });
        let note = cx.new(|cx| {
            limited(MAX_TITLE, window, cx)
                .placeholder("Note for the approver (optional)")
        });
        let chat_name = cx.new(|cx| {
            limited(MAX_TITLE, window, cx)
                .placeholder("Chat name, only on this device")
        });
        let chat_note = cx.new(|cx| {
            limited(MAX_TITLE, window, cx)
                .placeholder("Note for the receiver (optional)")
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &chat_name,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.create_chat(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &chat_note,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.create_chat(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.observe_in(&bridge, window, |this, _, window, cx| {
                this.group_sync(window, cx);
            }),
            cx.subscribe_in(
                &title,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.create_group(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &field,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.accept(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &note,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.accept(window, cx)
                    }
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
        ];
        Self {
            bridge,
            view,
            menu_at: None,
            popup: None,
            phone_actions_open: false,
            phone_actions_close: None,
            phone_paste_problem: None,
            joining: false,
            phone_join_code: None,
            field,
            note,
            naming: false,
            native_creation: None,
            native_invitation: None,
            native_invitation_access: false,
            chatting: false,
            chat_name,
            chat_note,
            title,
            title_error: None,
            server: None,
            group_pending: false,
            choosing_server: false,
            shown_code: None,
            copied: false,
            with_access: false,
            _subscriptions: subscriptions,
        }
    }

    /// True while the menu or a sheet of this view is open.
    pub(crate) fn is_open(&self) -> bool {
        self.menu_at.is_some()
            || self.phone_actions_open
            || self.joining
            || self.naming
            || self.chatting
    }

    /// Closes the menu and the "Enter a code" sheet.
    pub(crate) fn close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.phone_actions_open {
            self.close_phone_actions(window, cx);
            return;
        }
        self.menu_at = None;
        self.popup = None;
        if self.joining {
            self.cancel(window, cx);
        }
        if self.naming {
            self.cancel_group(window, cx);
        }
        if self.chatting {
            self.cancel_chat(window, cx);
        }
        cx.notify();
    }

    pub(super) fn header_menu_action(
        &mut self,
        code: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match code {
            1 => self.new_group(window, cx),
            2 => self.invite(window, cx),
            3 => {
                perform_in(&self.bridge, self.view, Action::OpenSaved, cx)
            }
            4 => {
                self.paste_join_code(window, cx);
                return self.phone_paste_problem.take().is_none();
            }
            5 => perform_in(
                &self.bridge,
                self.view,
                Action::ShowDevices,
                cx,
            ),
            _ => return false,
        }
        true
    }

    /// Opens the New menu with its top right corner at `at`.
    pub(crate) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::is_phone(cx) {
            if self.bridge.read(cx).session.state.group_creation_pending()
            {
                return;
            }
            window.dismiss_virtual_keyboard();
            self.phone_actions_close = None;
            self.phone_paste_problem = None;
            self.phone_actions_open = true;
            cx.notify();
            return;
        }
        let this = cx.weak_entity();
        let (invite, enter, group) = (this.clone(), this.clone(), this);
        let access = invite.clone();
        // A new contact or group needs access to make a log.
        let snapshot = &self.bridge.read(cx).session.state.snapshot;
        let has_access = snapshot.gateways.iter().any(|g| g.can_create);
        let choice = access_invitation(&snapshot.gateways);
        let mut entries = Vec::new();
        for item in new_items(has_access) {
            entries.push(match item {
                NewItem::InviteAccess => {
                    match choice.clone() {
                        AccessInvitation::On(label) => {
                            entries.push(MenuEntry::Named(
                                label,
                                Rc::new({
                                    let access = access.clone();
                                    move |window, cx| {
                                        let _ =
                                            access.update(cx, |n, cx| {
                                                n.invite_access(window, cx)
                                            });
                                    }
                                }),
                            ))
                        }
                        AccessInvitation::Off(label, reason) => {
                            entries.push(MenuEntry::Off(label));
                            entries.push(MenuEntry::Label(reason));
                        }
                    }
                    continue;
                }
                NewItem::Invite => {
                    let label = contact_label(&snapshot.gateways);
                    MenuEntry::Named(
                        label,
                        Rc::new({
                            let invite = invite.clone();
                            move |window, cx| {
                                let _ = invite.update(cx, |n, cx| {
                                    n.invite(window, cx)
                                });
                            }
                        }),
                    )
                }
                NewItem::NoAccess => MenuEntry::Label(
                    AccessProblem::NoAccess.description().to_owned(),
                ),
                NewItem::EnterCode => MenuEntry::Item(
                    "Enter a code",
                    Rc::new({
                        let enter = enter.clone();
                        move |window, cx| {
                            let _ = enter.update(cx, |n, cx| {
                                n.enter_code(None, window, cx)
                            });
                        }
                    }),
                ),
                NewItem::Group => MenuEntry::Item(
                    "New group…",
                    Rc::new({
                        let group = group.clone();
                        move |window, cx| {
                            let _ = group.update(cx, |n, cx| {
                                n.new_group(window, cx)
                            });
                        }
                    }),
                ),
                NewItem::Saved => MenuEntry::Item(
                    "Saved messages",
                    Rc::new({
                        let bridge = self.bridge.clone();
                        let view = self.view;
                        move |_, cx| {
                            perform_in(
                                &bridge,
                                view,
                                Action::OpenSaved,
                                cx,
                            )
                        }
                    }),
                ),
            });
        }
        let menu = popup(entries, window, cx);
        self._subscriptions.push(cx.subscribe(
            &menu,
            |this, _, _: &DismissEvent, cx| {
                this.menu_at = None;
                this.popup = None;
                cx.notify();
            },
        ));
        menu.focus_handle(cx).focus(window, cx);
        self.popup = Some(menu);
        self.menu_at = Some(at);
        cx.notify();
    }

    fn close_phone_actions(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.phone_actions_close.is_some() {
            return;
        }
        if cx.reduce_motion() {
            self.phone_actions_open = false;
        } else {
            self.phone_actions_close =
                Some(super::settings_exit(window, cx, |this, _, cx| {
                    this.phone_actions_close = None;
                    this.phone_actions_open = false;
                    cx.notify();
                }));
        }
        cx.notify();
    }

    fn phone_actions(&self, cx: &mut Context<Self>) -> gpui::Div {
        let has_access = self
            .bridge
            .read(cx)
            .session
            .state
            .snapshot
            .gateways
            .iter()
            .any(|g| g.can_create);
        let mut actions = div().flex().flex_col().gap_2();
        for (id, label, enabled) in [
            ("actions-group", "Create group", has_access),
            ("actions-invite", "Invite someone", has_access),
            ("actions-code", "Paste the code", true),
            ("actions-saved", "Saved messages", has_access),
            ("actions-settings", "Settings", true),
        ] {
            if !enabled {
                continue;
            }
            actions = actions.child(
                form_button(id, cx)
                    .debug_selector(move || id.into())
                    .w_full()
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.phone_actions_close.is_some() {
                            return;
                        }
                        if id == "actions-code" {
                            this.paste_join_code(window, cx);
                            return;
                        }
                        this.phone_actions_open = false;
                        match id {
                            "actions-group" => this.new_group(window, cx),
                            "actions-invite" => this.invite(window, cx),
                            "actions-saved" => perform_in(
                                &this.bridge,
                                this.view,
                                Action::OpenSaved,
                                cx,
                            ),
                            _ => perform_in(
                                &this.bridge,
                                this.view,
                                Action::ShowDevices,
                                cx,
                            ),
                        }
                        cx.notify();
                    })),
            );
        }
        let actions =
            actions.children(self.phone_paste_problem.map(|problem| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .debug_selector(|| "paste-code-problem".into())
                    .child(problem)
            }));
        let card = sheet("Chat actions", cx)
            .id("list-actions-card")
            .debug_selector(|| "list-actions-sheet".into())
            .child(
                actions
                    .id("list-actions-scroll")
                    .min_h_0()
                    .overflow_y_scroll(),
            );
        let dismiss = cx.listener(|this, _, window, cx| {
            this.close_phone_actions(window, cx);
        });
        super::phone_panel_layer(
            card,
            self.phone_actions_close.is_some(),
            move |window, cx| dismiss(&(), window, cx),
            cx,
        )
    }

    /// Opens the "New chat" sheet for a code of the chat only.
    pub(crate) fn invite(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_chat_sheet(false, window, cx);
    }

    /// Opens the "New chat" sheet for a personal invitation: the code
    /// also gives the new person access to the server.
    pub(crate) fn invite_access(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_chat_sheet(true, window, cx);
    }

    fn open_chat_sheet(
        &mut self,
        with_access: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::mobile::is_phone(cx)
            && crate::mobile::native_member_menus(cx)
        {
            self.phone_actions_open = false;
            self.phone_actions_close = None;
            self.menu_at = None;
            self.popup = None;
            self.chatting = false;
            let token = crate::mobile::native_menu_token();
            self.native_invitation = Some(token);
            self.native_invitation_access = with_access;
            crate::mobile::present_member_menu(token, cx);
            cx.notify();
            return;
        }

        self.phone_actions_open = false;
        self.phone_actions_close = None;
        self.menu_at = None;
        self.popup = None;
        self.with_access = with_access;
        self.reset_server(cx);
        self.chatting = true;
        self.chat_note
            .update(cx, |note, cx| note.set_value("", window, cx));
        self.chat_name.update(cx, |name, cx| {
            name.set_value("", window, cx);
            name.focus(window, cx);
        });
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    /// The problem of the shown note of a join; the text stays in its
    /// field.
    fn join_note_problem(&self, cx: &App) -> Option<String> {
        let typed;
        let code = if crate::mobile::is_phone(cx) {
            self.phone_join_code.as_deref().map_or("", String::as_str)
        } else {
            typed = invitation_code(&Fields::peek(&self.field, cx));
            typed.as_str()
        };
        note_shown(code)
            .then(|| typed_problem("note", &self.note.read(cx).value()))
            .flatten()
    }

    /// The name and the note of the sheet, or None while Create is off.
    fn new_chat_input(&self, cx: &App) -> Option<NewDirect> {
        self.creation_server(cx).ok()?;
        let name = self.chat_name.read(cx).value().trim().to_owned();
        let note = self.chat_note.read(cx).value().trim().to_owned();
        let ok =
            valid_title(&name) && (note.is_empty() || valid_note(&note));
        ok.then(|| NewDirect {
            name,
            note: (!note.is_empty()).then_some(note),
        })
    }

    /// Makes the code for the new chat; the code sheet then shows it.
    pub(crate) fn create_chat(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.chatting {
            return;
        }
        let Some(new) = self.new_chat_input(cx) else {
            return;
        };
        let Ok(server) = self.creation_server(cx) else { return };
        let action = if self.with_access {
            Action::ContactAccessOn(server, new)
        } else {
            Action::ContactOn(server, new)
        };
        self.cancel_chat(window, cx);
        self.copied = false;
        perform_in(&self.bridge, self.view, action, cx);
        cx.notify();
    }

    pub(crate) fn cancel_chat(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_chat_fields(window, cx);
        self.chatting = false;
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        cx.notify();
    }

    fn clear_chat_fields(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_name
            .update(cx, |field, cx| field.set_value("", window, cx));
        self.chat_note
            .update(cx, |field, cx| field.set_value("", window, cx));
    }

    /// Opens the code sheet, with a code if one was supplied.
    pub(crate) fn enter_code(
        &mut self,
        code: Option<Zeroizing<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_at = None;
        self.popup = None;
        self.joining = true;
        if crate::mobile::is_phone(cx) {
            self.phone_join_code = code.map(|code| invitation_code(&code));
            window.dismiss_virtual_keyboard();
        } else {
            let code = code.unwrap_or_default();
            self.field.update(cx, |field, cx| {
                field.set_value(code.as_str(), window, cx);
                field.focus(window, cx);
            });
        }
        self.note.update(cx, |note, cx| note.set_value("", window, cx));
        cx.notify();
    }

    fn paste_join_code(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .map(Zeroizing::new)
            .unwrap_or_default();
        let code = invitation_code(&text);
        self.phone_paste_problem = if code.is_empty() {
            Some("No code on the clipboard.")
        } else {
            match preview_code(&code) {
                Ok(CodePreview::Group { at_once: false, .. }) => {
                    self.phone_actions_open = false;
                    self.enter_code(Some(code), window, cx);
                    None
                }
                Ok(_) => {
                    self.phone_actions_open = false;
                    perform_in(
                        &self.bridge,
                        self.view,
                        Action::Join(code, None),
                        cx,
                    );
                    None
                }
                Err(problem) => Some(problem.description()),
            }
        };
        cx.notify();
    }

    pub(crate) fn accept(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.joining || self.join_note_problem(cx).is_some() {
            return;
        }
        let code = if crate::mobile::is_phone(cx) {
            let Some(code) = &self.phone_join_code else {
                return;
            };
            if preview_code(code).is_err() {
                return;
            }
            self.phone_join_code.take().unwrap_or_default()
        } else {
            let text = Fields::take(&self.field, window, cx);
            invitation_code(&text)
        };
        let note = Fields::take(&self.note, window, cx);
        let note = note.trim();
        // the note field shows only for a link code: a note typed there
        // does not go with a code that the field no longer shows it for.
        let shown = note_shown(code.as_str());
        let note = (shown && !note.is_empty()).then(|| note.to_owned());
        self.joining = false;
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        if !code.is_empty() {
            perform_in(
                &self.bridge,
                self.view,
                Action::Join(code, note),
                cx,
            );
        }
        cx.notify();
    }

    /// Opens the "New group" sheet with an empty title.
    pub(crate) fn new_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phone_actions_open = false;
        self.phone_actions_close = None;
        self.menu_at = None;
        self.popup = None;
        if crate::mobile::is_phone(cx)
            && crate::mobile::native_member_menus(cx)
        {
            let token = crate::mobile::native_menu_token();
            self.native_creation = Some(token);
            crate::mobile::present_member_menu(token, cx);
            cx.notify();
            return;
        }
        self.naming = true;
        self.group_pending = false;
        self.reset_server(cx);
        self.title_error = None;
        self.title.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
        });
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    /// Makes the group; a bad title keeps the sheet with a reason.
    pub(crate) fn create_group(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.naming
            || self.group_pending
            || self.bridge.read(cx).session.state.group_creation_pending()
        {
            return;
        }
        let text = self.title.read(cx).value().trim().to_owned();
        if !valid_title(&text) {
            self.title_error = Some(BAD_TITLE);
            cx.notify();
            return;
        }
        let server = match self.creation_server(cx) {
            Ok(id) => id,
            Err(reason) => {
                self.title_error = Some(reason);
                cx.notify();
                return;
            }
        };
        perform_in(
            &self.bridge,
            self.view,
            Action::CreateGroupOn(server, text),
            cx,
        );
        self.group_pending =
            self.bridge.read(cx).session.state.group_creation_pending();
        cx.notify();
    }

    pub(crate) fn cancel_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.title.update(cx, |field, cx| field.set_value("", window, cx));
        self.bridge.update(cx, |b, _| {
            b.session.state.cancel_group_auto_open(self.view)
        });
        self.naming = false;
        self.group_pending = false;
        self.title_error = None;
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        cx.notify();
    }

    pub(crate) fn cancel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phone_join_code = None;
        Fields::take(&self.field, window, cx);
        self.note.update(cx, |note, cx| note.set_value("", window, cx));
        self.joining = false;
        if crate::mobile::is_phone(cx) {
            window.dismiss_virtual_keyboard();
        }
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        // the toolkit keeps the clipboard text as a plain string.
        if let Some(shown) = &self.shown_code {
            cx.write_to_clipboard(ClipboardItem::new_string(
                shown.code.as_str().to_owned(),
            ));
            self.copied = true;
        }
        cx.notify();
    }

    // The QR code is made once for each new invitation.
    fn sync_qr(&mut self, cx: &App) {
        let state = &self.bridge.read(cx).session.state;
        let Panel::Invitation(code) = &state.view_in(self.view).panel
        else {
            self.shown_code = None;
            return;
        };
        if self
            .shown_code
            .as_ref()
            .is_some_and(|shown| &shown.code == code)
        {
            return;
        }
        self.shown_code = QrModules::new(code).map(|modules| ShownCode {
            code: code.clone(),
            server: im_core::group::contact::ContactCode::read(code)
                .ok()
                .map(|code| {
                    format!(
                        " on {}",
                        im_app::text::clean_text(&code.endpoint)
                    )
                })
                .unwrap_or_default(),
            qr: Rc::new(modules),
            gives_access: matches!(
                preview_code(code),
                Ok(CodePreview::Direct { access: true, .. })
            ),
        });
        self.copied = false;
    }

    fn invitation(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(shown) = &self.shown_code else {
            return nothing().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let view = self.view;
        let bridge = self.bridge.clone();
        let copied = if self.copied { "Copied" } else { "Copy" };
        let server = &shown.server;
        let with_access = shown.gives_access;
        let text = if with_access {
            format!(
                "Send this code to one person. It gives the chat and \
                 access to this server{server}. It works once and ends \
                 in 24 hours. Send it on a channel that you trust."
            )
        } else {
            format!(
                "Send this code to one person. It works once{server}. \
                 Send it on a channel that you trust."
            )
        };
        // the sheet is 440 px wide, less in a narrow window, with 20 px
        // of padding on each side.
        let width = f32::from(window.viewport_size().width).min(440.);
        let free = width - 2. * SHEET_PADDING;
        let close =
            super::sheet_close("close", cx).on_click(move |_, _, cx| {
                perform_in(&bridge, view, Action::ClosePanel, cx)
            });
        let (card, close) =
            super::sheet_with_close("Invite a person", close, cx);
        let card = card
            .child(
                div()
                    .debug_selector(move || {
                        if with_access {
                            "invite-access-description".into()
                        } else {
                            "invite-chat-description".into()
                        }
                    })
                    .text_sm()
                    .text_color(muted)
                    .child(text),
            )
            .child(
                buttons(cx).children(close).child(
                    form_button("copy", cx)
                        .primary()
                        .label(copied)
                        .debug_selector(|| "invite-copy".into())
                        .on_click(
                            cx.listener(|this, _, _, cx| this.copy(cx)),
                        ),
                ),
            )
            // the buttons stay above the code, so that a narrow or low
            // window cannot push them out of sight.
            .child(
                div()
                    .flex()
                    .justify_center()
                    .child(qr_code(&shown.qr, free)),
            )
            .child(
                div()
                    .text_xs()
                    .when(!crate::mobile::is_phone(cx), |label| {
                        label.font_family("Menlo")
                    })
                    .text_color(muted)
                    .max_h(px(48.))
                    .overflow_hidden()
                    .child(im_app::text::invitation_summary(&shown.code)),
            );
        let card = div()
            .id("invite-sheet")
            .max_h_full()
            .max_w_full()
            .overflow_y_scroll()
            .child(card);
        let card = div().max_h_full().max_w_full().flex().child(card);
        layer(card, cx).into_any_element()
    }

    fn join(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let phone = crate::mobile::is_phone(cx);
        let typed_code;
        let code = if phone {
            self.phone_join_code.as_deref().map_or("", String::as_str)
        } else {
            typed_code = invitation_code(&Fields::peek(&self.field, cx));
            typed_code.as_str()
        };
        let note_problem = self.join_note_problem(cx);
        let valid = (!phone || preview_code(code).is_ok())
            && note_problem.is_none();
        let group = note_shown(code);
        let line = preview_line(code);
        let title =
            if phone { "Accept invitation" } else { "Enter a code" };
        let card = sheet(title, cx).when(!phone, |card| {
            card.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Paste the invitation code that you got."),
            )
            .child(form_input(&self.field, cx))
        });
        let card = card
            .children(line.map(|line| {
                div()
                    .debug_selector(|| "join-code-preview".into())
                    .text_sm()
                    .text_color(muted)
                    .child(line)
            }))
            .children(group.then(|| {
                div()
                    .debug_selector(|| "join-note".into())
                    .child(name_input(&self.note, MAX_TITLE, cx))
            }))
            .children(
                note_problem.map(|text| {
                    field_problem("join-note-problem", text, cx)
                }),
            )
            .child(
                buttons(cx)
                    .when(!phone, |row| {
                        row.child(
                            form_button("cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.cancel(window, cx)
                                    },
                                )),
                        )
                    })
                    .child(
                        form_button("accept", cx)
                            .primary()
                            .debug_selector(|| "accept-join-code".into())
                            .label("Accept")
                            .disabled(!valid)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.accept(window, cx)
                                },
                            )),
                    ),
            );
        let dismiss = cx.listener(|this, _, window, cx| {
            this.cancel(window, cx);
        });
        phone_input_layer(
            card,
            "enter-code-form",
            move |window, cx| dismiss(&(), window, cx),
            cx,
        )
        .into_any_element()
    }
}

/// The reason under the fields of a sheet whose button is off.
fn field_problem(
    name: &'static str,
    text: String,
    cx: &App,
) -> impl IntoElement {
    div()
        .debug_selector(move || name.into())
        .text_sm()
        .text_color(cx.theme().danger)
        .child(text)
}

impl NewChat {
    fn chat_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let phone = crate::mobile::is_phone(cx);
        let server = " on the selected server";
        let ready = self.new_chat_input(cx).is_some();
        let title = if phone { "Invite someone" } else { "New chat" };
        let name_problem =
            typed_problem("chat name", &self.chat_name.read(cx).value())
                .map(|text| field_problem("chat-name-problem", text, cx));
        let note_problem =
            typed_problem("note", &self.chat_note.read(cx).value())
                .map(|text| field_problem("chat-note-problem", text, cx));
        let card = sheet(title, cx).when(phone, |card| {
            card.child(name_input(&self.chat_name, MAX_TITLE, cx))
                .child(name_input(&self.chat_note, MAX_TITLE, cx))
                .child(self.invitation_choice(cx))
        });
        let card = card
            .child(self.server_picker(false, cx))
            .when(!phone, |card| {
                card.child(div().text_sm().text_color(muted).child(
                    format!(
                "The name stays on this device. The receiver sees the \
                 note before the chat starts. The code is made{server}."
            ),
                ))
                .child(name_input(&self.chat_name, MAX_TITLE, cx))
                .child(name_input(
                    &self.chat_note,
                    MAX_TITLE,
                    cx,
                ))
            })
            .children(name_problem)
            .children(note_problem)
            .child(
                buttons(cx)
                    .when(!phone, |row| {
                        row.child(
                            form_button("chat-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.cancel_chat(window, cx)
                                    },
                                )),
                        )
                    })
                    .child(
                        form_button("chat-create", cx)
                            .primary()
                            .label("Create")
                            .debug_selector(|| "invite-create".into())
                            .disabled(!ready)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.create_chat(window, cx)
                                },
                            )),
                    ),
            );
        let dismiss = cx.listener(|this, _, window, cx| {
            this.cancel_chat(window, cx);
        });
        phone_input_layer(
            card,
            "invite-someone-form",
            move |window, cx| dismiss(&(), window, cx),
            cx,
        )
        .into_any_element()
    }

    fn invitation_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        let snapshot = &self.bridge.read(cx).session.state.snapshot;
        let gateways = &snapshot.gateways;
        let chosen = im_app::servers::choose(gateways, self.server);
        let problem = match &chosen {
            Ok(server) => im_app::servers::invitation_problem(server),
            Err(problem) => Some(*problem),
        };
        let muted = cx.theme().muted_foreground;
        let left = chosen
            .as_ref()
            .ok()
            .and_then(|g| g.invite_balance)
            .map(|(left, _)| left)
            .filter(|left| *left > 0);
        let server = chosen
            .as_ref()
            .ok()
            .map(|g| format!(" on {}", im_app::text::clean_text(&g.name)))
            .unwrap_or_default();
        let cost = match left {
            Some(left) => format!("1 of {left} invitations{server}"),
            None => format!("1 invitation{server}"),
        };
        let mut choices = div().flex().gap_2();
        for (access, label) in
            [(false, "Private chat"), (true, "Server access")]
        {
            choices = choices.child(
                form_button(label, cx)
                    .label(label)
                    .debug_selector(move || label.into())
                    .selected(self.with_access == access)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.with_access = access;
                        cx.notify();
                    })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(choices)
            .child(div().text_sm().text_color(muted).child(format!(
                "Server access includes a private chat and uses {cost}."
            )))
            .children(problem.filter(|_| self.with_access).map(|reason| {
                div()
                    .debug_selector(|| "invite-access-reason".into())
                    .text_sm()
                    .text_color(muted)
                    .child(reason)
            }))
            .into_any_element()
    }

    fn group_sheet(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let phone = crate::mobile::is_phone(cx);
        let viewport = window.viewport_size();
        let compact = phone
            && (viewport.width > viewport.height
                || crate::mobile::content_bounds(window, cx).size.height
                    < px(240.));
        let title = if phone { "Create group" } else { "New group" };
        let field = div()
            .debug_selector(|| "group-title-input".into())
            .child(name_input(&self.title, MAX_TITLE, cx));
        let create = |cx: &Context<Self>| {
            form_button("group-create", cx)
                .debug_selector(|| "group-create".into())
                .primary()
                .label(if self.group_pending {
                    "Creating…"
                } else {
                    "Create"
                })
                .disabled(
                    self.group_pending
                        || self
                            .bridge
                            .read(cx)
                            .session
                            .state
                            .group_creation_pending()
                        || self.creation_server(cx).is_err()
                        || !valid_title(
                            self.title.read(cx).value().trim(),
                        ),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.create_group(window, cx)
                }))
        };
        let mut card = sheet(title, cx);
        if compact {
            card = card
                .p_2()
                .gap(px(2.))
                .child(super::field_row(field, create(cx)));
        } else {
            card = card
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(CREATE_GROUP_HINT),
                )
                .child(field);
        }
        card = card.child(self.server_picker(compact, cx));
        let title_problem =
            typed_problem("title", &self.title.read(cx).value());
        if let Some(error) =
            title_problem.or(self.title_error.map(str::to_owned))
        {
            card = card.child(
                div()
                    .debug_selector(|| "group-title-error".into())
                    .text_sm()
                    .text_color(danger)
                    .child(error),
            );
        }
        if !compact {
            let row = buttons(cx).when(!phone, |row| {
                row.child(
                    form_button("group-cancel", cx)
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_group(window, cx)
                        })),
                )
            });
            card = card.child(row.child(create(cx)));
        }
        let dismiss = cx.listener(|this, _, window, cx| {
            this.cancel_group(window, cx);
        });
        phone_input_layer(
            card,
            "create-group-form",
            move |window, cx| dismiss(&(), window, cx),
            cx,
        )
        .into_any_element()
    }
}

/// The items of the New menu. A new contact and a new group need
/// access. A person can always enter a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NewItem {
    Invite,
    InviteAccess,
    NoAccess,
    EnterCode,
    Group,
    /// Saved messages: notes to self.
    Saved,
}

fn new_items(has_access: bool) -> Vec<NewItem> {
    if has_access {
        vec![
            NewItem::Invite,
            NewItem::InviteAccess,
            NewItem::EnterCode,
            NewItem::Group,
            NewItem::Saved,
        ]
    } else {
        vec![NewItem::NoAccess, NewItem::EnterCode]
    }
}

/// A note goes only with a group link code: a one-time code admits at
/// once, and nobody reads it.
fn note_shown(code: &str) -> bool {
    matches!(
        preview_code(code),
        Ok(CodePreview::Group { at_once: false, .. })
    )
}

/// The size of one QR module in px for `free` px of width: the code
/// shrinks in a narrow window, from 4 px down to 2 px (still readable
/// by a phone camera at this size).
pub(super) fn module_size(side: usize, free: f32) -> f32 {
    (free / side.max(1) as f32).floor().clamp(2., MODULE)
}

pub(super) fn qr_code(qr: &Rc<QrModules>, free: f32) -> AnyElement {
    let module = module_size(qr.side, free);
    let side = qr.side as f32 * module;
    let qr = qr.clone();
    div()
        .bg(gpui::white())
        .size(px(side))
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<gpui::Pixels>, _, window, _| {
                    let step = px(module);
                    for y in 0..qr.side {
                        for x in 0..qr.side {
                            if !qr.is_dark(x, y) {
                                continue;
                            }
                            let origin = bounds.origin
                                + point(step * x as f32, step * y as f32);
                            window.paint_quad(fill(
                                Bounds::new(origin, size(step, step)),
                                gpui::black(),
                            ));
                        }
                    }
                },
            )
            .size_full(),
        )
        .into_any_element()
}

impl Render for NewChat {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.sync_qr(cx);
        let mut layers = div().absolute().inset_0();
        let mut shown = false;
        if self.phone_actions_open {
            layers = layers.child(self.phone_actions(cx));
            shown = true;
        }
        if let (Some(at), Some(menu)) = (self.menu_at, self.popup.clone())
        {
            let menu = anchored()
                .position(at)
                .anchor(Anchor::TopRight)
                .snap_to_window()
                .child(menu);
            layers = layers.child(deferred(menu));
            shown = true;
        }
        if self.shown_code.is_some() {
            layers = layers.child(self.invitation(window, cx));
            shown = true;
        }
        if self.joining {
            layers = layers.child(self.join(cx));
            shown = true;
        }
        if self.chatting {
            layers = layers.child(self.chat_sheet(cx));
            shown = true;
        }
        if self.naming {
            layers = layers.child(self.group_sheet(window, cx));
            shown = true;
        }
        if !shown {
            return nothing().into_any_element();
        }
        layers.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{new_items, NewChat, NewItem};
    use crate::bridge::Bridge;
    use gpui::{
        px, AppContext, Entity, TestAppContext, VisualTestContext,
    };
    use im_app::view::ViewId;
    use zeroize::Zeroizing;

    #[test]
    fn with_no_access_new_contact_and_group_are_off() {
        assert_eq!(
            new_items(true),
            [
                NewItem::Invite,
                NewItem::InviteAccess,
                NewItem::EnterCode,
                NewItem::Group,
                NewItem::Saved
            ]
        );
        assert_eq!(
            new_items(false),
            [NewItem::NoAccess, NewItem::EnterCode]
        );
    }

    fn phone_view(
        cx: &mut TestAppContext,
        has_access: bool,
    ) -> (Entity<NewChat>, Entity<Bridge>, &mut VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let snapshot = &mut bridge.session.state.snapshot;
        snapshot.has_access = has_access;
        snapshot.gateways =
            vec![crate::model::fixtures::gateway(1, "home")];
        snapshot.gateways[0].can_create = has_access;
        let bridge = cx.new(|_| bridge);
        let (view, cx) = cx.add_window_view({
            let bridge = bridge.clone();
            move |window, cx| {
                NewChat::new(bridge, ViewId::MAIN, window, cx)
            }
        });
        cx.simulate_resize(gpui::size(gpui::px(390.), gpui::px(700.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        (view, bridge, cx)
    }

    fn choose_new_item(
        view: &Entity<NewChat>,
        id: &'static str,
        cx: &mut VisualTestContext,
    ) {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu(
                    gpui::point(gpui::px(300.), gpui::px(40.)),
                    window,
                    cx,
                );
            })
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("list-actions-sheet").unwrap();
        assert!((panel.center().x - gpui::px(195.)).abs() <= gpui::px(1.));
        assert!((panel.center().y - gpui::px(350.)).abs() <= gpui::px(1.));
        let item = cx.debug_bounds(id).unwrap().center();
        cx.simulate_click(item, Default::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_new_form_does_not_reuse_the_previous_server_as_a_default(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        bridge.update(cx, |b, cx| {
            b.session
                .state
                .snapshot
                .gateways
                .push(crate::model::fixtures::gateway(7, "Second"));
            cx.notify();
        });
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.server = Some(7);
            v.cancel_group(window, cx);
            v.new_group(window, cx);
            assert_eq!(v.server, None);
            assert!(!v.choosing_server);
            assert!(v.creation_server(cx).is_err());
        });
    }

    #[gpui::test]
    fn desktop_new_chat_requires_a_target_and_uses_its_invitation_budget(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = cx.new(|_| {
            let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
            let mut first = crate::model::fixtures::gateway(1, "First");
            first.invite_balance = Some((0, 0));
            b.session.state.snapshot.gateways = vec![
                first,
                crate::model::fixtures::gateway(7, "Invited server"),
            ];
            b
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(bridge.clone(), ViewId::MAIN, window, cx)
        });
        view.update_in(cx, |v, window, cx| {
            v.invite_access(window, cx);
            v.chat_name.update(cx, |f, cx| f.set_value("Ann", window, cx));
            v.create_chat(window, cx);
            assert!(v.chatting);
        });
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
        cx.run_until_parked();
        let open =
            cx.debug_bounds("creation-server-open").unwrap().center();
        cx.simulate_click(open, Default::default());
        cx.run_until_parked();
        let at = cx.debug_bounds("creation-server-7").unwrap().center();
        cx.simulate_click(at, Default::default());
        view.update_in(cx, |v, window, cx| v.create_chat(window, cx));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            ["ContactAccessOn 7 Ann"]
        );
    }

    #[gpui::test]
    fn phone_group_failure_keeps_input_and_retries_the_same_server(
        cx: &mut TestAppContext,
    ) {
        use im_app::worker::Event;
        let (view, bridge, cx) = phone_view(cx, true);
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.title.update(cx, |f, cx| {
                f.set_value("Retry group", window, cx)
            });
            v.create_group(window, cx);
            v.create_group(window, cx);
        });
        assert_eq!(bridge.read_with(cx, |b, _| b.performed.len()), 1);
        bridge.update(cx, |b, cx| {
            b.session
                .state
                .apply(Event::GroupCreationFailed("Unavailable"));
            cx.notify();
        });
        cx.run_until_parked();
        view.update_in(cx, |v, window, cx| {
            assert!(v.naming && !v.group_pending);
            assert_eq!(v.server, Some(1));
            assert_eq!(v.title.read(cx).value().as_str(), "Retry group");
            assert_eq!(v.title_error, Some("Unavailable"));
            v.create_group(window, cx);
        });
        assert_eq!(bridge.read_with(cx, |b, _| b.performed.len()), 2);
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            let mut chat = crate::model::fixtures::group(
                "made",
                "Retry group",
                im_core::group::Rights::ALL,
            );
            chat.gateway = "home".into();
            snapshot.chats.push(chat);
            b.session.state.apply(Event::Created("made".into(), snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.naming));
    }

    #[gpui::test]
    fn phone_group_never_replaces_a_removed_selected_server(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.title.update(cx, |f, cx| {
                f.set_value("Keep the choice", window, cx)
            });
        });
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.gateways.clear();
            b.session
                .state
                .snapshot
                .gateways
                .push(crate::model::fixtures::gateway(7, "Replacement"));
            cx.notify();
        });
        view.update_in(cx, |v, window, cx| {
            assert!(v.creation_server(cx).is_err());
            v.create_group(window, cx);
            assert_eq!(v.server, Some(1));
            assert!(v.naming);
        });
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
    }

    #[gpui::test]
    fn phone_group_offline_retry_preserves_title_and_selection(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.title.update(cx, |f, cx| f.set_value("Offline", window, cx));
        });
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.gateways[0].problem =
                Some(im_core::client::Problem::Unavailable);
            cx.notify();
        });
        view.update_in(cx, |v, window, cx| v.create_group(window, cx));
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
        bridge.update(cx, |b, cx| {
            b.session.state.snapshot.gateways[0].problem = None;
            cx.notify();
        });
        view.update_in(cx, |v, window, cx| v.create_group(window, cx));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            ["CreateGroupOn 1 Offline"]
        );
    }

    #[gpui::test]
    fn phone_group_completion_does_not_close_a_new_form(
        cx: &mut TestAppContext,
    ) {
        use im_app::worker::Event;
        let (view, bridge, cx) = phone_view(cx, true);
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.title.update(cx, |f, cx| f.set_value("Old", window, cx));
            v.create_group(window, cx);
            v.cancel_group(window, cx);
            v.new_group(window, cx);
            v.title
                .update(cx, |f, cx| f.set_value("New draft", window, cx));
        });
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            snapshot.chats.push(crate::model::fixtures::group(
                "old",
                "Old",
                im_core::group::Rights::ALL,
            ));
            b.session.state.apply(Event::Created("old".into(), snapshot));
            cx.notify();
        });
        cx.run_until_parked();
        view.update_in(cx, |v, _, cx| {
            assert!(v.naming && !v.group_pending);
            assert_eq!(v.title.read(cx).value().as_str(), "New draft");
        });
    }

    #[gpui::test]
    fn phone_new_group_requires_an_explicit_server_choice(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        bridge.update(cx, |b, cx| {
            b.session
                .state
                .snapshot
                .gateways
                .push(crate::model::fixtures::gateway(7, "Second"));
            cx.notify();
        });
        view.update_in(cx, |v, window, cx| {
            v.new_group(window, cx);
            v.title.update(cx, |f, cx| {
                f.set_value("Chosen group", window, cx)
            });
        });
        cx.run_until_parked();
        let open =
            cx.debug_bounds("creation-server-open").unwrap().center();
        cx.simulate_click(open, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("creation-server-1").is_some());
        assert!(cx.debug_bounds("creation-server-7").is_some());
        view.update_in(cx, |v, window, cx| v.create_group(window, cx));
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
        let at = cx.debug_bounds("creation-server-7").unwrap().center();
        cx.simulate_click(at, Default::default());
        view.update_in(cx, |v, window, cx| v.create_group(window, cx));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            ["CreateGroupOn 7 Chosen group"]
        );
    }

    #[gpui::test]
    fn phone_new_group_is_available_after_access_to_another_server(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, false);
        bridge.update(cx, |b, cx| {
            let s = &mut b.session.state.snapshot;
            s.has_access = false;
            s.gateways[0].can_create = false;
            s.gateways.push(crate::model::fixtures::gateway(7, "Granted"));
            cx.notify();
        });
        choose_new_item(&view, "actions-group", cx);
        assert!(view.read_with(cx, |v, _| v.naming));
    }

    #[gpui::test]
    fn phone_saved_messages_needs_access(cx: &mut TestAppContext) {
        let (view, _, cx) = phone_view(cx, false);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu(gpui::point(px(300.), px(40.)), window, cx);
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("actions-saved").is_none());
    }

    #[gpui::test]
    fn phone_list_can_open_saved_messages(cx: &mut TestAppContext) {
        let (view, bridge, cx) = phone_view(cx, true);
        choose_new_item(&view, "actions-saved", cx);
        assert!(cx.debug_bounds("list-actions-sheet").is_none());
        assert!(bridge.read_with(cx, |b, _| b
            .performed
            .contains(&"OpenSaved".to_owned())));
    }

    #[gpui::test]
    fn phone_new_menu_opens_forms_in_order(cx: &mut TestAppContext) {
        let (view, _, cx) = phone_view(cx, true);
        let outside = gpui::point(gpui::px(10.), gpui::px(650.));
        choose_new_item(&view, "actions-group", cx);
        assert!(view.read_with(cx, |view, _| view.naming));
        cx.simulate_click(outside, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.naming));

        choose_new_item(&view, "actions-invite", cx);
        assert!(view.read_with(cx, |view, _| view.chatting));
        cx.simulate_click(outside, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.chatting));

        choose_new_item(&view, "actions-code", cx);
        assert!(!view.read_with(cx, |view, _| view.joining));
        assert!(cx.debug_bounds("paste-code-problem").is_some());
    }

    #[gpui::test]
    fn phone_list_actions_close_on_a_tap_outside(cx: &mut TestAppContext) {
        let (view, _, cx) = phone_view(cx, true);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu(
                    gpui::point(gpui::px(300.), gpui::px(40.)),
                    window,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        let panel = cx.debug_bounds("list-actions-sheet").unwrap();
        cx.simulate_click(
            panel.origin + gpui::point(gpui::px(8.), gpui::px(8.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-actions-sheet").is_some());
        cx.simulate_click(
            gpui::point(gpui::px(10.), gpui::px(650.)),
            Default::default(),
        );
        cx.run_until_parked();
        assert!(cx.debug_bounds("list-actions-sheet").is_none());
    }

    #[gpui::test]
    fn phone_new_menu_can_join_without_access(cx: &mut TestAppContext) {
        let (view, _, cx) = phone_view(cx, false);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu(
                    gpui::point(gpui::px(300.), gpui::px(40.)),
                    window,
                    cx,
                );
            })
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("actions-group").is_none());
        assert!(cx.debug_bounds("actions-invite").is_none());
        assert!(cx.debug_bounds("actions-settings").is_some());
        let code = cx.debug_bounds("actions-code").unwrap().center();
        cx.simulate_click(code, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.joining));
        assert!(cx.debug_bounds("paste-code-problem").is_some());
    }

    #[gpui::test]
    fn phone_invitation_keeps_fields_and_uses_the_selected_type(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        choose_new_item(&view, "actions-invite", cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.chat_name.update(cx, |f, cx| {
                    f.set_value(" Ann ", window, cx);
                });
                view.chat_note.update(cx, |f, cx| {
                    f.set_value(" from work ", window, cx);
                });
            });
        });
        cx.run_until_parked();
        for (label, with_access) in [
            ("Server access", true),
            ("Private chat", false),
            ("Server access", true),
        ] {
            let choice = cx.debug_bounds(label).unwrap().center();
            cx.simulate_click(choice, Default::default());
            cx.run_until_parked();
            assert_eq!(
                view.read_with(cx, |view, _| view.with_access),
                with_access
            );
            assert!(bridge.read_with(cx, |bridge, _| {
                bridge.performed.is_empty()
            }));
        }
        let create = cx.debug_bounds("invite-create").unwrap().center();
        cx.simulate_click(create, Default::default());
        assert_eq!(
            bridge.read_with(cx, |bridge, _| bridge.performed.clone()),
            ["ContactAccessOn 1 Ann note from work"]
        );

        choose_new_item(&view, "actions-invite", cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.chat_name.update(cx, |f, cx| {
                    f.set_value("Bob", window, cx);
                });
                view.create_chat(window, cx);
            });
        });
        assert_eq!(
            bridge.read_with(cx, |bridge, _| bridge.performed.clone()),
            ["ContactAccessOn 1 Ann note from work", "ContactOn 1 Bob"]
        );
    }

    #[gpui::test]
    fn a_field_takes_no_more_than_its_limit(cx: &mut TestAppContext) {
        use gpui_component::input::Paste;
        let (view, _, cx) = phone_view(cx, true);
        choose_new_item(&view, "actions-invite", cx);
        let note = view.read_with(cx, |view, _| view.chat_note.clone());
        let paste = |text: String, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                note.update(cx, |field, cx| field.focus(window, cx));
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                    text,
                ));
                window.dispatch_action(Box::new(Paste), cx);
            });
            cx.run_until_parked();
            note.read_with(cx, |field, _| field.value().to_string())
        };
        // a paste of megabytes puts in the part that fits
        assert_eq!(paste("я".repeat(2_000_000), cx), "я".repeat(32));
        // a full field takes no more, from a paste or a key
        assert_eq!(paste("abc".into(), cx), "я".repeat(32));
        cx.simulate_input("x");
        let now = note.read_with(cx, |field, _| field.value().to_string());
        assert_eq!(now, "я".repeat(32));
        cx.simulate_keystrokes("backspace");
        cx.simulate_input("xyz");
        let now = note.read_with(cx, |field, _| field.value().to_string());
        assert_eq!(now, format!("{}xy", "я".repeat(31)));
        assert!(cx.debug_bounds("chat-note-problem").is_none());
    }

    #[gpui::test]
    fn a_bad_join_note_keeps_the_sheet_and_the_text(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, false);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.enter_code(
                    Some(group_code(im_core::group::InviteKind::Link)),
                    window,
                    cx,
                );
                view.note.update(cx, |f, cx| {
                    f.set_value("a\u{202e}b", window, cx)
                });
                view.accept(window, cx);
                assert!(view.joining);
                assert_eq!(view.note.read(cx).value(), "a\u{202e}b");
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("join-note-problem").is_some());
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
    }

    #[gpui::test]
    fn phone_server_access_explains_a_blocked_invitation(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        bridge.update(cx, |bridge, cx| {
            bridge.session.state.snapshot.gateways[0].invite_balance =
                Some((0, 0));
            cx.notify();
        });
        choose_new_item(&view, "actions-invite", cx);
        let at = cx.debug_bounds("Server access").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(view.read_with(cx, |view, _| view.with_access));
        assert!(cx.debug_bounds("invite-access-reason").is_some());
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.chat_name.update(cx, |field, cx| {
                    field.set_value("Ann", window, cx);
                });
                view.create_chat(window, cx);
            });
        });
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
        let at = cx.debug_bounds("Private chat").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.with_access));
    }

    #[gpui::test]
    fn phone_invitation_rechecks_the_balance_before_create(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        choose_new_item(&view, "actions-invite", cx);
        let access = cx.debug_bounds("Server access").unwrap().center();
        cx.simulate_click(access, Default::default());
        cx.update(|window, cx| {
            bridge.update(cx, |bridge, cx| {
                bridge.session.state.snapshot.gateways[0].invite_balance =
                    Some((0, 0));
                cx.notify();
            });
            view.update(cx, |view, cx| {
                view.chat_name.update(cx, |f, cx| {
                    f.set_value("Ann", window, cx);
                });
                view.create_chat(window, cx);
                assert!(view.chatting);
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("invite-access-reason").is_some());
        assert!(
            bridge.read_with(cx, |bridge, _| bridge.performed.is_empty())
        );
        let private = cx.debug_bounds("Private chat").unwrap().center();
        cx.simulate_click(private, Default::default());
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.create_chat(window, cx));
        });
        assert_eq!(
            bridge.read_with(cx, |bridge, _| bridge.performed.clone()),
            ["ContactOn 1 Ann"]
        );
    }

    #[test]
    fn the_module_fits_the_free_width() {
        use super::module_size;
        assert_eq!(module_size(57, 280.), 4.);
        assert_eq!(module_size(97, 280.), 2.);
        assert_eq!(module_size(200, 280.), 2.);
    }

    #[gpui::test]
    fn the_copy_button_stays_in_a_narrow_window(cx: &mut TestAppContext) {
        use im_app::worker::Event;
        use im_core::client::Snapshot;
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let shot = || Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: Vec::new(),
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
        };
        bridge.session.state.apply(Event::Ready(shot()));
        let code = format!("tnom:{}", "A".repeat(557));
        bridge
            .session
            .state
            .apply(Event::Invitation(Zeroizing::new(code), shot()));
        let bridge = cx.new(|_| bridge);
        let (_view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(bridge, ViewId::MAIN, window, cx)
        });
        let window = gpui::size(gpui::px(360.), gpui::px(400.));
        cx.simulate_resize(window);
        cx.run_until_parked();
        let copy = cx.debug_bounds("invite-copy").expect("Copy is drawn");
        assert!(copy.right() <= window.width, "{copy:?}");
        assert!(copy.bottom() <= window.height, "{copy:?}");
        assert!(copy.left() >= gpui::px(0.) && copy.top() >= gpui::px(0.));
    }

    #[gpui::test]
    fn a_long_reason_in_the_menu_wraps(cx: &mut TestAppContext) {
        use im_app::worker::Event;
        use im_core::client::{GatewayView, Snapshot};
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.apply(Event::Ready(Snapshot {
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            has_self: true,
            has_access: true,
            chats: Vec::new(),
            own_label: String::new(),
            server: String::new(),
            gateways: vec![GatewayView {
                confirmed: true,
                key: im_core::client::ServerKey([0; 32]),
                alias: None,
                remove_problem: None,
                id: 1,
                name: "174.138.2.230".into(),
                endpoint: String::new(),
                registered: true,
                can_create: true,
                chat_tokens: 0,
                problem: None,
                halted: None,
                halted_chat: None,
                invite_balance: Some((0, 1_800_000_000)),
                invite_delayed: false,
                self_group: true,
            }],
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        let bridge = cx.new(|_| bridge);
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(bridge, ViewId::MAIN, window, cx)
        });
        let window = gpui::size(gpui::px(800.), gpui::px(600.));
        cx.simulate_resize(window);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu(
                    gpui::point(gpui::px(700.), gpui::px(40.)),
                    window,
                    cx,
                )
            })
        });
        cx.run_until_parked();
        let label = cx.debug_bounds("menu-label").expect("the reason");
        assert!(label.size.width <= gpui::px(320.), "{label:?}");
        assert!(label.right() <= window.width, "{label:?}");
    }

    fn group_code(kind: im_core::group::InviteKind) -> Zeroizing<String> {
        use im_core::group::contact::{ContactCode, GroupAdmission};
        use im_core::group::GroupKind;
        use im_wire::Fixed;
        ContactCode {
            endpoint: "gw.test:7443".into(),
            pin: Fixed([1; 32]),
            join_box: Fixed([2; 32]),
            write: Fixed([3; 32]),
            secret: Zeroizing::new([4; 32]),
            expires_at: u64::MAX / 2,
            kind: GroupKind::Group,
            title: Some("Team".into()),
            admission: Some(GroupAdmission {
                group_id: Fixed([8; 32]),
                kind,
            }),
            right: None,
            note: None,
        }
        .encode()
        .unwrap()
    }

    #[gpui::test]
    fn group_code_does_not_claim_to_give_server_access(
        cx: &mut TestAppContext,
    ) {
        use im_app::worker::Event;
        use im_core::group::InviteKind;
        let (view, bridge, cx) = phone_view(cx, true);
        cx.update(|_, cx| {
            view.update(cx, |view, _| view.with_access = true);
            bridge.update(cx, |bridge, cx| {
                let state = &mut bridge.session.state;
                state.apply(Event::Invitation(
                    group_code(InviteKind::Once),
                    state.snapshot.clone(),
                ));
                cx.notify();
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("invite-copy").is_some());
        assert!(cx.debug_bounds("invite-chat-description").is_some());
    }

    #[gpui::test]
    fn a_hidden_note_is_not_sent(cx: &mut TestAppContext) {
        use im_core::group::InviteKind;
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.enter_code(
                    Some(group_code(InviteKind::Link)),
                    window,
                    cx,
                );
                view.note.update(cx, |f, cx| {
                    f.set_value("from work", window, cx)
                });
                // the person pastes a one-time code over the link code
                let once = group_code(InviteKind::Once);
                view.field.update(cx, |f, cx| {
                    f.set_value(once.as_str(), window, cx)
                });
                view.accept(window, cx);
            })
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed.len(), 1);
        assert!(!performed[0].contains("note"), "{}", performed[0]);
    }

    #[gpui::test]
    fn phone_group_submits_once_on_return(cx: &mut TestAppContext) {
        let (view, bridge, cx) = phone_view(cx, true);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.new_group(window, cx));
        });
        cx.run_until_parked();

        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(cx.debug_bounds("group-title-error").is_some());

        cx.simulate_input("Keyboard group");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert!(view
            .read_with(cx, |view, _| view.naming && view.group_pending));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            ["CreateGroupOn 1 Keyboard group"],
        );
    }

    #[gpui::test]
    fn phone_group_can_submit_above_the_landscape_keyboard(
        cx: &mut TestAppContext,
    ) {
        let (view, bridge, cx) = phone_view(cx, true);
        cx.simulate_resize(gpui::size(px(750.), px(145.)));
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.new_group(window, cx));
        });
        cx.run_until_parked();
        let title = cx.debug_bounds("group-title-input").unwrap();
        let create = cx.debug_bounds("group-create").unwrap();
        assert_eq!(title.center().y, create.center().y);
        assert!(create.bottom() <= px(145.));
        let server = cx.debug_bounds("creation-server-open").unwrap();
        assert!(server.bottom() <= px(145.), "{server:?}");

        cx.simulate_input("Landscape group");
        cx.simulate_click(create.center(), Default::default());
        cx.run_until_parked();
        assert!(view
            .read_with(cx, |view, _| view.naming && view.group_pending));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            ["CreateGroupOn 1 Landscape group"],
        );
    }

    #[gpui::test]
    fn phone_menu_pastes_once_or_offers_a_note_for_a_group_link(
        cx: &mut TestAppContext,
    ) {
        use gpui::ClipboardItem;
        use im_core::group::InviteKind;
        let (view, bridge, cx) = phone_view(cx, false);

        let once = group_code(InviteKind::Once);
        cx.write_to_clipboard(ClipboardItem::new_string(format!(
            "/join {}",
            once.as_str()
        )));
        choose_new_item(&view, "actions-code", cx);
        assert!(!view.read_with(cx, |view, _| view.joining));
        assert!(cx.debug_bounds("list-actions-sheet").is_none());
        let performed = format!("Join {}", once.as_str());
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            std::slice::from_ref(&performed),
        );

        let link = group_code(InviteKind::Link);
        cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
        choose_new_item(&view, "actions-code", cx);
        assert!(cx.debug_bounds("join-note").is_some());
        assert_eq!(bridge.read_with(cx, |b, _| b.performed.len()), 1);

        let accept = cx.debug_bounds("accept-join-code").unwrap().center();
        cx.simulate_click(accept, Default::default());
        cx.run_until_parked();
        assert!(!view.read_with(cx, |view, _| view.joining));
        assert_eq!(
            bridge.read_with(cx, |b, _| b.performed.clone()),
            [performed, format!("Join {}", link.as_str())],
        );
    }

    #[gpui::test]
    fn the_join_sheet_has_no_note_for_an_at_once_code(
        cx: &mut TestAppContext,
    ) {
        use im_core::group::InviteKind;
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(bridge, ViewId::MAIN, window, cx)
        });
        for (kind, note) in
            [(InviteKind::Link, true), (InviteKind::Once, false)]
        {
            cx.update(|window, cx| {
                view.update(cx, |view, cx| {
                    view.enter_code(Some(group_code(kind)), window, cx)
                })
            });
            cx.run_until_parked();
            assert_eq!(
                cx.debug_bounds("join-note").is_some(),
                note,
                "{kind:?}"
            );
        }
    }

    #[gpui::test]
    fn accept_in_the_join_sheet_performs_join(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let code = "│ tnom:abc\n│ def │".to_owned();
                let code = Zeroizing::new(code);
                view.enter_code(Some(code), window, cx);
                assert!(view.joining);
                view.accept(window, cx);
                assert!(!view.joining);
                assert_eq!(view.field.read(cx).value().as_ref(), "");
                // The note is empty each time and trimmed.
                view.enter_code(
                    Some(group_code(im_core::group::InviteKind::Link)),
                    window,
                    cx,
                );
                view.note.update(cx, |f, cx| {
                    f.set_value("  from work ", window, cx)
                });
                view.accept(window, cx);
                view.enter_code(
                    Some(Zeroizing::new("tnom:abc".into())),
                    window,
                    cx,
                );
                assert_eq!(view.note.read(cx).value().as_ref(), "");
                view.accept(window, cx);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed.len(), 3);
        assert_eq!(performed[0], "Join tnom:abcdef");
        assert!(
            performed[1].ends_with(" note from work"),
            "{}",
            performed[1]
        );
        assert_eq!(performed[2], "Join tnom:abc");
    }

    #[gpui::test]
    fn new_chat_asks_for_a_name_first(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.snapshot.has_access = true;
        bridge.session.state.snapshot.gateways =
            vec![crate::model::fixtures::gateway(1, "Server")];
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.invite(window, cx);
                assert!(view.chatting && view.is_open());
                // an empty name keeps the sheet and sends nothing.
                assert!(view.new_chat_input(cx).is_none());
                view.create_chat(window, cx);
                assert!(view.chatting);
                view.chat_name.update(cx, |f, cx| {
                    f.set_value("  Ann  ", window, cx)
                });
                view.chat_note.update(cx, |f, cx| {
                    f.set_value(" from work ", window, cx)
                });
                view.create_chat(window, cx);
                assert!(!view.chatting);
                // both fields are empty each time the sheet opens.
                view.invite_access(window, cx);
                assert_eq!(view.chat_name.read(cx).value().as_ref(), "");
                assert_eq!(view.chat_note.read(cx).value().as_ref(), "");
                view.chat_name
                    .update(cx, |f, cx| f.set_value("Bob", window, cx));
                view.create_chat(window, cx);
                view.invite(window, cx);
                view.cancel_chat(window, cx);
                assert!(!view.chatting);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(
            performed,
            ["ContactOn 1 Ann note from work", "ContactAccessOn 1 Bob"]
        );
    }

    #[gpui::test]
    fn new_group_makes_a_group_with_its_title(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        bridge.session.state.snapshot.has_access = true;
        bridge.session.state.snapshot.gateways =
            vec![crate::model::fixtures::gateway(1, "Server")];
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.new_group(window, cx);
                assert!(view.naming && view.is_open());
                // a blank title keeps the sheet and sends nothing.
                view.create_group(window, cx);
                assert!(view.naming);
                view.title.update(cx, |f, cx| {
                    f.set_value("  Team  ", window, cx)
                });
                view.create_group(window, cx);
                assert!(view.naming && view.group_pending);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed, ["CreateGroupOn 1 Team"]);
    }

    #[gpui::test]
    fn cancel_in_the_join_sheet_performs_nothing(cx: &mut TestAppContext) {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (view, cx) = cx.add_window_view(|window, cx| {
            NewChat::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let code = Zeroizing::new("tnom:abc".to_owned());
                view.enter_code(Some(code), window, cx);
                view.cancel(window, cx);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert!(performed.is_empty());
    }
}
