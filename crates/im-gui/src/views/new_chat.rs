//! The "+ New" menu: "Contact code (the chat only)" shows a one-time
//! code with a QR code and Copy; "Enter a code" takes a code and accepts
//! it; "New group" asks for a title. Codes stay in zeroized memory here.
use super::onboarding::Fields;
use super::{
    buttons, layer, nothing, perform_in, popup, sheet, MenuEntry,
};
use crate::bridge::Bridge;
use crate::model::members::{
    access_invitation, contact_label, on_server, AccessInvitation,
};
use crate::model::qr::QrModules;
use gpui::{
    anchored, canvas, deferred, div, fill, point, px, size, Anchor,
    AnyElement, App, AppContext, Bounds, ClipboardItem, Context,
    DismissEvent, Entity, Focusable, InteractiveElement, IntoElement,
    ParentElement, Pixels, Point, Render, StatefulInteractiveElement,
    Styled, Subscription, Window,
};
use gpui_component::button::{Button, ButtonVariants};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::PopupMenu;
use gpui_component::{ActiveTheme, Disableable};
use im_app::action::Action;
use im_app::commands::invitation_code;
use im_app::state::Panel;
use im_app::text::preview_line;
use im_app::view::ViewId;
use im_core::client::{AccessProblem, NewDirect};
use im_core::group::extension::valid_own_name;
use im_core::group::valid_title;
use std::rc::Rc;
use zeroize::Zeroizing;

const MODULE: f32 = 4.;
// `p_5` of `sheet` in views/mod.rs.
const SHEET_PADDING: f32 = 20.;
const BAD_TITLE: &str = "Use a title of 1 to 64 bytes without line breaks";

