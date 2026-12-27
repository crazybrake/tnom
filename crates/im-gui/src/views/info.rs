//! The Info panel of the open chat: the local chat name and the
//! verification state. Also the Status sheet of the profile.
use super::group_info::GroupUi;
use super::{
    buttons, field_row, form_button, layer, perform_in, sheet,
    window_layer,
};
use super::{limited::limited, name_input};
use crate::bridge::Bridge;
use crate::model::chat_menu::group_title_block;
use crate::model::members::sections;
use crate::model::members::{
    chat_balance, chat_registered, direct_access, MemberAction,
};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, AppContext, Context,
    Div, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{ActiveTheme, Disableable};
use im_app::action::Action;
use im_app::state::{AppState, Panel};
use im_app::text::{
    balance_text, chat_gateway, chat_gateway_line, clean_text,
    gateway_lines,
};
use im_app::view::ViewId;
use im_core::client::{ChatId, Setup, Verification};
use im_core::group::extension::{MAX_OWN_NAME, MAX_TITLE};
use im_core::group::GroupKind;

pub struct InfoPanel {
    bridge: Entity<Bridge>,
    view: ViewId,
    pub(crate) open: bool,
    pub(crate) name: Entity<InputState>,
    /// The own name in a group, which the other members see.
    pub(crate) own: Entity<InputState>,
    /// The alias field of the alias sheet of a member.
    pub(crate) alias: Entity<InputState>,
    pub(crate) group: GroupUi,
    /// The link form: uses, days, approval, and its state.
    pub(crate) link_uses: Entity<InputState>,
    pub(crate) link_days: Entity<InputState>,
    pub(crate) link_open: bool,
    pub(crate) link_error: Option<&'static str>,
    pub(crate) invite_open: bool,
    /// The group title field, for a member with the edit right.
    pub(crate) title: Entity<InputState>,
    pub(crate) title_open: bool,
    pub(crate) leave_open: bool,
    /// The field of the rename sheet; the sheet shows while it is
    /// open.
    pub(crate) rename_field: Entity<InputState>,
    pub(crate) rename_open: bool,
    /// A failed action of this panel, such as a new code over the
    /// quota; the composer line is out of view of the panel.
    pub(crate) notice: Option<String>,
    seen_notice: Option<String>,
    /// The focus of the whole panel; the shell sees its zone by it.
    pub(crate) focus: gpui::FocusHandle,
    /// The member list takes the focus at the next frame, after a menu
    /// or a sheet closes.
    pub(crate) refocus: bool,
    /// The generation of the snapshot at the last admin rights change;
    /// a second change waits for a newer snapshot.
    pub(crate) rights_at: Option<u64>,
    /// The chat whose label is in the name field.
    chat: Option<ChatId>,
    _subscriptions: Vec<Subscription>,
}

pub(super) struct OpenChatAppearance;

impl gpui::EventEmitter<OpenChatAppearance> for InfoPanel {}

