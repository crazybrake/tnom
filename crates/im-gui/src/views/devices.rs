//! The Settings window: devices, "Link a device", the join form, and
//! the switch of the code warning (a setting of the profile).
//! The link code, password, and pasted code are secrets: zeroized
//! memory, masked fields; they go away when the window closes.
use super::limited::{limited, MAX_FIELD};
use super::new_chat::qr_code;
use super::onboarding::{is_new_profile, Fields};
use super::{buttons, layer, nothing, perform_in, sheet};
use crate::bridge::Bridge;
use crate::model::qr::QrModules;
use gpui::{
    div, prelude::FluentBuilder, AnyElement, AppContext, ClipboardItem,
    Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Subscription, Task, Window,
};
use gpui_component::button::ButtonVariants;
use gpui_component::checkbox::Checkbox;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{ActiveTheme, Disableable};
use im_app::action::Action;
use im_app::commands::code_from;
use im_app::onboard;
use im_app::state::Panel;
use im_app::text::clean_text;
use im_app::view::ViewId;
use im_core::client::{Snapshot, TransferState};
use im_core::group::extension::MAX_DEVICE_NAME;
use std::rc::Rc;
use std::time::Duration;
use zeroize::Zeroizing;

const TICK: Duration = Duration::from_secs(15);
/// The label of the switch of the code warning.
pub(crate) const CODE_WARNING_LABEL: &str =
    "Warn before a code goes into a chat";

/// The seconds since the epoch.
fn clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "expires in N min" for a code that is still valid.
pub(crate) fn expires_text(expires_at: u64, now: u64) -> Option<String> {
    let left = expires_at.checked_sub(now).filter(|s| *s > 0)?;
    Some(format!("expires in {} min", left.div_ceil(60)))
}

/// The state of a chat that a new device did not join yet.
pub(crate) fn transfer_text(state: &TransferState) -> String {
    match state {
        TransferState::Soon => "joins soon".to_owned(),
        TransferState::OldPeer(person) => {
            format!(
                "waits until {} opens the new version once",
                clean_text(person)
            )
        }
        TransferState::ReadOnly => "read only on this device".to_owned(),
        TransferState::Unproved => {
            "waits until another member writes".to_owned()
        }
    }
}

/// Which devices of the list show Remove: each but this one.
fn removable(devices: &[im_core::client::DeviceView]) -> Vec<bool> {
    devices.iter().map(|device| !device.this).collect()
}

/// The code to show: it waits for a request and is not expired.
fn open_code(snapshot: &Snapshot, now: u64) -> Option<Zeroizing<String>> {
    let link = snapshot.link.as_ref()?;
    if link.request.is_some() || link.expires_at <= now {
        return None;
    }
    link.code.clone()
}