pub struct NewChat {
    bridge: Entity<Bridge>,
    view: ViewId,
    /// The place of the open New menu, under the plus of the list.
    pub(crate) menu_at: Option<Point<Pixels>>,
    popup: Option<Entity<PopupMenu>>,
    /// True while the "Enter a code" sheet is open.
    pub(crate) joining: bool,
    pub(crate) field: Entity<InputState>,
    /// The note for the approver of a group; empty each time.
    pub(crate) note: Entity<InputState>,
    /// True while the "New group" sheet is open.
    pub(crate) naming: bool,
    pub(crate) title: Entity<InputState>,
    title_error: Option<&'static str>,
    /// True while the "New chat" sheet is open.
    pub(crate) chatting: bool,
    /// The local name of the new chat; empty each time.
    pub(crate) chat_name: Entity<InputState>,
    /// The note for the receiver of the code; empty each time.
    pub(crate) chat_note: Entity<InputState>,
    /// The shown invitation and its QR code.
    qr: Option<(Zeroizing<String>, Rc<QrModules>)>,
    copied: bool,
    /// The open invitation holds a right to register.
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
            InputState::new(window, cx)
                .masked(true)
                .placeholder(format!("{}...", im_wire::envelope::PREFIX))
        });
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Group title")
        });
        let note = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Note for the approver (optional)")
        });
        let chat_name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Chat name, only on this device")
        });
        let chat_note = cx.new(|cx| {
            InputState::new(window, cx)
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
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &title,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.create_group(window, cx)
                    }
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
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.accept(window, cx)
                    }
                },
            ),
        ];
        Self {
            bridge,
            view,
            menu_at: None,
            popup: None,
            joining: false,
            field,
            note,
            naming: false,
            chatting: false,
            chat_name,
            chat_note,
            title,
            title_error: None,
            qr: None,
            copied: false,
            with_access: false,
            _subscriptions: subscriptions,
        }
    }

    /// True while the menu or a sheet of this view is open.
    pub(crate) fn is_open(&self) -> bool {
        self.menu_at.is_some()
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

    /// Opens the New menu with its top right corner at `at`.
    pub(crate) fn open_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let (invite, enter, group) = (this.clone(), this.clone(), this);
        let access = invite.clone();
        // No access: a new contact and a new group make a log, so they
        // are off and the no-access text shows in their place.
        let snapshot = &self.bridge.read(cx).session.state.snapshot;
        let has_access = snapshot.has_access;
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
                NewItem::Invite => MenuEntry::Named(
                    contact_label(&snapshot.gateways),
                    Rc::new({
                        let invite = invite.clone();
                        move |window, cx| {
                            let _ = invite
                                .update(cx, |n, cx| n.invite(window, cx));
                        }
                    }),
                ),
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
        self.menu_at = None;
        self.popup = None;
        self.with_access = with_access;
        self.chatting = true;
        self.chat_note
            .update(cx, |note, cx| note.set_value("", window, cx));
        self.chat_name.update(cx, |name, cx| {
            name.set_value("", window, cx);
            name.focus(window, cx);
        });
        cx.notify();
    }

    /// The name and the note of the sheet, or None while Create is off.
    fn new_chat_input(&self, cx: &App) -> Option<NewDirect> {
        let name = self.chat_name.read(cx).value().trim().to_owned();
        let note = self.chat_note.read(cx).value().trim().to_owned();
        let ok = valid_title(&name)
            && (note.is_empty() || valid_own_name(&note));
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
        self.clear_chat_fields(window, cx);
        self.chatting = false;
        self.copied = false;
        let action = if self.with_access {
            Action::ContactAccess(new)
        } else {
            Action::Contact(new)
        };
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

    /// Opens the "Enter a code" sheet, with a pasted code in the field.
    pub(crate) fn enter_code(
        &mut self,
        code: Option<Zeroizing<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_at = None;
        self.popup = None;
        self.joining = true;
        let code = code.unwrap_or_default();
        self.field.update(cx, |field, cx| {
            field.set_value(code.as_str(), window, cx);
            field.focus(window, cx);
        });
        self.note.update(cx, |note, cx| note.set_value("", window, cx));
        cx.notify();
    }

    pub(crate) fn accept(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.joining {
            return;
        }
        let text = Fields::take(&self.field, window, cx);
        let code = invitation_code(&text);
        let note = Fields::take(&self.note, window, cx);
        let note = note.trim();
        // the note field shows only for a link code: a note typed there
        // does not go with a code that the field no longer shows it for.
        let shown = note_shown(code.as_str());
        let note = (shown && !note.is_empty()).then(|| note.to_owned());
        self.joining = false;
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
        self.menu_at = None;
        self.popup = None;
        self.naming = true;
        self.title_error = None;
        self.title.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    /// Makes the group; a bad title keeps the sheet with a reason.
    pub(crate) fn create_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.naming {
            return;
        }
        let text = self.title.read(cx).value().trim().to_owned();
        if !valid_title(&text) {
            self.title_error = Some(BAD_TITLE);
            cx.notify();
            return;
        }
        self.title.update(cx, |field, cx| field.set_value("", window, cx));
        self.naming = false;
        self.title_error = None;
        perform_in(&self.bridge, self.view, Action::CreateGroup(text), cx);
        cx.notify();
    }

    pub(crate) fn cancel_group(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.title.update(cx, |field, cx| field.set_value("", window, cx));
        self.naming = false;
        self.title_error = None;
        cx.notify();
    }

    pub(crate) fn cancel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Fields::take(&self.field, window, cx);
        self.note.update(cx, |note, cx| note.set_value("", window, cx));
        self.joining = false;
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        // the toolkit keeps the clipboard text as a plain string.
        if let Some((code, _)) = &self.qr {
            cx.write_to_clipboard(ClipboardItem::new_string(
                code.as_str().to_owned(),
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
            self.qr = None;
            return;
        };
        if self.qr.as_ref().is_some_and(|(old, _)| old == code) {
            return;
        }
        self.qr = QrModules::new(code)
            .map(|modules| (code.clone(), Rc::new(modules)));
        self.copied = false;
    }

    fn invitation(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((code, qr)) = &self.qr else {
            return nothing().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let view = self.view;
        let bridge = self.bridge.clone();
        let copied = if self.copied { "Copied" } else { "Copy" };
        let server = on_server(
            &self.bridge.read(cx).session.state.snapshot.gateways,
        );
        let text = if self.with_access {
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
        let card = sheet("Invite a person", cx)
            .child(div().text_sm().text_color(muted).child(text))
            .child(
                buttons()
                    .child(Button::new("close").label("Close").on_click(
                        move |_, _, cx| {
                            perform_in(
                                &bridge,
                                view,
                                Action::ClosePanel,
                                cx,
                            )
                        },
                    ))
                    .child(
                        Button::new("copy")
                            .primary()
                            .label(copied)
                            .debug_selector(|| "invite-copy".into())
                            .on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.copy(cx)
                                }),
                            ),
                    ),
            )
            // the buttons stay above the code, so that a narrow or low
            // window cannot push them out of sight.
            .child(div().flex().justify_center().child(qr_code(qr, free)))
            .child(
                div()
                    .text_xs()
                    .font_family("Menlo")
                    .text_color(muted)
                    .max_h(px(48.))
                    .overflow_hidden()
                    .child(code.as_str().to_owned()),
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
        let text = Fields::peek(&self.field, cx);
        let code = invitation_code(&text);
        let line = preview_line(code.as_str());
        let group = note_shown(code.as_str());
        let card = sheet("Enter a code", cx)
            .child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child("Paste the invitation code that you got."),
            )
            .child(Input::new(&self.field))
            .children(
                line.map(|line| {
                    div().text_sm().text_color(muted).child(line)
                }),
            )
            .children(group.then(|| {
                div()
                    .debug_selector(|| "join-note".into())
                    .child(Input::new(&self.note))
            }))
            .child(
                buttons()
                    .child(Button::new("cancel").label("Cancel").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.cancel(window, cx)
                        }),
                    ))
                    .child(
                        Button::new("accept")
                            .primary()
                            .label("Accept")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.accept(window, cx)
                                },
                            )),
                    ),
            );
        layer(card, cx).into_any_element()
    }
}