impl InfoPanel {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            limited(MAX_TITLE, window, cx).placeholder("Chat name")
        });
        let own = cx.new(|cx| {
            limited(MAX_OWN_NAME, window, cx).placeholder("No name")
        });
        let alias = cx.new(|cx| {
            limited(MAX_OWN_NAME, window, cx).placeholder("Alias")
        });
        let link_uses = cx.new(|cx| limited(8, window, cx));
        let link_days = cx.new(|cx| limited(8, window, cx));
        let title = cx.new(|cx| {
            limited(MAX_TITLE, window, cx).placeholder("No title")
        });
        let rename_field = cx.new(|cx| {
            limited(MAX_TITLE, window, cx).placeholder("Chat name")
        });
        let subscriptions = vec![
            cx.subscribe(
                &rename_field,
                |this, _, event: &InputEvent, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit_rename(cx)
                    }
                },
            ),
            cx.subscribe(&alias, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.submit_alias(cx)
                }
            }),
            cx.subscribe(&own, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.set_own_name(cx)
                }
            }),
            cx.subscribe_in(
                &title,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.submit_title(window, cx)
                    }
                },
            ),
            cx.observe_in(&bridge, window, |this, _, window, cx| {
                this.sync(window, cx)
            }),
            cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.rename(cx)
                }
            }),
        ];
        Self {
            bridge,
            view,
            open: false,
            name,
            own,
            alias,
            group: GroupUi::new(cx.focus_handle()),
            link_uses,
            link_days,
            link_open: false,
            link_error: None,
            invite_open: false,
            title,
            title_open: false,
            leave_open: false,
            rename_field,
            rename_open: false,
            notice: None,
            seen_notice: None,
            focus: cx.focus_handle(),
            refocus: false,
            rights_at: None,
            chat: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn bridge(&self) -> &Entity<Bridge> {
        &self.bridge
    }

    pub(crate) fn view(&self) -> ViewId {
        self.view
    }

    pub(crate) fn keep(&mut self, subscription: Subscription) {
        self._subscriptions.push(subscription);
    }

    pub(crate) fn toggle(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = !self.open;
        self.chat = None;
        self.sync(window, cx);
    }

    // Another chat puts its label into the field.
    pub(crate) fn sync(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.bridge.read(cx).session.state;
        let failed = super::composer::error_notice(state, self.view);
        if failed != self.seen_notice {
            self.seen_notice = failed.clone();
            if self.open {
                self.notice = failed;
            }
        }
        let active = state.active_chat_of(self.view);
        let id = active.map(|chat| chat.id.clone());
        if id != self.chat {
            self.group.native_member = None;
            self.group.painted_members.borrow_mut().clear();
            self.notice = None;
            if crate::mobile::is_phone(cx) {
                self.invite_open = false;
                self.title_open = false;
                self.link_open = false;
                self.leave_open = false;
            }
            let label = active.map(|c| clean_text(&c.label));
            let label = label.unwrap_or_default();
            let own = active
                .and_then(|c| c.own_name.as_deref())
                .map(clean_text)
                .unwrap_or_default();
            let title =
                active.map(|c| clean_text(&c.title)).unwrap_or_default();
            self.chat = id;
            self.title.update(cx, |field, cx| {
                field.set_value(title, window, cx)
            });
            self.name
                .update(cx, |name, cx| name.set_value(label, window, cx));
            self.own
                .update(cx, |field, cx| field.set_value(own, window, cx));
        }
        cx.notify();
    }

    /// Sets the own name in the group; an empty field removes it.
    pub(crate) fn set_own_name(&mut self, cx: &mut Context<Self>) {
        let text = self.own.read(cx).value().trim().to_owned();
        let name = (!text.is_empty()).then_some(text);
        perform_in(&self.bridge, self.view, Action::SetName(name), cx);
        cx.notify();
    }

    /// Opens the rename sheet with the shown name of the open chat.
    pub(crate) fn ask_rename(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.bridge.read(cx).session.state;
        let Some(chat) = state.active_chat_of(self.view) else {
            return;
        };
        if crate::mobile::is_phone(cx)
            && chat.kind == GroupKind::Group
            && chat.role == Some(im_core::group::Role::Owner)
        {
            self.open_group_title(window, cx);
            return;
        }
        let label = clean_text(&chat.label);
        self.rename_field.update(cx, |field, cx| {
            field.set_value(label, window, cx);
            field.focus(window, cx);
        });
        self.rename_open = true;
        if crate::mobile::is_phone(cx) {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    /// Sends the name of the rename sheet; an empty name resets it.
    pub(crate) fn submit_rename(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.rename_open) {
            return;
        }
        if crate::mobile::is_phone(cx)
            && self
                .bridge
                .read(cx)
                .session
                .state
                .active_chat_of(self.view)
                .is_some_and(|c| {
                    c.kind == GroupKind::Group
                        && c.role == Some(im_core::group::Role::Owner)
                })
        {
            self.refocus = true;
            cx.notify();
            return;
        }
        let name = self.rename_field.read(cx).value().trim().to_owned();
        perform_in(&self.bridge, self.view, Action::Rename(name), cx);
        self.refocus = true;
        cx.notify();
    }

    pub(crate) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename_open = false;
        self.refocus = true;
        cx.notify();
    }

    fn floating_forms(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut forms = self.group_sheets(window, cx);
        if self.rename_open {
            forms.push(self.rename_sheet(window, cx));
        }
        forms
    }

    fn rename_sheet(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = sheet("Rename the chat", cx)
            .debug_selector(|| "rename-sheet".into())
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Only on this device; empty resets"),
            )
            .child(field_row(
                name_input(&self.rename_field, MAX_TITLE, cx),
                form_button("rename-yes", cx)
                    .primary()
                    .label("Rename")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.submit_rename(cx)
                    })),
            ))
            .child(buttons(cx).child(
                form_button("rename-cancel", cx).label("Cancel").on_click(
                    cx.listener(|this, _, _, cx| this.cancel_rename(cx)),
                ),
            ));
        window_layer(card, window, cx)
    }

    pub(crate) fn rename(&mut self, cx: &mut Context<Self>) {
        // an empty field resets the local name to the group title.
        let name = self.name.read(cx).value().trim().to_owned();
        perform_in(&self.bridge, self.view, Action::Rename(name), cx);
        cx.notify();
    }

    fn chat_name_controls(&self, panel: Div, cx: &Context<Self>) -> Div {
        panel
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("Chat name, only on this device; empty resets"),
            )
            .child(field_row(
                div()
                    .debug_selector(|| "name-field".into())
                    .child(name_input(&self.name, MAX_TITLE, cx)),
                form_button("rename", cx)
                    .debug_selector(|| "rename".into())
                    .label("Rename")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.rename(cx);
                        if crate::mobile::is_phone(cx) {
                            window.dismiss_virtual_keyboard();
                        }
                    })),
            ))
    }

    pub(super) fn chat_settings_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.bridge.read(cx).session.state;
        let owner = crate::mobile::is_phone(cx)
            && state.active_chat_of(self.view).is_some_and(|c| {
                c.kind == GroupKind::Group
                    && c.role == Some(im_core::group::Role::Owner)
            });
        let mut controls = div().flex().flex_col().gap_2();
        if !owner {
            controls = self.chat_name_controls(controls, cx);
        }
        if let Some(chat) = state.active_chat_of(self.view) {
            if chat.kind == GroupKind::Group {
                let editable = group_title_block(chat).is_none()
                    && (!crate::mobile::is_phone(cx) || owner);
                let mut row = div().child(clean_text(&chat.title));
                if editable {
                    row = row.child(
                        form_button("settings-rename-group", cx)
                            .debug_selector(|| {
                                "settings-rename-group".into()
                            })
                            .label("Rename")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.open_group_title(window, cx)
                                },
                            )),
                    );
                }
                controls = controls
                    .child(div().text_sm().child("Group name"))
                    .child(row);
            }
        }
        if self.is_group(cx) {
            controls = self.admin_part(controls, cx);
        }
        controls
    }
}