pub struct DevicesSheet {
    bridge: Entity<Bridge>,
    view: ViewId,
    /// Masked: the profile password of a link.
    pub(crate) password: Entity<InputState>,
    /// Masked: the pasted link code of the first device.
    pub(crate) code: Entity<InputState>,
    pub(crate) name: Entity<InputState>,
    /// One own Tor bridge line to add.
    tor_line: Entity<InputState>,
    /// True while the join form of a new profile is open.
    pub(crate) joining: bool,
    /// The shown link code and its QR code.
    qr: Option<(Zeroizing<String>, Rc<QrModules>)>,
    copied: bool,
    /// Redraws the "expires in" text while a code shows.
    ticker: Option<Task<()>>,
    clock: fn() -> u64,
    /// The password panel was open at the last sync.
    password_open: bool,
    link_error: Option<String>,
    reading_password: bool,
    authorization: u64,
    close_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl DevicesSheet {
    pub fn new(
        bridge: Entity<Bridge>,
        view: ViewId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = cx.new(|cx| {
            limited(MAX_FIELD, window, cx)
                .masked(true)
                .placeholder("Password")
        });
        let code = cx.new(|cx| {
            limited(MAX_FIELD, window, cx)
                .masked(true)
                .placeholder(format!("{}...", im_wire::envelope::PREFIX))
        });
        let name = cx.new(|cx| {
            limited(MAX_DEVICE_NAME, window, cx)
                .placeholder("Name of this device")
        });
        let tor_line = super::tor::line_field(window, cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &tor_line,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        super::tor::add_line(
                            &this.bridge,
                            this.view,
                            &this.tor_line,
                            window,
                            cx,
                        );
                    }
                },
            ),
            cx.observe(&bridge, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &password,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.send_password(window, cx)
                    }
                },
            ),
            cx.subscribe_in(
                &name,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.send_join(window, cx)
                    }
                },
            ),
        ];
        Self {
            bridge,
            view,
            password,
            code,
            name,
            tor_line,
            joining: false,
            qr: None,
            copied: false,
            ticker: None,
            clock,
            password_open: false,
            link_error: None,
            reading_password: false,
            authorization: 0,
            close_timer: None,
            _subscriptions: subscriptions,
        }
    }

    /// True while the join form is open.
    pub(crate) fn is_open(&self) -> bool {
        self.joining
    }

    /// True while a link code or its QR code is in this view.
    #[cfg(test)]
    pub(crate) fn has_code(&self) -> bool {
        self.qr.is_some()
    }

    /// Opens the join form for the first device.
    pub(crate) fn open_join(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.joining = true;
        perform_in(&self.bridge, self.view, Action::ClosePanel, cx);
        self.code.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    /// Closes the join form and clears its fields.
    pub(crate) fn close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Fields::take(&self.code, window, cx);
        self.joining = false;
        cx.notify();
    }

    pub(crate) fn send_join(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.joining {
            return;
        }
        let text = Fields::take(&self.code, window, cx);
        let code = code_from(&text);
        let name = Fields::take(&self.name, window, cx);
        if code.is_empty() || name.trim().is_empty() {
            self.joining = false;
            cx.notify();
            return;
        }
        self.joining = false;
        let name = name.trim().to_owned();
        perform_in(
            &self.bridge,
            self.view,
            Action::JoinDevice { code, name },
            cx,
        );
        cx.notify();
    }

    pub(crate) fn send_password(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.authorizing(cx) {
            return;
        }
        let password = Fields::take(&self.password, window, cx);
        if password.is_empty() {
            self.link_error = Some("Enter the profile password".into());
            cx.notify();
            return;
        }
        self.authorize(password, cx);
    }

    fn authorizing(&self, cx: &gpui::App) -> bool {
        self.reading_password
            || self
                .bridge
                .read(cx)
                .session
                .state
                .view_in(self.view)
                .link_pending
    }

    fn authorize(
        &mut self,
        password: Zeroizing<String>,
        cx: &mut Context<Self>,
    ) {
        self.link_error = None;
        perform_in(
            &self.bridge,
            self.view,
            Action::LinkPassword(password),
            cx,
        );
        self.bridge.update(cx, |bridge, cx| {
            bridge.session.state.view_mut_of(self.view).unwrap().panel =
                Panel::LinkPassword;
            cx.notify();
        });
        cx.notify();
    }

    fn read_password(&mut self, cx: &mut Context<Self>) {
        if self.authorizing(cx) {
            return;
        }
        let bridge = self.bridge.read(cx);
        let Some(platform) = bridge.platform.clone() else { return };
        let profile = bridge.session.state.path.clone();
        self.reading_password = true;
        self.link_error = None;
        self.authorization += 1;
        let authorization = self.authorization;
        let read = cx.background_spawn(async move {
            platform.read_password(&profile)
        });
        cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                let state = &this.bridge.read(cx).session.state;
                if this.authorization != authorization
                    || !matches!(state.phase, im_app::state::Phase::Open)
                    || !matches!(
                        state.view_in(this.view).panel,
                        Panel::LinkPassword
                    )
                {
                    return;
                }
                this.reading_password = false;
                match result {
                    Ok(password) => this.authorize(password, cx),
                    Err(_) => {
                        this.link_error = Some(
                            "Biometrics did not authorize linking. \
                             Enter the profile password or try again."
                                .into(),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn dismiss_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_timer.is_some() {
            return;
        }
        if !crate::mobile::is_phone(cx) || cx.reduce_motion() {
            self.close_panel(window, cx);
            return;
        }
        self.close_timer =
            Some(super::settings_exit(window, cx, |this, window, cx| {
                this.close_timer = None;
                let state = &this.bridge.read(cx).session.state;
                if matches!(state.view_in(this.view).panel, Panel::Devices)
                {
                    this.close_panel(window, cx);
                }
            }));
        cx.notify();
    }

    fn close_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.authorization += 1;
        self.reading_password = false;
        Fields::take(&self.password, window, cx);
        perform_in(&self.bridge, self.view, Action::ClosePanel, cx);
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

    // The code shows only in an open window, before a request comes,
    // and before it expires; otherwise the view drops it. The QR code
    // is made once for each new code.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = &self.bridge.read(cx).session.state;
        let panel = &state.view_in(self.view).panel;
        let shown = matches!(panel, Panel::Devices)
            .then(|| open_code(&state.snapshot, (self.clock)()))
            .flatten();
        let password =
            matches!(panel, Panel::LinkPassword | Panel::RemovePassword);
        let entered = password && !self.password_open;
        // biometrics authorize a link only, never a removal
        let biometric = entered
            && matches!(panel, Panel::LinkPassword)
            && self.bridge.read(cx).platform.is_some()
            && crate::model::settings::GuiSettings::load(&state.path)
                .touch_id;
        let error = state.view_in(self.view).link_error;
        // The password must not go to the composer of the chat.
        if password && !self.password_open {
            self.link_error = None;
            self.password.update(cx, |field, cx| field.focus(window, cx));
        }
        if !password && self.password_open {
            self.authorization += 1;
            self.reading_password = false;
            self.link_error = None;
        }
        if password {
            if let Some(error) = error {
                self.link_error = Some(error.into());
            }
        }
        self.password_open = password;
        if biometric {
            self.read_password(cx);
        }
        let Some(code) = shown else {
            self.qr = None;
            self.ticker = None;
            self.copied = false;
            self.clear_hidden(password, window, cx);
            return;
        };
        self.clear_hidden(password, window, cx);
        if self.qr.as_ref().is_some_and(|(old, _)| *old == code) {
            return;
        }
        self.qr =
            QrModules::new(&code).map(|modules| (code, Rc::new(modules)));
        self.copied = false;
        self.ticker = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let more = this.update(cx, |this, cx| {
                cx.notify();
                this.qr.is_some()
            });
            if !more.unwrap_or(false) {
                break;
            }
        }));
    }

    // A field that is not on the screen holds no text.
    fn clear_hidden(
        &mut self,
        password: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !password && !self.password.read(cx).value().is_empty() {
            Fields::take(&self.password, window, cx);
        }
        if !self.joining && !self.code.read(cx).value().is_empty() {
            Fields::take(&self.code, window, cx);
        }
    }

    fn password_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let card = sheet("Link a device", cx)
            .debug_selector(|| "link-password-sheet".into())
            .child(div().text_sm().text_color(muted).child(
                "Type the password of this profile. The new device \
                 gets a code after that.",
            ))
            .child(super::form_input(&self.password, cx))
            .children(self.link_error.as_ref().map(|error| {
                div()
                    .debug_selector(|| "link-password-error".into())
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
            }))
            .when(
                self.bridge.read(cx).platform.is_some()
                    && crate::model::settings::GuiSettings::load(
                        &self.bridge.read(cx).session.state.path,
                    )
                    .touch_id,
                |card| {
                    card.child(
                        super::form_button("link-biometry", cx)
                            .label("Use biometrics")
                            .disabled(self.authorizing(cx))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.read_password(cx);
                            })),
                    )
                },
            )
            .child(
                buttons(cx)
                    .when(!crate::mobile::is_phone(cx), |row| {
                        row.child(
                            super::form_button("link-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.close_panel(window, cx)
                                    },
                                )),
                        )
                    })
                    .child(
                        super::form_button("link-continue", cx)
                            .primary()
                            .disabled(self.authorizing(cx))
                            .label(if self.authorizing(cx) {
                                "Authorizing…"
                            } else {
                                "Continue"
                            })
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.send_password(window, cx)
                                },
                            )),
                    ),
            );
        let card = super::dismiss_form_outside(
            card,
            "device-password-form",
            cx,
            cx.listener(|this, _, window, cx| {
                window.dismiss_virtual_keyboard();
                this.close_panel(window, cx);
            }),
        );
        layer(card, cx).into_any_element()
    }

    // The removal of an own device: it names the device and asks for
    // the profile password again.
    fn remove_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let state = &self.bridge.read(cx).session.state;
        let target = state.view_in(self.view).remove.clone();
        let device = state
            .snapshot
            .devices
            .iter()
            .find(|device| Some(&device.leaf) == target.as_ref());
        let named = device.map_or_else(String::new, |device| {
            format!(
                "{}, linked {}",
                clean_text(&device.name),
                im_app::time::day(device.added_at)
            )
        });
        let card = sheet("Remove a device", cx)
            .debug_selector(|| "remove-sheet".into())
            .child(
                div().font_weight(gpui::FontWeight::SEMIBOLD).child(named),
            )
            .child(div().text_sm().text_color(muted).child(
                "It leaves each chat and reads no new message. Enter the \
                 profile password.",
            ))
            .child(super::form_input(&self.password, cx))
            .children(self.link_error.as_ref().map(|error| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone())
            }))
            .child(
                buttons(cx)
                    .child(
                        super::form_button("remove-cancel", cx)
                            .label("Cancel")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.close_panel(window, cx)
                                },
                            )),
                    )
                    .child(
                        super::form_button("remove-send", cx)
                            .primary()
                            .label("Remove")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.send_remove(window, cx)
                                },
                            )),
                    ),
            );
        layer(card, cx).into_any_element()
    }

    fn send_remove(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = Fields::take(&self.password, window, cx);
        if password.is_empty() {
            self.link_error = Some("Enter the profile password".into());
            cx.notify();
            return;
        }
        self.link_error = None;
        perform_in(
            &self.bridge,
            self.view,
            Action::RemovePassword(password),
            cx,
        );
        cx.notify();
    }

    fn join_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let card = sheet("Link to my other device", cx)
            .debug_selector(|| "join-sheet".into())
            .child(div().text_sm().text_color(muted).child(
                "Paste the link code from your other device. Then name \
                 this device.",
            ))
            .child(super::form_input(&self.code, cx))
            .child(super::name_input(&self.name, MAX_DEVICE_NAME, cx))
            .child(
                buttons(cx)
                    .when(!crate::mobile::is_phone(cx), |row| {
                        row.child(
                            super::form_button("join-cancel", cx)
                                .label("Cancel")
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.close(window, cx)
                                    },
                                )),
                        )
                    })
                    .child(
                        super::form_button("join-send", cx)
                            .primary()
                            .label("Link")
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.send_join(window, cx)
                                },
                            )),
                    ),
            );
        let card = super::dismiss_form_outside(
            card,
            "link-device-form",
            cx,
            cx.listener(|this, _, window, cx| {
                window.dismiss_virtual_keyboard();
                this.close(window, cx);
            }),
        );
        layer(card, cx).into_any_element()
    }

    /// The setting of the profile that both clients share: a warning
    /// before a code goes into a chat.
    fn code_warning_switch(&self, on: bool) -> impl IntoElement {
        let (bridge, view) = (self.bridge.clone(), self.view);
        let switch = Checkbox::new("code-warning")
            .label(CODE_WARNING_LABEL)
            .checked(on)
            .on_click(move |checked: &bool, _, cx| {
                let action = Action::SetCodeWarning(*checked);
                perform_in(&bridge, view, action, cx)
            });
        div().debug_selector(|| "code-warning".into()).pt_2().child(switch)
    }

    fn devices_sheet(&self, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.bridge.read(cx).session.state;
        let snapshot = &state.snapshot;
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let (view, now) = (self.view, (self.clock)());
        let phone = crate::mobile::is_phone(cx);
        let close =
            super::sheet_close("devices-close", cx).on_click(cx.listener(
                |this, _, window, cx| this.dismiss_settings(window, cx),
            ));
        let mut card = div()
            .debug_selector(|| "devices-sheet".into())
            .flex()
            .flex_col()
            .gap_3();
        if phone {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(super::about::version_text()),
            );
            card =
                card.child(super::phone_theme::controls(&self.bridge, cx));
            card = card.child(
                super::form_button("notification-settings", cx)
                    .label("Notifications…")
                    .on_click(|_, _, _| {
                        crate::mobile::notification_settings();
                    }),
            );
            card = card.child(super::appearance::controls(
                &self.bridge,
                view,
                None,
                cx,
            ));
        }
        card = card.child(
            div().font_weight(gpui::FontWeight::SEMIBOLD).child("Devices"),
        );
        let removable = removable(&snapshot.devices);
        for (index, device) in snapshot.devices.iter().enumerate() {
            let remove = removable[index].then(|| {
                let leaf = device.leaf.clone();
                let bridge = self.bridge.clone();
                let view = self.view;
                super::form_button(format!("device-remove-{index}"), cx)
                    .label("Remove")
                    .on_click(move |_, _, cx| {
                        let action = Action::StartRemoveLeaf(leaf.clone());
                        perform_in(&bridge, view, action, cx);
                    })
            });
            let mut tags = Vec::new();
            if device.this {
                tags.push("this device");
            }
            if device.primary {
                tags.push("primary");
            }
            card = card.child(
                div()
                    .debug_selector(move || format!("device-{index}"))
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(clean_text(&device.name)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(tags.join(", ")),
                    )
                    .children(remove),
            );
        }
        if let Some(sas) = &snapshot.link_sas {
            card = card
                .child(
                    div().text_sm().text_color(muted).child(
                        "Compare this code with your other device.",
                    ),
                )
                .child(div().text_2xl().child(sas.clone()));
        }
        let link = snapshot.link.as_ref();
        let request = link.and_then(|l| l.request.as_ref());
        if let Some((name, sas)) = request {
            let bridge = self.bridge.clone();
            let accept = self.bridge.clone();
            card = card
                .child(div().text_sm().child(format!(
                    "{} wants to link. Compare the code on both \
                     screens:",
                    clean_text(name)
                )))
                .child(
                    div()
                        .debug_selector(|| "link-request".into())
                        .text_2xl()
                        .child(sas.clone()),
                )
                .child(
                    buttons(cx)
                        .child(
                            super::form_button("link-no", cx)
                                .debug_selector(|| "link-no".into())
                                .label("Cancel")
                                .on_click(move |_, _, cx| {
                                    perform_in(
                                        &bridge,
                                        view,
                                        Action::ConfirmLink(false),
                                        cx,
                                    )
                                }),
                        )
                        .child(
                            super::form_button("link-yes", cx)
                                .debug_selector(|| "link-yes".into())
                                .primary()
                                .label("They match")
                                .on_click(move |_, _, cx| {
                                    perform_in(
                                        &accept,
                                        view,
                                        Action::ConfirmLink(true),
                                        cx,
                                    )
                                }),
                        ),
                );
        } else if let Some((code, qr)) = &self.qr {
            let left = link
                .and_then(|l| expires_text(l.expires_at, now))
                .unwrap_or_default();
            let copied = if self.copied { "Copied" } else { "Copy" };
            card = card
                .child(div().text_sm().text_color(muted).child(
                    "Open this code on the new device. It works once.",
                ))
                .child(
                    div()
                        .debug_selector(|| "link-qr".into())
                        .flex()
                        .justify_center()
                        .child(qr_code(qr, 400.)),
                )
                .child(
                    div()
                        .debug_selector(|| "link-code".into())
                        .text_xs()
                        .when(!crate::mobile::is_phone(cx), |label| {
                            label.font_family("Menlo")
                        })
                        .text_color(muted)
                        .overflow_hidden()
                        // plain copy of the code: docs/threat-model.md
                        .child(code.as_str().to_owned()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().text_sm().child(left))
                        .child(
                            super::form_button("link-copy", cx)
                                .label(copied)
                                .on_click(cx.listener(
                                    |this, _, _, cx| this.copy(cx),
                                )),
                        ),
                );
        }
        if !snapshot.transfers.is_empty() {
            let mut list = div()
                .flex()
                .flex_col()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(border);
            for transfer in &snapshot.transfers {
                let label = snapshot
                    .chats
                    .iter()
                    .find(|c| c.id == transfer.chat)
                    .map_or(transfer.chat.clone(), |c| c.label.clone());
                list = list.child(div().text_sm().child(format!(
                    "{}: {}",
                    clean_text(&label),
                    transfer_text(&transfer.state)
                )));
            }
            card = card.child(list);
        }
        let busy = link.is_some() || snapshot.link_sas.is_some();
        let new_profile = is_new_profile(snapshot);
        let bridge = self.bridge.clone();
        let mut row = buttons(cx).children((!phone).then_some(close));
        if new_profile && !busy {
            row = row.child(
                super::form_button("devices-join", cx)
                    .debug_selector(|| "devices-join".into())
                    .label("Link to my other device")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_join(window, cx)
                    })),
            );
        }
        // No self group: no device list to link to, and no access.
        let no_self = !snapshot.has_self && !new_profile;
        if no_self {
            card = card.child(
                div()
                    .debug_selector(|| "no-self-group".into())
                    .text_sm()
                    .text_color(muted)
                    .child(onboard::NO_SELF_DEVICES),
            );
        }
        let elsewhere = onboard::link_elsewhere(&snapshot.devices);
        if let Some(text) = &elsewhere {
            card = card.child(
                div()
                    .debug_selector(|| "link-elsewhere".into())
                    .text_sm()
                    .text_color(muted)
                    .child(clean_text(text)),
            );
        }
        if !new_profile {
            card = card
                .child(self.code_warning_switch(snapshot.code_warning));
        }
        if !new_profile {
            card =
                card.child(super::backup::section(&self.bridge, view, cx));
        }
        card = card.child(div().pt_2().child(super::tor::section(
            &self.bridge,
            self.view,
            &self.tor_line,
            cx,
        )));
        // The move of the older messages failed: the person asks again.
        if snapshot.history.as_ref().is_some_and(|h| h.failed) {
            let bridge = self.bridge.clone();
            row = row.child(
                super::form_button("older-messages", cx)
                    .debug_selector(|| "older-messages".into())
                    .label("Get older messages")
                    .on_click(move |_, _, cx| {
                        perform_in(&bridge, view, Action::AskHistory, cx)
                    }),
            );
        }
        let can_link = !busy && elsewhere.is_none() && !no_self;
        if phone || can_link {
            row = row.child(
                super::form_button("devices-link", cx)
                    .debug_selector(|| "devices-link".into())
                    .primary()
                    .disabled(!can_link)
                    .label(if phone {
                        "Add a device"
                    } else {
                        "Link a device"
                    })
                    .on_click(move |_, _, cx| {
                        perform_in(&bridge, view, Action::StartLink, cx)
                    }),
            );
        }
        let content = card.child(row);
        if phone {
            let dismiss = cx.listener(|this, _, window, cx| {
                this.dismiss_settings(window, cx);
            });
            super::settings_layer(
                "Settings",
                content,
                self.close_timer.is_some(),
                move |window, cx| dismiss(&(), window, cx),
                cx,
            )
            .into_any_element()
        } else {
            layer(sheet("Settings", cx).child(content), cx)
                .into_any_element()
        }
    }
}