impl NewChat {
    fn chat_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let server = on_server(
            &self.bridge.read(cx).session.state.snapshot.gateways,
        );
        let ready = self.new_chat_input(cx).is_some();
        let card = sheet("New chat", cx)
            .child(div().text_sm().text_color(muted).child(format!(
                "The name stays on this device. The receiver sees the \
                 note before the chat starts. The code is made{server}."
            )))
            .child(Input::new(&self.chat_name))
            .child(Input::new(&self.chat_note))
            .child(
                buttons()
                    .child(
                        Button::new("chat-cancel")
                            .label("Cancel")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.cancel_chat(window, cx)
                                },
                            )),
                    )
                    .child(
                        Button::new("chat-create")
                            .primary()
                            .label("Create")
                            .disabled(!ready)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.create_chat(window, cx)
                                },
                            )),
                    ),
            );
        layer(card, cx).into_any_element()
    }

    fn group_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let server = on_server(
            &self.bridge.read(cx).session.state.snapshot.gateways,
        );
        let mut card = sheet("New group", cx)
            .child(div().text_sm().text_color(muted).child(format!(
                "The title is for all members. You can invite people \
                 after the group is made. The group is made{server}."
            )))
            .child(Input::new(&self.title));
        if let Some(error) = self.title_error {
            card = card.child(
                div()
                    .debug_selector(|| "group-title-error".into())
                    .text_sm()
                    .text_color(danger)
                    .child(error),
            );
        }
        let card = card.child(
            buttons()
                .child(
                    Button::new("group-cancel").label("Cancel").on_click(
                        cx.listener(|this, _, window, cx| {
                            this.cancel_group(window, cx)
                        }),
                    ),
                )
                .child(
                    Button::new("group-create")
                        .primary()
                        .label("Create")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.create_group(window, cx)
                        })),
                ),
        );
        layer(card, cx).into_any_element()
    }
}

// The modules are drawn as rectangles, black on white, so that a camera
// reads them in a dark theme too.
/// The items of the New menu. With no self group a new contact and a
/// new group make a log, so they are off and the no-access text takes
/// the place of the first. A code is only joined, so it stays.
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
        im_core::client::preview_code(code),
        Ok(im_core::client::CodePreview::Group { at_once: false, .. })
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
        if self.qr.is_some() {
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
            layers = layers.child(self.group_sheet(cx));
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
    use gpui::{AppContext, TestAppContext};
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
            has_self: true,
            has_access: true,
            chats: Vec::new(),
            own_label: String::new(),
            server: String::new(),
            gateways: vec![GatewayView {
                id: 1,
                name: "174.138.2.230".into(),
                endpoint: String::new(),
                registered: true,
                chat_tokens: 0,
                problem: None,
                halted: None,
                halted_chat: None,
                invite_balance: Some((0, 1_800_000_000)),
                invite_delayed: false,
                home: true,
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
        let bridge = Bridge::new(dir.path().join("p"), false).unwrap();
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
            ["Contact Ann note from work", "ContactAccess Bob"]
        );
    }

    #[gpui::test]
    fn new_group_makes_a_group_with_its_title(cx: &mut TestAppContext) {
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
                view.new_group(window, cx);
                assert!(view.naming && view.is_open());
                // a blank title keeps the sheet and sends nothing.
                view.create_group(window, cx);
                assert!(view.naming);
                view.title.update(cx, |f, cx| {
                    f.set_value("  Team  ", window, cx)
                });
                view.create_group(window, cx);
                assert!(!view.naming);
            });
        });
        let performed =
            bridge.read_with(cx, |bridge, _| bridge.performed.clone());
        assert_eq!(performed, ["CreateGroup Team"]);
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