pub(super) fn phone_server_details(
    gateway: &im_core::client::GatewayView,
) -> (String, String) {
    let address = if gateway.endpoint.trim().is_empty() {
        &gateway.name
    } else {
        &gateway.endpoint
    };
    let mut invitations = if !gateway.registered {
        "No invitation access".to_owned()
    } else {
        balance_text(gateway.invite_balance, gateway.invite_delayed)
            .map(|balance| format!("Invitations: {balance}"))
            .unwrap_or_else(|| "Invitation limit not received".into())
    };
    if gateway.problem.is_some() {
        invitations.push_str(" · offline");
    }
    (clean_text(address), invitations)
}

fn verification(state: Verification) -> &'static str {
    match state {
        Verification::Verified => "Verified",
        Verification::Unverified => "Not verified",
        Verification::KeyChanged => "Identity changed",
    }
}

impl Render for InfoPanel {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let view = self.view;
        let state = &self.bridge.read(cx).session.state;
        let chat = state.active_chat_of(self.view);
        let (Some(chat), true) = (chat, self.open) else {
            if crate::mobile::is_phone(cx) && self.has_dialog() {
                return div()
                    .absolute()
                    .size_0()
                    .children(self.floating_forms(window, cx))
                    .into_any_element();
            }
            return div().absolute().size_0().into_any_element();
        };
        let direct = chat.kind == GroupKind::Direct;
        let phone = crate::mobile::is_phone(cx);
        let direct_item = direct
            .then(|| {
                let balance = chat_balance(&state.snapshot.gateways, chat);
                let registered =
                    chat_registered(&state.snapshot.gateways, chat);
                let (action, block) =
                    direct_access(chat, balance, registered)?;
                let peer = chat.peer_access.as_ref()?.id.clone();
                Some((action, block, Some(peer)))
            })
            .flatten();
        let ready = chat.setup == Setup::Ready;
        let waiting = phone && chat.setup == Setup::Pending;
        let shown = if waiting {
            "Waiting for connection"
        } else {
            verification(chat.verification)
        };
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let label = |text: &'static str| {
            div().text_sm().text_color(muted).child(text)
        };
        // the panel takes the height of its content; the scroll area
        // around it has the height of the window.
        let mut panel = div()
            .relative()
            .w_full()
            .min_h_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .border_l_1()
            .border_color(border)
            .children(self.notice.clone().map(|text| {
                div()
                    .debug_selector(|| "info-notice".into())
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(text)
            }));
        if !phone {
            panel = self.chat_name_controls(panel, cx);
        }
        if !direct {
            // the local name hides the group title; both show here, so
            // that a person sees what the rename changed.
            let title = clean_text(&chat.title);
            let title = if title.trim().is_empty() {
                "no title".to_owned()
            } else {
                title
            };
            panel = panel.child(label("Group title, for all members"));
            panel = if !phone && sections(chat).title {
                panel.child(field_row(
                    div()
                        .debug_selector(|| "title-field".into())
                        .child(name_input(&self.title, MAX_TITLE, cx)),
                    form_button("set-title", cx)
                        .debug_selector(|| "set-title".into())
                        .label("Set title")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_title(window, cx)
                        })),
                ))
            } else {
                panel.child(div().child(title))
            };
            panel = panel
                .child(label("My name in this group, seen by all members"))
                .child(field_row(
                    div()
                        .debug_selector(|| "own-field".into())
                        .child(name_input(&self.own, MAX_OWN_NAME, cx)),
                    form_button("own-name", cx)
                        .debug_selector(|| "own-name".into())
                        .label("Set name")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_own_name(cx)
                        })),
                ));
            panel = self.group_part(panel, window, cx);
        }
        if direct {
            let bridge = self.bridge.clone();
            panel = panel.child(label("Identity")).child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(shown))
                    .when(ready || waiting, |row| {
                        row.child(
                            form_button("verify", cx)
                                .debug_selector(|| "verify".into())
                                .label("Verify")
                                .disabled(!ready)
                                .on_click(move |_, _, cx| {
                                    perform_in(
                                        &bridge,
                                        view,
                                        Action::ShowVerify(None),
                                        cx,
                                    )
                                }),
                        )
                    }),
            );
            if waiting {
                panel = panel.child(
                    div()
                        .debug_selector(|| "verify-waiting".into())
                        .text_sm()
                        .text_color(muted)
                        .child(crate::model::banners::WAITING_FOR_PEER),
                );
            }
            if let Some((action, block, peer)) = direct_item {
                let bridge = self.bridge.clone();
                panel = panel.child(label("Access to the server"));
                panel = match (block, peer) {
                    (Some(reason), _) => panel
                        .child(
                            form_button("direct-access", cx)
                                .debug_selector(|| "direct-access".into())
                                .label(action.label())
                                .disabled(true),
                        )
                        .child(
                            div()
                                .debug_selector(|| {
                                    "direct-access-reason".into()
                                })
                                .text_xs()
                                .text_color(muted)
                                .child(reason),
                        ),
                    (None, Some(peer)) => panel.child(
                        form_button("direct-access", cx)
                            .debug_selector(|| "direct-access".into())
                            .label(action.label())
                            .on_click(move |_, _, cx| {
                                let act = if action
                                    == MemberAction::OfferAccess
                                {
                                    Action::OfferAccessOf(peer.clone())
                                } else {
                                    Action::AskAccessOf(peer.clone())
                                };
                                perform_in(&bridge, view, act, cx)
                            }),
                    ),
                    (None, None) => panel,
                };
            }
            if !phone {
                panel = panel.child(self.leave_button(cx));
            }
        }
        if phone {
            panel = panel.child(
                form_button("chat-settings", cx)
                    .debug_selector(|| "chat-settings".into())
                    .label("Settings")
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(OpenChatAppearance);
                    })),
            );
        }
        // The server of this chat and its invitations left; the Status
        // sheet lists each server of the profile.
        let server = {
            let state = &self.bridge.read(cx).session.state;
            state.active_chat_of(self.view).and_then(|chat| {
                if phone {
                    chat_gateway(&state.snapshot, chat)
                        .map(phone_server_details)
                } else {
                    chat_gateway_line(&state.snapshot, chat)
                }
            })
        };
        if let Some((name, balance)) = server {
            let selector = format!("info-server-{name}");
            let details = if phone {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .debug_selector(|| {
                                "info-server-address".into()
                            })
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .child(name),
                    )
                    .child(
                        div()
                            .debug_selector(|| {
                                "info-server-invitations".into()
                            })
                            .w_full()
                            .whitespace_normal()
                            .text_sm()
                            .text_color(muted)
                            .child(balance),
                    )
            } else {
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().truncate().child(name))
                    .child(div().child(balance))
            };
            panel = panel
                .child(label("Server of this chat"))
                .child(details.debug_selector(move || selector));
        }
        if phone {
            panel = panel.child(self.leave_button(cx));
        }
        if std::mem::take(&mut self.refocus) {
            let focus = self.group.focus.clone();
            cx.defer_in(window, move |_, window, cx| {
                focus.focus(window, cx)
            });
        }
        let sheets = self.floating_forms(window, cx);
        div()
            .id("info")
            .size_full()
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .child(panel)
            .children(sheets)
            .into_any_element()
    }
}