impl Render for DevicesSheet {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if cx.has_global::<crate::mobile::NativeSettings>()
            && !self.joining
            && matches!(
                self.bridge
                    .read(cx)
                    .session
                    .state
                    .view_in(self.view)
                    .panel,
                Panel::Devices
            )
        {
            self.qr = None;
            self.ticker = None;
            return nothing().into_any_element();
        }
        self.sync(window, cx);
        if self.joining {
            return self.join_sheet(cx);
        }
        let state = &self.bridge.read(cx).session.state;
        let panel = &state.view_in(self.view).panel;
        let (password, devices) = (
            matches!(panel, Panel::LinkPassword),
            matches!(panel, Panel::Devices),
        );
        if matches!(panel, Panel::RemovePassword) {
            self.remove_sheet(cx)
        } else if password {
            self.password_sheet(cx)
        } else if devices {
            self.devices_sheet(cx)
        } else {
            nothing().into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::fixtures::chat;
    use gpui::{TestAppContext, VisualTestContext};
    use im_app::worker::Event;
    use im_core::client::{
        DeviceView, HistoryView, LinkView, TransferView,
    };

    fn snapshot(devices: Vec<DeviceView>) -> Snapshot {
        Snapshot {
            has_self: true,
            has_access: true,
            chats: Vec::new(),
            own_label: String::new(),
            server: String::new(),
            gateways: Vec::new(),
            last_chat: None,
            code_warning: true,
            devices,
            link: None,
            link_sas: None,
            removed: false,
            self_log_closed: false,
            removal_lost: None,
            returning: 0,
            replaced: false,
            guide: None,
            returns: Vec::new(),
            transfers: Vec::new(),
            history: None,
        }
    }

    #[test]
    fn remove_shows_on_other_devices_only() {
        let devices = vec![
            device("Laptop", true, true),
            device("Phone", false, false),
        ];
        assert_eq!(removable(&devices), vec![false, true]);
    }

    fn device(name: &str, this: bool, primary: bool) -> DeviceView {
        DeviceView {
            name: name.into(),
            this,
            primary,
            leaf: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            added_at: 0,
        }
    }

    fn link(
        code: Option<&str>,
        request: Option<(&str, &str)>,
    ) -> LinkView {
        LinkView {
            code: code.map(|c| Zeroizing::new(c.to_owned())),
            request: request.map(|(n, s)| (n.into(), s.into())),
            expires_at: clock() + 600,
        }
    }

    fn setup(
        cx: &mut TestAppContext,
        snapshot: Snapshot,
    ) -> (Entity<DevicesSheet>, Entity<Bridge>, &mut VisualTestContext)
    {
        cx.update(gpui_component::init);
        let dir = tempfile::tempdir().unwrap();
        let mut bridge = Bridge::new(dir.path().join("p"), false).unwrap();
        std::mem::forget(dir);
        bridge.session.state.apply(Event::Ready(snapshot));
        let bridge = cx.new(|_| bridge);
        let shared = bridge.clone();
        let (sheet, cx) = cx.add_window_view(move |window, cx| {
            DevicesSheet::new(shared, ViewId::MAIN, window, cx)
        });
        (sheet, bridge, cx)
    }

    fn show(bridge: &Entity<Bridge>, cx: &mut VisualTestContext) {
        bridge.update(cx, |b, cx| {
            b.session.state.view_mut().panel = Panel::Devices;
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn update(
        bridge: &Entity<Bridge>,
        snapshot: Snapshot,
        cx: &mut VisualTestContext,
    ) {
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Update(snapshot, true));
            cx.notify();
        });
        cx.run_until_parked();
    }

    fn performed(
        bridge: &Entity<Bridge>,
        cx: &mut VisualTestContext,
    ) -> Vec<String> {
        bridge.read_with(cx, |b, _| b.performed.clone())
    }

    #[gpui::test]
    fn phone_settings_scroll_and_dismiss_in_a_short_window(
        cx: &mut TestAppContext,
    ) {
        use gpui::{point, px, size, TouchEvent, TouchId, TouchPhase};
        cx.update(|cx| cx.set_global(crate::mobile::Mobile::default()));
        let devices = (0..20)
            .map(|n| device(&format!("Device {n}"), n == 0, n == 0))
            .collect();
        let (_, bridge, cx) = setup(cx, snapshot(devices));
        cx.simulate_resize(size(px(700.), px(240.)));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        show(&bridge, cx);
        let panel = cx.debug_bounds("settings-sheet").unwrap();
        let body = cx.debug_bounds("settings-scroll").unwrap();
        let first = cx.debug_bounds("device-0").unwrap();
        assert!(panel.origin.y > px(0.));
        assert!(body.bottom() <= panel.bottom());
        assert!(cx.debug_bounds("devices-close").is_none());
        cx.simulate_event(gpui::ScrollEvent {
            position: body.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100.))),
            modifiers: Default::default(),
            touch_phase: TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("device-0").unwrap().top() < first.top());
        assert!(cx.debug_bounds("settings-sheet").is_some());