/// The lines of the Status sheet, as the terminal client shows them.
pub fn status_lines(state: &AppState) -> Vec<(String, String)> {
    let mut lines = vec![
        ("Profile".to_owned(), state.path.display().to_string()),
        ("Identity".to_owned(), clean_text(&state.snapshot.own_label)),
        ("Servers".to_owned(), state.snapshot.gateways.len().to_string()),
        ("State".to_owned(), im_app::sync_status::summary(state)),
        ("Version".to_owned(), env!("CARGO_PKG_VERSION").to_owned()),
    ];
    lines.extend(im_app::sync_status::server_lines(state));
    if let Some(history) = im_app::sync_status::history_line(state) {
        lines.push(("History".into(), history));
    }
    for detail in im_app::sync_status::history_details(state) {
        lines.push(("Waiting".into(), detail));
    }
    lines.extend(gateway_lines(&state.snapshot));
    lines
}

/// Extra phone detail formerly shown in the compact header.
fn phone_tor_status(state: &AppState) -> Option<(String, String)> {
    let value = match &state.tor {
        im_app::state::TorStatus::Off => return None,
        im_app::state::TorStatus::Connecting(progress) => {
            format!("Connecting… {}%", (*progress).min(100))
        }
        im_app::state::TorStatus::Ready => "Connected".into(),
        im_app::state::TorStatus::Failed(_) => "Connection failed".into(),
    };
    Some(("Tor".into(), value))
}