        let start = cx.debug_bounds("settings-grabber").unwrap().center();
        for (phase, distance) in [
            (TouchPhase::Started, 0.),
            (TouchPhase::Moved, 45.),
            (TouchPhase::Ended, 60.),
        ] {
            cx.simulate_event(TouchEvent {
                id: TouchId(1),
                phase,
                position: start + point(px(0.), px(distance)),
                ..Default::default()
            });
        }
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-sheet").is_none());

        cx.update(|_, cx| cx.set_reduce_motion(false));
        show(&bridge, cx);
        cx.executor().advance_clock(crate::views::SETTINGS_MOTION);
        cx.run_until_parked();
        cx.simulate_click(point(px(10.), px(10.)), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-sheet").is_some());
        cx.executor().advance_clock(crate::views::SETTINGS_MOTION);
        cx.run_until_parked();
        assert!(cx.debug_bounds("settings-sheet").is_none());
    }

    #[gpui::test]
    fn phone_theme_controls_apply_and_persist_the_choice(
        cx: &mut TestAppContext,
    ) {
        use crate::model::settings::{GuiSettings, ThemePreference};
        let (sheet, bridge, cx) = setup(cx, snapshot(vec![]));
        let profile =
            bridge.read_with(cx, |b, _| b.session.state.path.clone());
        std::fs::create_dir_all(&profile).unwrap();
        cx.update(|_, cx| {
            cx.set_global(crate::mobile::Mobile::default());
        });
        show(&bridge, cx);
        for (name, choice, dark) in [
            ("theme-dark", ThemePreference::Dark, true),
            ("theme-light", ThemePreference::Light, false),
            ("theme-system", ThemePreference::System, false),
        ] {
            let at = cx.debug_bounds(name).expect("theme choice").center();
            cx.simulate_click(at, Default::default());
            cx.run_until_parked();
            assert_eq!(GuiSettings::load(&profile).theme, choice);
            cx.update(|_, cx| {
                assert_eq!(cx.theme().mode.is_dark(), dark);
            });
        }
        drop(sheet);
    }

    #[gpui::test]
    fn the_devices_window_lists_the_devices(cx: &mut TestAppContext) {
        let devices = vec![
            device("Laptop", true, true),
            device("Phone", false, false),
        ];
        let (_sheet, bridge, cx) = setup(cx, snapshot(devices));
        assert!(cx.debug_bounds("devices-sheet").is_none());
        show(&bridge, cx);
        assert!(cx.debug_bounds("devices-sheet").is_some());
        assert!(cx.debug_bounds("device-0").is_some());
        assert!(cx.debug_bounds("device-1").is_some());
        assert!(cx.debug_bounds("device-2").is_none());
    }

    #[gpui::test]
    fn a_device_that_is_not_primary_has_no_link_button(
        cx: &mut TestAppContext,
    ) {
        let devices = vec![
            device("Laptop", false, true),
            device("Phone", true, false),
        ];
        let (_sheet, bridge, cx) = setup(cx, snapshot(devices));
        show(&bridge, cx);
        assert!(cx.debug_bounds("devices-link").is_none());
        assert!(cx.debug_bounds("link-elsewhere").is_some());
    }

    #[gpui::test]
    fn the_devices_window_offers_older_messages_after_a_failure(
        cx: &mut TestAppContext,
    ) {
        let devices = vec![
            device("Laptop", false, true),
            device("Phone", true, false),
        ];
        let mut failed = snapshot(devices.clone());
        failed.history = Some(HistoryView {
            from: "Laptop".into(),
            failed: true,
            gateway: 0,
            waiting_chats: Vec::new(),
            phase: im_core::client::HistoryPhase::Failed,
        });
        let (_sheet, bridge, cx) = setup(cx, snapshot(devices));
        show(&bridge, cx);
        assert!(cx.debug_bounds("older-messages").is_none());
        update(&bridge, failed, cx);
        assert!(cx.debug_bounds("older-messages").is_some());
        let at = cx.debug_bounds("older-messages").unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::none());
        assert!(performed(&bridge, cx).contains(&"AskHistory".to_owned()));
    }

    #[test]
    fn the_texts_of_a_transfer_and_a_code_expiry() {
        assert_eq!(transfer_text(&TransferState::Soon), "joins soon");
        assert_eq!(
            transfer_text(&TransferState::OldPeer("Bob".into())),
            "waits until Bob opens the new version once"
        );
        assert_eq!(
            transfer_text(&TransferState::ReadOnly),
            "read only on this device"
        );
        assert_eq!(
            transfer_text(&TransferState::Unproved),
            "waits until another member writes"
        );
        assert_eq!(
            expires_text(700, 100).as_deref(),
            Some("expires in 10 min")
        );
        assert_eq!(
            expires_text(101, 100).as_deref(),
            Some("expires in 1 min")
        );
        assert_eq!(expires_text(100, 100), None);
        let _ = TransferView {
            device: im_core::group::MemberId(im_wire::Fixed([0; 32])),
            progress: im_core::client::TransferProgress::Offered,

            chat: String::new(),
            state: TransferState::Soon,
        };
    }

    #[gpui::test]
    fn the_code_warning_switch_turns_the_warning_off(
        cx: &mut TestAppContext,
    ) {
        let (_sheet, bridge, cx) =
            setup(cx, snapshot(vec![device("Laptop", true, true)]));
        show(&bridge, cx);
        let at = cx.debug_bounds("code-warning").expect("switch").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["SetCodeWarning false"]);
    }

    #[gpui::test]
    fn the_settings_add_tor_line_by_return(cx: &mut TestAppContext) {
        let (sheet, bridge, cx) =
            setup(cx, snapshot(vec![device("Laptop", true, true)]));
        show(&bridge, cx);
        sheet.update_in(cx, |s, window, cx| {
            s.tor_line.update(cx, |f, cx| {
                f.set_value("obfs4 192.0.2.1:443", window, cx);
                f.focus(window, cx);
            });
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(
            performed(&bridge, cx),
            ["AddBridge obfs4 192.0.2.1:443"]
        );
    }

    #[gpui::test]
    fn the_settings_set_tor_bridges(cx: &mut TestAppContext) {
        let (_sheet, bridge, cx) =
            setup(cx, snapshot(vec![device("Laptop", true, true)]));
        show(&bridge, cx);
        let at = cx.debug_bounds("tor-snowflake").expect("tor").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("tor-off").is_some());
        assert!(cx.debug_bounds("tor-add-line").is_some());
        assert_eq!(performed(&bridge, cx), ["SetBridges Snowflake"]);
    }

    #[gpui::test]
    fn link_a_device_asks_for_the_password_first(cx: &mut TestAppContext) {
        let (sheet, bridge, cx) =
            setup(cx, snapshot(vec![device("Laptop", true, true)]));
        show(&bridge, cx);
        let at = cx.debug_bounds("devices-link").expect("button").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["StartLink"]);
        assert!(cx.debug_bounds("link-password-sheet").is_some());
        sheet.update_in(cx, |sheet, window, cx| {
            sheet.password.update(cx, |f, cx| {
                f.set_value("secret pass", window, cx)
            });
            sheet.send_password(window, cx);
        });
        assert_eq!(performed(&bridge, cx), ["StartLink", "LinkPassword"]);
        let left = sheet.read_with(cx, |s, cx| {
            s.password.read(cx).value().to_string()
        });
        assert_eq!(left, "");
    }

    #[gpui::test]
    fn link_password_errors_stay_in_the_form_and_allow_retry(
        cx: &mut TestAppContext,
    ) {
        let (sheet, bridge, cx) = setup(cx, snapshot(vec![]));
        show(&bridge, cx);
        let at = cx.debug_bounds("devices-link").unwrap().center();
        cx.simulate_click(at, Default::default());
        for _ in 0..2 {
            cx.update(|window, cx| {
                sheet.update(cx, |sheet, cx| {
                    sheet.password.update(cx, |field, cx| {
                        field.set_value("wrong", window, cx);
                    });
                    sheet.send_password(window, cx);
                    sheet.send_password(window, cx);
                });
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds("link-password-sheet").is_some());
            bridge.update(cx, |bridge, cx| {
                bridge.session.state.apply(Event::LinkFailed(
                    ViewId::MAIN,
                    "Wrong password",
                ));
                cx.notify();
            });
            cx.run_until_parked();
            assert!(cx.debug_bounds("link-password-error").is_some());
        }
        assert_eq!(
            performed(&bridge, cx),
            ["StartLink", "LinkPassword", "LinkPassword",]
        );
    }

    #[gpui::test]
    fn an_unrelated_failure_does_not_release_link_authorization(
        cx: &mut TestAppContext,
    ) {
        let (sheet, bridge, cx) = setup(cx, snapshot(vec![]));
        show(&bridge, cx);
        let at = cx.debug_bounds("devices-link").unwrap().center();
        cx.simulate_click(at, Default::default());
        cx.update(|window, cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.password.update(cx, |field, cx| {
                    field.set_value("secret", window, cx);
                });
                sheet.send_password(window, cx);
            });
        });
        bridge.update(cx, |b, cx| {
            b.session.state.apply(Event::Failed(false, "Other action"));
            cx.notify();
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.password.update(cx, |field, cx| {
                    field.set_value("secret", window, cx);
                });
                sheet.send_password(window, cx);
            });
        });
        assert_eq!(performed(&bridge, cx), ["StartLink", "LinkPassword"]);
    }

    #[gpui::test]
    fn link_biometrics_authorize_once_and_cancel_to_password(
        cx: &mut TestAppContext,
    ) {
        use crate::platform::{fake::FakePlatform, KeychainError};
        use std::sync::Arc;
        let (sheet, bridge, cx) = setup(cx, snapshot(vec![]));
        let platform = Arc::new(FakePlatform::new());
        platform.queue_read(Err(KeychainError::Cancelled));
        platform.queue_read(Ok(Zeroizing::new("secret".into())));
        bridge.update(cx, |bridge, _| {
            bridge.platform = Some(platform);
            bridge.session.state.view_mut().panel = Panel::LinkPassword;
        });
        cx.run_until_parked();
        sheet.update(cx, |sheet, cx| sheet.read_password(cx));
        cx.run_until_parked();
        assert!(performed(&bridge, cx).is_empty());
        assert!(cx.debug_bounds("link-password-error").is_some());
        sheet.update(cx, |sheet, cx| {
            sheet.read_password(cx);
            sheet.read_password(cx);
        });
        cx.run_until_parked();
        assert_eq!(performed(&bridge, cx), ["LinkPassword"]);
    }

    #[gpui::test]
    fn dismissed_link_biometrics_cannot_start_a_link(
        cx: &mut TestAppContext,
    ) {
        use crate::platform::fake::FakePlatform;
        use std::sync::Arc;
        let (sheet, bridge, cx) = setup(cx, snapshot(vec![]));
        let platform = Arc::new(FakePlatform::new());
        platform.queue_read(Ok(Zeroizing::new("secret".into())));
        bridge.update(cx, |bridge, _| {
            bridge.platform = Some(platform);
            bridge.session.state.view_mut().panel = Panel::LinkPassword;
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            sheet.update(cx, |sheet, cx| {
                sheet.read_password(cx);
                sheet.close_panel(window, cx);
                perform_in(
                    &sheet.bridge,
                    sheet.view,
                    Action::StartLink,
                    cx,
                );
            });
        });
        cx.run_until_parked();
        assert!(!performed(&bridge, cx).contains(&"LinkPassword".into()));
    }

    #[gpui::test]
    fn the_password_field_takes_the_focus(cx: &mut TestAppContext) {
        let (sheet, bridge, cx) =
            setup(cx, snapshot(vec![device("Laptop", true, true)]));
        show(&bridge, cx);
        let at = cx.debug_bounds("devices-link").expect("button").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        let focused = |cx: &mut gpui::VisualTestContext| {
            sheet.update_in(cx, |s, window, cx| {
                use gpui::Focusable;
                s.password.focus_handle(cx).is_focused(window)
            })
        };
        assert!(focused(cx));
        // "/device link" opens the same panel with no click.
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::ClosePanel);
            cx.notify();
        });
        cx.run_until_parked();
        sheet.update_in(cx, |_, window, cx| window.blur(cx));
        assert!(!focused(cx));
        bridge.update(cx, |b, cx| {
            b.session.state.view_mut().panel = Panel::LinkPassword;
            cx.notify();
        });
        cx.run_until_parked();
        assert!(focused(cx));
    }

    #[gpui::test]
    fn an_empty_password_sends_nothing(cx: &mut TestAppContext) {
        let (sheet, bridge, cx) = setup(cx, snapshot(Vec::new()));
        sheet.update_in(cx, |sheet, window, cx| {
            sheet.send_password(window, cx)
        });
        assert!(performed(&bridge, cx).is_empty());
    }

    #[gpui::test]
    fn a_request_shows_the_sas_and_two_buttons(cx: &mut TestAppContext) {
        let mut shot = snapshot(vec![device("Laptop", true, true)]);
        shot.link = Some(link(Some("tnom:code"), None));
        let (sheet, bridge, cx) = setup(cx, shot.clone());
        show(&bridge, cx);
        assert!(cx.debug_bounds("link-qr").is_some());
        assert!(cx.debug_bounds("link-code").is_some());
        assert!(sheet.read_with(cx, |s, _| s.has_code()));
        shot.link = Some(link(None, Some(("Phone", "123 456"))));
        update(&bridge, shot, cx);
        assert!(cx.debug_bounds("link-request").is_some());
        assert!(cx.debug_bounds("link-qr").is_none());
        assert!(cx.debug_bounds("link-code").is_none());
        assert!(!sheet.read_with(cx, |s, _| s.has_code()));
        let yes = cx.debug_bounds("link-yes").expect("match").center();
        cx.simulate_click(yes, Default::default());
        let no = cx.debug_bounds("link-no").expect("cancel").center();
        cx.simulate_click(no, Default::default());
        assert_eq!(
            performed(&bridge, cx),
            ["ConfirmLink true", "ConfirmLink false"]
        );
    }

    #[gpui::test]
    fn the_code_goes_away_when_the_window_closes(cx: &mut TestAppContext) {
        let mut shot = snapshot(vec![device("Laptop", true, true)]);
        shot.link = Some(link(Some("tnom:code"), None));
        let (sheet, bridge, cx) = setup(cx, shot);
        show(&bridge, cx);
        assert!(sheet.read_with(cx, |s, _| s.has_code()));
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::ClosePanel);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(!sheet.read_with(cx, |s, _| s.has_code()));
        assert!(cx.debug_bounds("link-qr").is_none());
    }

    #[gpui::test]
    fn an_expired_code_goes_away(cx: &mut TestAppContext) {
        let mut shot = snapshot(vec![device("Laptop", true, true)]);
        let mut old = link(Some("tnom:code"), None);
        old.expires_at = clock() - 1;
        shot.link = Some(old);
        let (sheet, bridge, cx) = setup(cx, shot);
        show(&bridge, cx);
        assert!(!sheet.read_with(cx, |s, _| s.has_code()));
        assert!(cx.debug_bounds("link-code").is_none());
    }

    #[gpui::test]
    fn a_password_left_in_the_field_is_cleared_on_close(
        cx: &mut TestAppContext,
    ) {
        let (sheet, bridge, cx) = setup(cx, snapshot(Vec::new()));
        bridge.update(cx, |b, cx| {
            b.session.state.view_mut().panel = Panel::LinkPassword;
            cx.notify();
        });
        cx.run_until_parked();
        sheet.update_in(cx, |sheet, window, cx| {
            sheet
                .password
                .update(cx, |f, cx| f.set_value("typed", window, cx))
        });
        bridge.update(cx, |b, cx| {
            b.session.perform(Action::ClosePanel);
            cx.notify();
        });
        cx.run_until_parked();
        let left = sheet.read_with(cx, |s, cx| {
            s.password.read(cx).value().to_string()
        });
        assert_eq!(left, "");
    }

    #[gpui::test]
    fn onboarding_can_link_to_another_device(cx: &mut TestAppContext) {
        let (sheet, bridge, cx) = setup(cx, snapshot(Vec::new()));
        show(&bridge, cx);
        let at = cx.debug_bounds("devices-join").expect("entry").center();
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("join-sheet").is_some());
        sheet.update_in(cx, |sheet, window, cx| {
            sheet.code.update(cx, |f, cx| {
                f.set_value("│ tnom:abc\n│ def │", window, cx)
            });
            sheet
                .name
                .update(cx, |f, cx| f.set_value("Phone", window, cx));
            sheet.send_join(window, cx);
        });
        assert_eq!(
            performed(&bridge, cx),
            ["ClosePanel", "JoinDevice tnom:abcdef Phone"]
        );
        let (code, name) = sheet.read_with(cx, |s, cx| {
            (
                s.code.read(cx).value().to_string(),
                s.name.read(cx).value().to_string(),
            )
        });
        assert_eq!((code.as_str(), name.as_str()), ("", ""));
    }

    #[gpui::test]
    fn a_profile_with_chats_has_no_join_entry(cx: &mut TestAppContext) {
        let mut shot = snapshot(vec![device("Laptop", true, true)]);
        shot.chats = vec![chat("a", "Alice")];
        let (_sheet, bridge, cx) = setup(cx, shot);
        show(&bridge, cx);
        assert!(cx.debug_bounds("devices-join").is_none());
    }
}