/// The question after a leave that could not reach the server of the
/// chat: delete the chat on this device only, or keep it.
pub fn delete_here_sheet(
    bridge: &Entity<Bridge>,
    view: ViewId,
    cx: &App,
) -> Option<AnyElement> {
    let state = &bridge.read(cx).session.state;
    let chat = state.delete_here.clone()?;
    let text = state.delete_here_text()?;
    let muted = cx.theme().muted_foreground;
    let (keep, delete) = (bridge.clone(), bridge.clone());
    let card = sheet("Delete on this device?", cx)
        .debug_selector(|| "delete-here-sheet".into())
        .child(div().text_sm().text_color(muted).child(text))
        .child(
            buttons(cx)
                .child(
                    form_button("delete-here-no", cx)
                        .label("Cancel")
                        .on_click(move |_, _, cx| {
                            perform_in(
                                &keep,
                                view,
                                Action::CancelDeleteHere,
                                cx,
                            )
                        }),
                )
                .child(
                    form_button("delete-here-yes", cx)
                        .danger()
                        .label("Delete")
                        .debug_selector(|| "delete-here-yes".into())
                        .on_click(move |_, _, cx| {
                            let act = Action::DeleteHereOf(chat.clone());
                            perform_in(&delete, view, act, cx)
                        }),
                ),
        );
    Some(layer(card, cx).into_any_element())
}

/// The Status sheet while `Panel::Status` is open.
pub fn status_sheet(
    bridge: &Entity<Bridge>,
    view: ViewId,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let state = &bridge.read(cx).session.state;
    if cx.has_global::<crate::mobile::NativeSettings>()
        || !matches!(state.view_in(view).panel, Panel::Status)
    {
        return None;
    }
    let muted = cx.theme().muted_foreground;
    let close_bridge = bridge.clone();
    let close = super::sheet_close("close-status", cx).on_click(
        move |_, _, cx| {
            perform_in(&close_bridge, view, Action::ClosePanel, cx)
        },
    );
    let (mut card, close) = super::sheet_with_close("Status", close, cx);
    card = card.debug_selector(|| "sync-status-sheet".into());
    let mut lines = status_lines(state);
    if crate::mobile::is_phone(cx) {
        lines.extend(phone_tor_status(state));
    }
    for (name, value) in lines {
        if crate::mobile::is_phone(cx)
            && matches!(name.as_str(), "Profile" | "Identity" | "Version")
        {
            continue;
        }
        card = card.child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap_1()
                .child(div().text_color(muted).child(name))
                .child(div().min_w_0().whitespace_normal().child(value)),
        );
    }
    if state.snapshot.history.as_ref().is_some_and(|h| h.failed) {
        let retry = bridge.clone();
        card = card.child(
            form_button("retry-history", cx)
                .label("Get older messages")
                .on_click(move |_, _, cx| {
                    perform_in(&retry, view, Action::AskHistory, cx)
                }),
        );
    }
    if let Some(close) = close {
        card = card.child(buttons(cx).child(close.primary()));
    }
    let height = (window.viewport_size().height - px(48.)).max(px(40.));
    let scroll = div()
        .id("sync-status-scroll")
        .debug_selector(|| "sync-status-scroll".into())
        .max_h(height)
        .min_h_0()
        .overflow_y_scroll()
        .child(card);
    Some(
        layer(div().w_full().max_w(px(440.)).min_w_0().child(scroll), cx)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{phone_tor_status, status_lines};
    use crate::model::fixtures::state;

    #[test]
    fn status_includes_tor_bootstrap_progress() {
        let mut state = state(Vec::new());
        state.tor = im_app::state::TorStatus::Connecting(37);
        assert!(!status_lines(&state)
            .iter()
            .any(|(name, _)| name == "Tor"));
        assert_eq!(
            phone_tor_status(&state),
            Some(("Tor".into(), "Connecting… 37%".into()))
        );
        state.tor =
            im_app::state::TorStatus::Failed("private diagnostic".into());
        assert_eq!(
            phone_tor_status(&state),
            Some(("Tor".into(), "Connection failed".into()))
        );
        assert!(!status_lines(&state)
            .iter()
            .any(|(_, text)| text.contains("private diagnostic")));
    }

    #[test]
    fn status_has_the_profile_server_count_and_version() {
        let mut state = state(Vec::new());
        state.online = Some(true);
        let lines = status_lines(&state);
        let names: Vec<&str> =
            lines.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["Profile", "Identity", "Servers", "State", "Version"]
        );
        assert_eq!(lines[0].1, "/p");
        assert_eq!(lines[3].1, "No servers");
        assert_eq!(lines[4].1, env!("CARGO_PKG_VERSION"));
    }

    #[gpui::test]
    fn a_direct_chat_is_deleted_after_a_question(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::chat;
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::Snapshot;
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
            chats: vec![chat("a", "Ann")],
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
        }));
        bridge.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("delete-chat").is_some());
        let (title, text) = info.read_with(cx, |info, cx| {
            (info.leave_title(cx), info.leave_text(cx))
        });
        assert_eq!(title, "Delete the chat?");
        assert!(text.contains("left"), "{text}");
        info.update(cx, |info, cx| info.ask_leave(cx));
        info.update(cx, |info, cx| info.confirm_leave(true, cx));
        let done = bridge.read_with(cx, |b, _| b.performed.clone());
        assert_eq!(done, ["Leave"]);
    }

    #[gpui::test]
    fn the_info_shows_only_the_server_of_the_chat(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::{chat, gateway};
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::Snapshot;
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut ann = chat("a", "Ann");
        ann.gateway = "two".into();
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
            chats: vec![ann],
            own_label: String::new(),
            server: String::new(),
            gateways: vec![gateway(1, "one"), gateway(2, "two")],
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-server-two").is_some());
        assert!(cx.debug_bounds("info-server-one").is_none());
    }

    #[test]
    fn phone_server_details_distinguish_missing_limit_from_no_access() {
        let mut server = crate::model::fixtures::gateway(1, "Alias");
        server.endpoint = "example.test:443".into();
        server.invite_balance = None;
        assert_eq!(
            super::phone_server_details(&server),
            (
                "example.test:443".into(),
                "Invitation limit not received".into()
            )
        );
        server.invite_balance = Some((5, 0));
        assert_eq!(
            super::phone_server_details(&server).1,
            "Invitations: 5 left"
        );
        server.registered = false;
        assert_eq!(
            super::phone_server_details(&server).1,
            "No invitation access"
        );
    }

    #[gpui::test]
    fn phone_server_address_has_its_own_wrapping_line(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::{Action, Bridge, InfoPanel, ViewId};
        use crate::model::fixtures::{chat, gateway, state};
        use gpui::{px, AppContext};
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let mut ann = chat("a", "Ann");
        ann.gateway = "home".into();
        let mut server = gateway(1, "home");
        server.endpoint = "tcp://a-long-server-address-that-needs-more-than-one-line.example.test:443".into();
        server.invite_balance = None;
        let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
        b.session.state = state(vec![ann]);
        b.session.state.snapshot.gateways = vec![server];
        b.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| b);
        let (info, cx) = cx.add_window_view(|window, cx| {
            InfoPanel::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(gpui::size(px(390.), px(844.)));
        cx.update(|window, cx| {
            info.update(cx, |i, cx| i.toggle(window, cx))
        });
        cx.run_until_parked();
        let address = cx.debug_bounds("info-server-address").unwrap();
        let invitations =
            cx.debug_bounds("info-server-invitations").unwrap();
        assert!(address.right() <= px(390.));
        assert!(
            address.size.height > px(28.),
            "long address must wrap: {address:?}"
        );
        assert!(invitations.top() >= address.bottom());
    }

    #[gpui::test]
    fn phone_pending_verify_explains_wait_and_enables_after_connection(
        cx: &mut gpui::TestAppContext,
    ) {
        use super::{Action, Bridge, InfoPanel, Panel, ViewId};
        use crate::model::fixtures::{chat, state};
        use gpui::AppContext;
        use im_core::client::Setup;
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::mobile::Mobile::default());
        });
        let dir = tempfile::tempdir().unwrap();
        let mut ann = chat("a", "Ann");
        ann.setup = Setup::Pending;
        let mut b = Bridge::new(dir.path().join("p"), false).unwrap();
        b.session.state = state(vec![ann]);
        b.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| b);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(|window, cx| {
            InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |i, cx| i.toggle(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("verify-waiting").is_some());
        let button = cx.debug_bounds("verify").unwrap().center();
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::None
        )));
        assert!(bridge.read_with(cx, |b, _| b.performed.is_empty()));
        bridge.update(cx, |b, cx| {
            let mut snapshot = b.session.state.snapshot.clone();
            snapshot.chats[0].setup = Setup::Ready;
            b.session
                .state
                .apply(im_app::worker::Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("verify-waiting").is_none());
        let button = cx.debug_bounds("verify").unwrap().center();
        cx.simulate_click(button, Default::default());
        cx.run_until_parked();
        assert!(bridge.read_with(cx, |b, _| matches!(
            b.session.state.view().panel,
            Panel::Verify { .. }
        )));
    }

    #[gpui::test]
    fn verify_shows_only_with_the_other_person(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::chat;
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::{Setup, Snapshot};
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut waiting = chat("w", "Wes");
        waiting.setup = Setup::Pending;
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
            chats: vec![chat("a", "Ann"), waiting],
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
        }));
        bridge.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("verify").is_some());
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::SelectChat("w".into()));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("delete-chat").is_some());
        assert!(cx.debug_bounds("verify").is_none());
    }

    #[gpui::test]
    fn a_group_member_sets_the_own_name(cx: &mut gpui::TestAppContext) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::group;
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::Snapshot;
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
            chats: vec![group("g", "Team", 1)],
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
        }));
        bridge.session.perform(Action::SelectChat("g".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| {
                info.toggle(window, cx);
                info.own.update(cx, |field, cx| {
                    field.set_value("Tony", window, cx)
                });
                info.set_own_name(cx);
            })
        });
        let performed = bridge.read_with(cx, |b, _| b.performed.clone());
        assert_eq!(performed, ["SetName Tony"]);
    }

    #[gpui::test]
    fn an_access_action_that_is_off_is_a_button_with_its_reason(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::chat;
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::{GatewayView, PeerAccess, Snapshot};
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        let mut alpha = chat("a", "Alpha");
        alpha.gateway = "box".into();
        alpha.peer_access = Some(PeerAccess {
            id: im_core::group::MemberId(im_wire::Fixed([1; 32])),
            access: false,
        });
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
            chats: vec![alpha],
            own_label: String::new(),
            server: String::new(),
            gateways: vec![GatewayView {
                registered: false,
                ..crate::model::fixtures::gateway(1, "box")
            }],
            last_chat: None,
            code_warning: true,
            devices: Vec::new(),
            link: None,
            link_sas: None,
            transfers: Vec::new(),
            history: None,
        }));
        bridge.session.perform(Action::SelectChat("a".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        let button = cx.debug_bounds("direct-access").expect("no button");
        let reason =
            cx.debug_bounds("direct-access-reason").expect("no reason");
        assert!(reason.top() >= button.bottom());
        cx.simulate_click(button.center(), Default::default());
        cx.run_until_parked();
        let performed = bridge.read_with(cx, |b, _| b.performed.clone());
        assert!(performed.is_empty(), "{performed:?}");
    }

    #[gpui::test]
    fn info_buttons_share_a_row_with_their_field(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::group;
        use gpui::{px, size, AppContext};
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::Snapshot;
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
            chats: vec![group("g", "Team", 63)],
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
        }));
        bridge.session.perform(Action::SelectChat("g".into()));
        let bridge = cx.new(|_| bridge);
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(bridge, ViewId::MAIN, window, cx)
        });
        cx.simulate_resize(size(px(260.), px(900.)));
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        for (field, button) in [
            ("name-field", "rename"),
            ("title-field", "set-title"),
            ("own-field", "own-name"),
        ] {
            let f = cx.debug_bounds(field).expect(field);
            let b = cx.debug_bounds(button).expect(button);
            let middle = b.center().y;
            assert!(
                f.top() <= middle && middle <= f.bottom(),
                "{button} {b:?} is not beside {field} {f:?}"
            );
            assert!(b.right() <= px(260.), "{button} {b:?} is cut");
            assert!(f.right() <= b.left(), "{field} overlaps {button}");
        }
    }

    #[gpui::test]
    fn a_failed_action_shows_in_the_panel(cx: &mut gpui::TestAppContext) {
        use crate::bridge::Bridge;
        use crate::model::fixtures::group;
        use gpui::AppContext;
        use im_app::action::Action;
        use im_app::view::ViewId;
        use im_app::worker::Event;
        use im_core::client::Snapshot;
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
            chats: vec![group("g", "Team", 63)],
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
        }));
        bridge.session.perform(Action::SelectChat("g".into()));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (info, cx) = cx.add_window_view(move |window, cx| {
            super::InfoPanel::new(shared, ViewId::MAIN, window, cx)
        });
        cx.update(|window, cx| {
            info.update(cx, |info, cx| info.toggle(window, cx))
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-notice").is_none());
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Failed(false, "Quota here"));
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("info-notice").is_some());
        let shown = info.read_with(cx, |info, _| info.notice.clone());
        assert_eq!(shown.as_deref(), Some("Quota here"));
    }
}
